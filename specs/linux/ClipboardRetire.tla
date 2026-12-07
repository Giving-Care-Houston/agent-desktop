---- MODULE ClipboardRetire ----
\* One X11 clipboard set after its owner's handshake (set_clear.rs set_with), with one earlier recorded owner.
\* set_clear.rs clear_with retires its records through the same retire.

CONSTANTS RETIRE_ON_UNKNOWN, KEEP_UNPROVEN

VARIABLES phase, verdict, early, earlyRec, retired
vars == <<phase, verdict, early, earlyRec, retired>>

\* owner_spawn.rs await_handshake returned Handshake::Ready: the new owner published its record, which
\* owner_entry.rs run_owner does only after owner_wire.rs claim saw it hold the selection. An earlier owner read by
\* owner_record.rs records_in before the start may still run, and then it has its record.
Init ==
  /\ phase = "ready"
  /\ verdict = "none"
  /\ early \in {"none", "running"}
  /\ earlyRec = (early = "running")
  /\ retired = FALSE

\* set_clear.rs retire over every earlier record: TERM by identity (signal.rs send), which the kernel delivers or
\* refuses, then exits_within waits a bounded time for the owner to be gone. With KEEP_UNPROVEN the record goes only
\* when the owner is gone; without it the record always goes. Without RETIRE_ON_UNKNOWN the set retires only after
\* Claim::BytesObserved, as before the fix.
RetireEarlier ==
  /\ \/ phase = "ready" /\ RETIRE_ON_UNKNOWN
     \/ phase = "judged" /\ ~RETIRE_ON_UNKNOWN /\ verdict = "bytes"
  /\ \E delivered \in BOOLEAN, exited \in BOOLEAN :
       early' = IF early # "running" THEN early
                ELSE IF ~delivered THEN "running"
                ELSE IF exited THEN "gone"
                ELSE "signalled"
  /\ earlyRec' = IF KEEP_UNPROVEN THEN earlyRec /\ early' # "gone" ELSE FALSE
  /\ retired' = TRUE
  /\ phase' = IF phase = "ready" THEN "retired" ELSE "done"
  /\ UNCHANGED verdict

\* claim.rs Claim::observe_formats and Claim::observe_bytes: the owner seen serving its bytes, or anything else.
Observe ==
  /\ phase = IF RETIRE_ON_UNKNOWN THEN "retired" ELSE "ready"
  /\ verdict' \in {"bytes", "unknown"}
  /\ phase' = "judged"
  /\ UNCHANGED <<early, earlyRec, retired>>

\* set_with returns Ok on Claim::BytesObserved and x11_read.rs unresponsive otherwise.
Return ==
  /\ phase = "judged"
  /\ RETIRE_ON_UNKNOWN \/ verdict = "unknown"
  /\ phase' = "done"
  /\ UNCHANGED <<verdict, early, earlyRec, retired>>

\* An owner that lost the selection: owner_serve.rs serve returns on OwnerEvent::Cleared and owner_record.rs
\* remove_own drops its record.
EarlyCleared ==
  /\ early = "running"
  /\ early' = "gone"
  /\ earlyRec' = FALSE
  /\ UNCHANGED <<phase, verdict, retired>>

\* A delivered TERM ends the owner later, which leaves its record behind.
EarlyExit ==
  /\ early = "signalled"
  /\ early' = "gone"
  /\ UNCHANGED <<phase, verdict, earlyRec, retired>>

\* owner_record.rs records_in from a later set or clear drops the record of an owner that is gone.
Prune ==
  /\ early = "gone" /\ earlyRec
  /\ earlyRec' = FALSE
  /\ UNCHANGED <<phase, verdict, early, retired>>

Finished == phase = "done" /\ UNCHANGED vars

Next == RetireEarlier \/ Observe \/ Return \/ EarlyCleared \/ EarlyExit \/ Prune \/ Finished

Spec == Init /\ [][Next]_vars

\* The handshake proves that the new owner took the selection from every earlier owner, so no set that saw it ends
\* with an earlier owner left running unsignalled.
RetiredOnceClaimed == phase = "done" => (early # "running" \/ retired)

\* An owner that may still run and hold its payload keeps the record a later set or clear retires it by.
RecordedWhileAlive == early \in {"running", "signalled"} => earlyRec
====
