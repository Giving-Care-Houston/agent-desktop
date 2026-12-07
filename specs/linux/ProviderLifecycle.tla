---- MODULE ProviderLifecycle ----
EXTENDS Naturals

CONSTANTS SWEEP, STARTTIME_CHECK, HEALTH_BY_PROTOCOL, EXEC_LOCKED

Procs == {"leader", "bus", "display", "wm", "app"}
Group == {"leader", "bus", "display", "wm"}
Recorded == {"leader", "app"}

VARIABLES st, rec, stage, dstall, rstall, sock,
          mode, sp, targets, stopDone, removed, sigNonMember,
          out, ansD, ansR
vars == <<st, rec, stage, dstall, rstall, sock, mode, sp, targets, stopDone, removed,
          sigNonMember, out, ansD, ansR>>

Live(p) == st[p] = "live"
AnyLive == \E p \in Procs : Live(p)
PidHeld(p) == Live(p) \/ (~STARTTIME_CHECK /\ st[p] = "reused")
LeaderAlive == rec["leader"] /\ PidHeld("leader")

Init ==
  /\ st = [p \in Procs |-> "none"]
  /\ rec = [p \in Recorded |-> FALSE]
  /\ stage = 0
  /\ dstall = FALSE
  /\ rstall = FALSE
  /\ sock = FALSE
  /\ mode = "none"
  /\ sp = "idle"
  /\ targets = {}
  /\ stopDone = FALSE
  /\ removed = FALSE
  /\ sigNonMember = FALSE
  /\ out = "none"
  /\ ansD = FALSE
  /\ ansR = FALSE

Idle == mode = "none"

\* provider.sh do_start: the leader process starts and writes its record (pid + starttime).
Start ==
  /\ Idle /\ ~removed /\ ~stopDone /\ st["leader"] = "none" /\ ~rec["leader"]
  /\ st' = [st EXCEPT !["leader"] = "live"]
  /\ rec' = [rec EXCEPT !["leader"] = TRUE]
  /\ UNCHANGED <<stage, dstall, rstall, sock, mode, sp, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

\* session.sh run_leader stages: session bus and accessibility bus, Xvfb, window manager, guest.env.
LeaderStage ==
  /\ Idle /\ Live("leader") /\ stage < 4
  /\ stage' = stage + 1
  /\ st' = IF stage = 0 THEN [st EXCEPT !["bus"] = "live"]
           ELSE IF stage = 1 THEN [st EXCEPT !["display"] = "live"]
           ELSE IF stage = 2 THEN [st EXCEPT !["wm"] = "live"]
           ELSE st
  /\ sock' = IF stage = 1 THEN TRUE ELSE sock
  /\ UNCHANGED <<rec, dstall, rstall, mode, sp, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

\* An outside SIGKILL (or crash) of any live process: the session leader at any step, or a member.
Kill(p) ==
  /\ Live(p)
  /\ st' = [st EXCEPT ![p] = "dead"]
  /\ UNCHANGED <<rec, stage, dstall, rstall, sock, mode, sp, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

\* An unrelated process takes the pid of a dead recorded process (probe P12-18).
PidReuse(p) ==
  /\ p \in Recorded /\ rec[p] /\ st[p] = "dead"
  /\ st' = [st EXCEPT ![p] = "reused"]
  /\ UNCHANGED <<rec, stage, dstall, rstall, sock, mode, sp, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

\* SIGSTOP and SIGCONT of the X server or the accessibility registry (probes P12-2, P12-3).
StallDisplay ==
  /\ Live("display")
  /\ dstall' = ~dstall
  /\ UNCHANGED <<st, rec, stage, rstall, sock, mode, sp, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

StallRegistry ==
  /\ Live("bus")
  /\ rstall' = ~rstall
  /\ UNCHANGED <<st, rec, stage, dstall, sock, mode, sp, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

\* provider.sh do_exec: setsid app with XDG_RUNTIME_DIR in its environment, in its own process group.
\* EXEC_LOCKED: the running check and the spawn happen under the sandbox lock, so they never overlap stop or rm.
\* Not locked: the check passed earlier (stage = 4 was reached), and the spawn may land during or after a sweep.
ExecLaunch ==
  /\ stage = 4 /\ st["app"] = "none"
  /\ (EXEC_LOCKED => (Idle /\ Live("leader")))
  /\ st' = [st EXCEPT !["app"] = "live"]
  /\ UNCHANGED <<rec, stage, dstall, rstall, sock, mode, sp, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

\* session.sh record_launched: records pid + starttime of a launched process that is still alive.
ExecRecord ==
  /\ Live("app") /\ ~rec["app"]
  /\ rec' = [rec EXCEPT !["app"] = TRUE]
  /\ UNCHANGED <<st, stage, dstall, rstall, sock, mode, sp, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

DisplayAnswers == Live("display") /\ ~dstall
RegistryAnswers == Live("bus") /\ ~rstall

\* session.sh health_check + compute_phase: one status call. The two answers are read in the same step as the verdict.
Status ==
  /\ Idle /\ LeaderAlive /\ stage = 4
  /\ ansD' = DisplayAnswers
  /\ ansR' = RegistryAnswers
  /\ out' = IF (IF HEALTH_BY_PROTOCOL THEN DisplayAnswers /\ RegistryAnswers ELSE sock /\ Live("bus"))
            THEN "running" ELSE "other"
  /\ UNCHANGED <<st, rec, stage, dstall, rstall, sock, mode, sp, targets, stopDone, removed, sigNonMember>>

\* session.sh collect_targets (SWEEP): environment_members plus recorded_members. Pre-fix: the leader's process group.
Collect ==
  IF SWEEP
  THEN {p \in Procs : Live(p)} \cup {p \in Recorded : rec[p] /\ PidHeld(p)}
  ELSE IF LeaderAlive THEN {p \in Group : PidHeld(p)} ELSE {}

\* provider.sh do_stop and do_rm entry. Rm is refused while the leader is alive (compute_phase running or working).
Begin(m) ==
  /\ mode = "none" /\ ~removed
  /\ IF m = "stop" THEN ~stopDone ELSE ~LeaderAlive
  /\ mode' = m /\ sp' = "collect"
  /\ UNCHANGED <<st, rec, stage, dstall, rstall, sock, targets, stopDone, removed, sigNonMember, out, ansD, ansR>>

\* session.sh sweep_session: collect_targets.
SweepCollect ==
  /\ sp = "collect"
  /\ targets' = Collect
  /\ sp' = "signal"
  /\ UNCHANGED <<st, rec, stage, dstall, rstall, sock, mode, stopDone, removed, sigNonMember, out, ansD, ansR>>

\* session.sh signal_process: kill one target. With STARTTIME_CHECK the starttime is read again first.
SweepSignal(p) ==
  /\ sp = "signal" /\ p \in targets
  /\ targets' = targets \ {p}
  /\ IF Live(p)
     THEN /\ st' = [st EXCEPT ![p] = "dead"]
          /\ UNCHANGED sigNonMember
     ELSE IF st[p] = "reused" /\ ~STARTTIME_CHECK
     THEN /\ st' = [st EXCEPT ![p] = "gone"]
          /\ sigNonMember' = TRUE
     ELSE UNCHANGED <<st, sigNonMember>>
  /\ UNCHANGED <<rec, stage, dstall, rstall, sock, mode, sp, stopDone, removed, out, ansD, ansR>>

\* session.sh wait_until_no_targets: collect again; loop while anything is left. Pre-fix: one round, no re-check.
SweepSettle ==
  /\ sp = "signal" /\ targets = {}
  /\ IF SWEEP /\ Collect # {}
     THEN /\ sp' = "collect"
          /\ UNCHANGED <<stopDone, removed, sock, mode>>
     ELSE /\ sp' = "idle"
          /\ mode' = "none"
          /\ stopDone' = (stopDone \/ mode = "stop")
          /\ removed' = (removed \/ mode = "rm")
          /\ sock' = FALSE
  /\ UNCHANGED <<st, rec, stage, dstall, rstall, targets, sigNonMember, out, ansD, ansR>>

Stutter == UNCHANGED vars

Next ==
  \/ Start \/ LeaderStage \/ StallDisplay \/ StallRegistry \/ ExecLaunch \/ ExecRecord \/ Status
  \/ \E p \in Procs : Kill(p)
  \/ \E p \in Recorded : PidReuse(p)
  \/ Begin("stop") \/ Begin("rm") \/ SweepCollect \/ SweepSettle
  \/ \E p \in Procs : SweepSignal(p)
  \/ Stutter

Spec == Init /\ [][Next]_vars

RunningMeansAnswered == out = "running" => (ansD /\ ansR)
StopLeavesNoMember == stopDone => ~AnyLive
NeverSignalNonMember == ~sigNonMember
RmOnlyWhenStopped == removed => ~AnyLive
====
