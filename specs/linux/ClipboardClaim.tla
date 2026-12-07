---- MODULE ClipboardClaim ----
EXTENDS Naturals

CONSTANTS VERIFY_BYTES, CRASH_UNKNOWN, COMPETITOR_CHECK, NO_REPLAY, LIVE_CHECK, ABORT_KILL, PRIOR_GUARD,
          WL_UNVERIFIED, WL_BYTES

VARIABLES route, prior, c, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead,
          readDone, readSrc, loc, locBad, laterDone, result, wl, xw, compSame
vars == <<route, prior, c, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead,
          readDone, readSrc, loc, locBad, laterDone, result, wl, xw, compSame>>

OwnerAlive == owner \in {"launched", "claimed", "recorded"}

\* set_clear.rs routed: route_for picks X11 (a detached owner) or the wl-copy tool (a Wayland session with
\* wl-copy and wl-paste on PATH). The route never changes during a set.
Init ==
  /\ route \in {"x11", "wayland"}
  /\ prior \in {"none", "held"}
  /\ c = "idle"
  /\ owner = "none"
  /\ sel = IF prior = "held" THEN "prior" ELSE "none"
  /\ rec = FALSE
  /\ everClaimed = FALSE
  /\ diedPre = FALSE
  /\ compUsed = FALSE
  /\ compBeforeRead = FALSE
  /\ readDone = FALSE
  /\ readSrc = "none"
  /\ loc = "none"
  /\ locBad = FALSE
  /\ laterDone = FALSE
  /\ result = "none"
  /\ wl = "none"
  /\ xw = FALSE
  /\ compSame = FALSE

\* The record is usable as an owner: with LIVE_CHECK a dead owner pid means no owner (P9-7).
Resolve == IF rec /\ (~LIVE_CHECK \/ OwnerAlive) THEN "owner" ELSE "none"

\* set_clear.rs routed and wayland.rs ClipboardTools::set: wl-copy or wl-paste is missing (wayland.rs tools_missing),
\* or wl-copy refuses for a known cause before it claims (wayland_errors.rs classify, failure_error), so no owner
\* exists. Without NO_REPLAY the CLI replays the set through XWayland.
WaylandRefuse ==
  /\ route = "wayland" /\ c = "idle"
  /\ wl' = "failed"
  /\ xw' = ~NO_REPLAY
  /\ result' = IF NO_REPLAY THEN "failed" ELSE "unverified"
  /\ c' = "done"
  /\ UNCHANGED <<route, prior, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, compSame>>

\* X11: set_clear.rs set_with calls start_owner (owner_spawn_spec.rs build_command, setsid) and waits for the
\* record. Wayland: wayland.rs ClipboardTools::write runs wl-copy on the bounded runner (bounded_command.rs run,
\* StreamMode::File), whose forked server is the owner and outlives the tool.
Launch ==
  /\ c = "idle"
  /\ owner' = "launched"
  /\ c' = IF route = "x11" THEN "await" ELSE "copy"
  /\ UNCHANGED <<route, prior, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, result, wl, xw, compSame>>

\* X11: owner_entry.rs run_owner calls owner_wire.rs claim. Wayland: the wl-copy server sets the selection.
OwnerClaim ==
  /\ owner = "launched"
  /\ owner' = "claimed"
  /\ sel' = "owner"
  /\ everClaimed' = TRUE
  /\ UNCHANGED <<route, prior, c, rec, diedPre, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, result, wl, xw, compSame>>

\* owner_entry.rs run_owner, owner_record.rs publish: the X11 owner publishes its record (pid, start time, window).
\* The wl-copy route keeps no record.
OwnerPublish ==
  /\ route = "x11" /\ owner = "claimed"
  /\ owner' = "recorded"
  /\ rec' = TRUE
  /\ UNCHANGED <<route, prior, c, sel, everClaimed, diedPre, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, result, wl, xw, compSame>>

\* SIGKILL or crash of the owner at any step (P9-7): the selection dies with it, the record stays. Only an X11 owner
\* that dies between its claim and its record is the helper death that must read unknown.
OwnerCrash ==
  /\ OwnerAlive
  /\ owner' = "gone"
  /\ sel' = IF sel = "owner" THEN "none" ELSE sel
  /\ diedPre' = (diedPre \/ (route = "x11" /\ owner = "claimed"))
  /\ UNCHANGED <<route, prior, c, rec, everClaimed, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, result, wl, xw, compSame>>

\* Another client sets the selection (P9-5, P9-6). Worst case: it offers the same types, and the same bytes
\* (compSame) or other bytes.
Competitor ==
  /\ ~compUsed
  /\ compUsed' = TRUE
  /\ sel' = "other"
  /\ compSame' \in BOOLEAN
  /\ compBeforeRead' = (compBeforeRead \/ (owner \in {"claimed", "recorded"} /\ ~readDone))
  /\ UNCHANGED <<route, prior, c, owner, rec, everClaimed, diedPre, readDone, readSrc, loc, locBad, laterDone, result, wl, xw>>

\* owner_serve.rs serve returns on OwnerEvent::Cleared, then owner_entry.rs run_owner calls owner_record.rs
\* remove_own (P9-5). The wl-copy server exits without a record to remove.
OwnerCancelExit ==
  /\ owner \in {"claimed", "recorded"} /\ sel = "other"
  /\ owner' = "gone"
  /\ rec' = FALSE
  /\ diedPre' = (diedPre \/ (route = "x11" /\ owner = "claimed"))
  /\ UNCHANGED <<route, prior, c, sel, everClaimed, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, result, wl, xw, compSame>>

\* owner_spawn.rs await_handshake (owner_record.rs read_handshake) and claim.rs Claim::recorded: the CLI sees the
\* record of its nonce. Without VERIFY_BYTES it reports verified here without any read.
SeeRecord ==
  /\ c = "await" /\ rec
  /\ IF VERIFY_BYTES
     THEN /\ c' = "locate" /\ result' = result
     ELSE /\ c' = "done" /\ result' = "verified"
  /\ UNCHANGED <<route, prior, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, wl, xw, compSame>>

\* set_clear.rs set_with on Handshake::Failed, Exited or TimedOut: the wait for the record ends. With ABORT_KILL the
\* CLI first kills and reaps the owner (owner_spawn.rs kill_and_reap) and then reads the selection (after_abort);
\* without it the owner stays alive after the read. The earlier clipboard counts as intact (not_delivered, "failed")
\* only when the same client still holds it, and only when there was an earlier one (PRIOR_GUARD).
AwaitTimeout ==
  /\ c = "await" /\ ~rec
  /\ LET selAfter == IF ABORT_KILL /\ sel = "owner" THEN "none" ELSE sel
         priorSel == IF prior = "held" THEN "prior" ELSE "none"
         intact == (selAfter = priorSel) /\ (prior = "held" \/ ~PRIOR_GUARD)
     IN /\ result' = IF CRASH_UNKNOWN
                        THEN (IF intact THEN "failed" ELSE "unknown")
                        ELSE (IF ~everClaimed THEN "failed" ELSE "verified")
        /\ sel' = selAfter
  /\ owner' = IF ABORT_KILL THEN "gone" ELSE owner
  /\ diedPre' = (diedPre \/ (ABORT_KILL /\ owner = "claimed"))
  /\ c' = "done"
  /\ UNCHANGED <<route, prior, rec, everClaimed, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, wl, xw, compSame>>

\* claim.rs Claim::observe_formats: the CLI resolves the owner from the record of the handshake and asks a fresh
\* connection whether that window holds the selection. With LIVE_CHECK a dead owner's record names no owner.
Locate ==
  /\ c = "locate"
  /\ loc' = Resolve
  /\ locBad' = (locBad \/ (Resolve = "owner" /\ ~OwnerAlive))
  /\ c' = IF Resolve = "owner" THEN "read" ELSE "done"
  /\ result' = IF Resolve = "owner" THEN result ELSE "unverified"
  /\ UNCHANGED <<route, prior, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, readDone, readSrc, laterDone, wl, xw, compSame>>

\* owner_record.rs records_in from a later set (the earlier records it retires) or set_clear.rs clear_with: the next
\* command resolves the owner from the same record; records_in drops a record whose pid has another start time.
LaterLocate ==
  /\ c = "done" /\ ~laterDone
  /\ laterDone' = TRUE
  /\ locBad' = (locBad \/ (Resolve = "owner" /\ ~OwnerAlive))
  /\ UNCHANGED <<route, prior, c, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, readDone, readSrc, loc, result, wl, xw, compSame>>

\* claim.rs Claim::observe_bytes through x11_requestor.rs X11Server::bytes. Any holder serves matching bytes (worst
\* case).
Read ==
  /\ c = "read"
  /\ readSrc' = sel
  /\ readDone' = TRUE
  /\ c' = "judge"
  /\ UNCHANGED <<route, prior, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, loc, locBad, laterDone, result, wl, xw, compSame>>

\* claim.rs Claim::observe_bytes (still_holds) and set_clear.rs set_with: the verdict from the read. Without
\* COMPETITOR_CHECK it accepts any holder that served the bytes.
Judge ==
  /\ c = "judge"
  /\ result' = IF readSrc = "owner" THEN "verified"
               ELSE IF readSrc = "other" /\ ~COMPETITOR_CHECK THEN "verified"
               ELSE "unverified"
  /\ c' = "done"
  /\ UNCHANGED <<route, prior, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, wl, xw, compSame>>

\* wayland.rs ClipboardTools::run: wl-copy ends. Exit 0 leads to the read; a timeout, a signal or an unknown failure
\* after the tool started is DeliverySemantics::uncertain ("unknown"), because its server may have claimed. Without
\* CRASH_UNKNOWN such a failure reads not_delivered ("failed").
WlCopyEnd(ok) ==
  /\ c = "copy"
  /\ c' = IF ok THEN "list" ELSE "done"
  /\ result' = IF ok THEN result ELSE (IF CRASH_UNKNOWN THEN "unknown" ELSE "failed")
  /\ UNCHANGED <<route, prior, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, readDone, readSrc, loc, locBad, laterDone, wl, xw, compSame>>

\* wayland.rs ClipboardTools::set reads the written type back (ClipboardTools::paste, wl-paste --no-newline --type)
\* and compares the bytes. Worst case every holder, the earlier one too, offers that type. The read cannot name the
\* client that served it, so a match is Ok ("accepted") but stays unverified: OperationReport::clipboard_written(false).
\* Anything else is x11_read.rs unresponsive, delivered_unverified. Without WL_BYTES only the type is checked
\* (wl-paste --list-types). Without WL_UNVERIFIED an accepted set counts as verified.
WlRead ==
  /\ c = "list"
  /\ readSrc' = sel
  /\ readDone' = TRUE
  /\ LET served == sel = "owner" \/ (sel = "other" /\ compSame)
         listed == sel \in {"owner", "other", "prior"}
         ok == IF WL_BYTES THEN served ELSE listed
     IN result' = IF ~ok THEN "unverified" ELSE IF WL_UNVERIFIED THEN "accepted" ELSE "verified"
  /\ c' = "done"
  /\ UNCHANGED <<route, prior, owner, sel, rec, everClaimed, diedPre, compUsed, compBeforeRead, loc, locBad, laterDone, wl, xw, compSame>>

Finished == c = "done" /\ laterDone /\ UNCHANGED vars

Next ==
  \/ WaylandRefuse \/ Launch \/ OwnerClaim \/ OwnerPublish \/ OwnerCrash \/ Competitor
  \/ OwnerCancelExit \/ SeeRecord \/ AwaitTimeout \/ Locate \/ LaterLocate \/ Read \/ Judge
  \/ \E ok \in BOOLEAN : WlCopyEnd(ok)
  \/ WlRead \/ Finished

Spec == Init /\ [][Next]_vars

\* not_delivered is reported only when the owner never claimed the selection.
FailedMeansNeverClaimed == (result = "failed" /\ ~xw /\ wl # "failed") => ~everClaimed

NeverVerifiedWithoutBytes == result = "verified" => (readSrc = "owner" /\ loc = "owner")
CrashIsUnknown == diedPre => result \in {"none", "unknown"}
CompetitorIsUnverified == result = "verified" => ~compBeforeRead
NoReplayAcrossRoutes == ~(wl = "failed" /\ xw)
RecordNamesLiveOwner == ~locBad

\* A verified set had a record, unless a competitor cancelled the owner after the verdict (owner_record.rs remove_own).
RecordedWhenVerified == result = "verified" => (rec \/ compUsed)

\* The wl-copy route never proves its owner, so its set is never verified.
WaylandNeverVerified == route = "wayland" => result # "verified"

\* A Wayland set is Ok only when the read-back served the bytes it wrote.
WaylandOkServedBytes ==
  (route = "wayland" /\ result \in {"accepted", "verified"}) => (readSrc = "owner" \/ (readSrc = "other" /\ compSame))
====
