---- MODULE FocusActivate ----
EXTENDS Naturals, Sequences

CONSTANTS FreshRead, AuthCheck, ModalFirst, AfterWriteDisposition, MaxWrites, FirstAdmits

NoView == [owner |-> "none", n |-> 0, stamp |-> 0]
Dispositions == {"not_delivered", "delivered_unverified"}

VARIABLES owner, clients, blocker, view, modalSeen, nwrites, log, ended, disposition
vars == <<owner, clients, blocker, view, modalSeen, nwrites, log, ended, disposition>>

Init ==
  /\ owner = "same"
  /\ clients = 1
  /\ blocker = FALSE
  /\ view = NoView
  /\ modalSeen = [checked |-> FALSE, blocked |-> FALSE]
  /\ nwrites = 0
  /\ log = <<>>
  /\ ended = FALSE
  /\ disposition = "none"

\* ReadSurface models FocusTxn::surface, judged by focus_plan::first_client for R0 and by
\* focus_plan::authorize before each later write. The stamp is the number of writes made
\* before the read.
ReadSurface ==
  /\ ~ended
  /\ view' = [owner |-> owner, n |-> clients, stamp |-> nwrites]
  /\ UNCHANGED <<owner, clients, blocker, modalSeen, nwrites, log, ended, disposition>>

\* ModalBlocker models FocusTxn::modal_blocker (focus_send::transient_dialogs plus an AT-SPI MODAL
\* frame), called in focus_window::run before the already-active shortcut and the first write.
ModalBlocker ==
  /\ ~ended
  /\ nwrites = 0
  /\ modalSeen' = [checked |-> TRUE, blocked |-> blocker]
  /\ UNCHANGED <<owner, clients, blocker, view, nwrites, log, ended, disposition>>

\* FirstAdmits is the set of owners focus_plan::first_client lets R0 authorize the first write with;
\* focus_plan::authorize admits only "same" for every later write.
Authorizes(v) == (IF v.stamp = 0 THEN v.owner \in FirstAdmits ELSE v.owner = "same") /\ v.n = 1
Fresh(v) == IF FreshRead THEN v.stamp = nwrites ELSE TRUE
ModalAllows == IF ModalFirst THEN modalSeen.checked /\ ~modalSeen.blocked ELSE TRUE

\* Write models the four activation writes of focus_window::run: FocusTxn::switch_desktop (W1),
\* FocusTxn::lift (W2), and FocusTxn::send (W3) and FocusTxn::send_untimed (W4) from ask_and_wait.
Write ==
  /\ ~ended
  /\ nwrites < MaxWrites
  /\ view # NoView
  /\ Fresh(view)
  /\ (AuthCheck => Authorizes(view))
  /\ ModalAllows
  /\ log' = Append(log, [auth |-> view.stamp, seenOwner |-> view.owner, seenN |-> view.n,
                         modalChecked |-> modalSeen.checked, modalBlocked |-> modalSeen.blocked])
  /\ nwrites' = nwrites + 1
  /\ UNCHANGED <<owner, clients, blocker, view, modalSeen, ended, disposition>>

\* Stop models the outer map_err of focus_window::run, focus_plan::stamped, that stamps the prior
\* delivery on every error raised after a write.
Stop ==
  /\ ~ended
  /\ ended' = TRUE
  /\ disposition' = IF nwrites > 0 THEN AfterWriteDisposition ELSE "not_delivered"
  /\ UNCHANGED <<owner, clients, blocker, view, modalSeen, nwrites, log>>

OwnerReplaced ==
  /\ ~ended
  /\ owner' = "replaced"
  /\ UNCHANGED <<clients, blocker, view, modalSeen, nwrites, log, ended, disposition>>

\* The owner can no longer be proven: no identity was stored and the live one is unreadable
\* (surface_read::owner_of gives Owner::Unknown).
OwnerUnverifiable ==
  /\ ~ended
  /\ owner' = "unknown"
  /\ UNCHANGED <<clients, blocker, view, modalSeen, nwrites, log, ended, disposition>>

TwinAppears ==
  /\ ~ended
  /\ clients' = 2
  /\ UNCHANGED <<owner, blocker, view, modalSeen, nwrites, log, ended, disposition>>

BlockerAppears ==
  /\ ~ended
  /\ blocker' = TRUE
  /\ UNCHANGED <<owner, clients, view, modalSeen, nwrites, log, ended, disposition>>

Finished == ended /\ UNCHANGED vars

Next == Finished \/ ReadSurface \/ ModalBlocker \/ Write \/ Stop \/ OwnerReplaced \/ OwnerUnverifiable
        \/ TwinAppears \/ BlockerAppears

Spec == Init /\ [][Next]_vars

TypeOK == ended => disposition \in Dispositions

\* F1: every write after the first is authorized by a read taken after the previous write.
AuthorizedByFreshRead == \A i \in DOMAIN log : log[i].auth = i - 1

\* F1: every write was authorized by a read that saw the stored owner and one client.
AuthorizedOnSameOwnerAndOneClient ==
  \A i \in DOMAIN log : log[i].seenOwner = "same" /\ log[i].seenN = 1

\* D3: the modal check ran before the first write and found no blocker.
ModalCheckedBeforeFirstWrite ==
  \A i \in DOMAIN log : log[i].modalChecked /\ ~log[i].modalBlocked

\* F2: no error after the first write is not_delivered.
NoNotDeliveredAfterWrite == (ended /\ nwrites > 0) => disposition # "not_delivered"
====
