---- MODULE GroupSignal ----
\* The bounded runner (bounded_command.rs) and the interrupt handler (interrupt_forwarding.rs) stop a child's
\* process group with kill(-group). The group id is the leader's pid. Once this process reaps the leader and no
\* member runs, the kernel may give that id to an unrelated group, so a later kill(-group) lands there.
\* One run, one leader, one forwarded interrupt that may arrive at any step.
EXTENDS Naturals

CONSTANTS ObserveWithoutReap, HandlerKeepsLeader, ReleaseBeforeReap, Quiesce

\* leader: running, zombie (exited, its pid and so the group id still held) or reaped.
\* slot: the run's ActiveGroup slot holds the group id, so the handler signals it.
VARIABLES leader, slot, inFlight, mainPc, handlerPc, handlerSaw, strayed
vars == <<leader, slot, inFlight, mainPc, handlerPc, handlerSaw, strayed>>

Init ==
  /\ leader = "running"
  /\ slot = TRUE
  /\ inFlight = 0
  /\ mainPc = "wait"
  /\ handlerPc = "idle"
  /\ handlerSaw = FALSE
  /\ strayed = FALSE

\* kill(-group, signal): records a signal that may reach a stranger. SIGKILL also ends a running leader.
SignalGroup(kill) ==
  /\ strayed' = (strayed \/ leader = "reaped")
  /\ leader' = IF kill /\ leader = "running" THEN "zombie" ELSE leader

\* The command exits on its own or on the group SIGTERM.
LeaderExits ==
  /\ leader = "running"
  /\ leader' = "zombie"
  /\ UNCHANGED <<slot, inFlight, mainPc, handlerPc, handlerSaw, strayed>>

\* bounded_command::wait_for_exit. Before the fix try_wait reaped the leader it observed; after it waitid with
\* WNOWAIT observes the exit and keeps the zombie. A leader that someone else reaped (ECHILD) is never signalled
\* after the fix.
MainObserveExit ==
  /\ mainPc = "wait"
  /\ leader # "running"
  /\ mainPc' = IF leader = "reaped" /\ ObserveWithoutReap THEN "release" ELSE "term"
  /\ leader' = IF ObserveWithoutReap THEN leader ELSE "reaped"
  /\ UNCHANGED <<slot, inFlight, handlerPc, handlerSaw, strayed>>

\* bounded_command::stop_group, the SIGTERM.
MainTerm ==
  /\ mainPc = "term"
  /\ SignalGroup(FALSE)
  /\ mainPc' = "grace"
  /\ UNCHANGED <<slot, inFlight, handlerPc, handlerSaw>>

\* bounded_command::stop_group, the grace loop. Before the fix it reaped with try_wait while it waited.
MainGrace ==
  /\ mainPc = "grace"
  /\ mainPc' = "kill"
  /\ leader' = IF ~ObserveWithoutReap /\ leader = "zombie" THEN "reaped" ELSE leader
  /\ UNCHANGED <<slot, inFlight, handlerPc, handlerSaw, strayed>>

\* bounded_command::stop_group, the SIGKILL.
MainKill ==
  /\ mainPc = "kill"
  /\ SignalGroup(TRUE)
  /\ mainPc' = IF ReleaseBeforeReap THEN "release" ELSE "reap"
  /\ UNCHANGED <<slot, inFlight, handlerPc, handlerSaw>>

\* ActiveGroup::release takes the group out of the slot. Before the fix only its Drop did, after the reap.
MainRelease ==
  /\ mainPc = "release"
  /\ slot' = FALSE
  /\ mainPc' = IF ReleaseBeforeReap THEN "quiesce" ELSE "done"
  /\ UNCHANGED <<leader, inFlight, handlerPc, handlerSaw, strayed>>

\* ActiveGroup::release waits until no handler that may have read the slot still runs.
MainQuiesce ==
  /\ mainPc = "quiesce"
  /\ (Quiesce => inFlight = 0)
  /\ mainPc' = "reap"
  /\ UNCHANGED <<leader, slot, inFlight, handlerPc, handlerSaw, strayed>>

\* bounded_command::reap, the one try_wait that frees the pid.
MainReap ==
  /\ mainPc = "reap"
  /\ leader # "running"
  /\ leader' = "reaped"
  /\ mainPc' = IF ReleaseBeforeReap THEN "done" ELSE "release"
  /\ UNCHANGED <<slot, inFlight, handlerPc, handlerSaw, strayed>>

\* interrupt_forwarding::forward: the handler enters and counts itself in flight.
HandlerEnter ==
  /\ handlerPc = "idle"
  /\ inFlight' = inFlight + 1
  /\ handlerPc' = "termRead"
  /\ UNCHANGED <<leader, slot, mainPc, handlerSaw, strayed>>

\* stop_all_groups: for_each_group loads the slot, then kill(-group, SIGTERM) on what it loaded.
HandlerTermRead ==
  /\ handlerPc = "termRead"
  /\ handlerSaw' = slot
  /\ handlerPc' = "termSend"
  /\ UNCHANGED <<leader, slot, inFlight, mainPc, strayed>>

HandlerTermSend ==
  /\ handlerPc = "termSend"
  /\ IF handlerSaw THEN SignalGroup(FALSE) ELSE UNCHANGED <<leader, strayed>>
  /\ handlerPc' = "poll"
  /\ UNCHANGED <<slot, inFlight, mainPc, handlerSaw>>

\* stop_all_groups, the grace poll. Before the fix it reaped the leader with waitpid.
HandlerPoll ==
  /\ handlerPc = "poll"
  /\ leader' = IF ~HandlerKeepsLeader /\ slot /\ leader = "zombie" THEN "reaped" ELSE leader
  /\ handlerPc' = "killRead"
  /\ UNCHANGED <<slot, inFlight, mainPc, handlerSaw, strayed>>

HandlerKillRead ==
  /\ handlerPc = "killRead"
  /\ handlerSaw' = slot
  /\ handlerPc' = "killSend"
  /\ UNCHANGED <<leader, slot, inFlight, mainPc, strayed>>

HandlerKillSend ==
  /\ handlerPc = "killSend"
  /\ IF handlerSaw THEN SignalGroup(TRUE) ELSE UNCHANGED <<leader, strayed>>
  /\ handlerPc' = "exit"
  /\ UNCHANGED <<slot, inFlight, mainPc, handlerSaw>>

\* forward: the handler leaves before it chains to the host's handler.
HandlerExit ==
  /\ handlerPc = "exit"
  /\ inFlight' = inFlight - 1
  /\ handlerPc' = "done"
  /\ UNCHANGED <<leader, slot, mainPc, handlerSaw, strayed>>

Next == LeaderExits \/ MainObserveExit \/ MainTerm \/ MainGrace \/ MainKill \/ MainRelease \/ MainQuiesce
        \/ MainReap \/ HandlerEnter \/ HandlerTermRead \/ HandlerTermSend \/ HandlerPoll \/ HandlerKillRead
        \/ HandlerKillSend \/ HandlerExit

Spec == Init /\ [][Next]_vars

\* A signal goes to the group only while this process holds its leader unreaped.
SignalOnlyWhileLeaderHeld == ~strayed

\* The run ends with its leader reaped once the handler is gone: no zombie is left behind.
ReapedAtEnd == (mainPc = "done" /\ handlerPc \in {"idle", "done"}) => leader = "reaped"
====
