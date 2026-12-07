# Linux specs

Checked with TLC from tla2tools 1.8.0 (`TLC2 Version 2026.12.03.193208`, pinned by sha256 in `scripts/check-specs.sh`).
Run everything: `bash scripts/check-specs.sh` (about 5 s; needs `java` on PATH). The script runs every `specs/linux/*.cfg`.
The first line of a config says what TLC must report: `\* expect: pass` or `\* expect: violate <Name>`.
Run one: `cd specs/linux && java -cp <jar> tlc2.TLC -config ProviderLifecycleFixed.cfg ProviderLifecycle.tla`.

## ProviderLifecycle.tla

Models the Linux sandbox provider (`providers/linux/provider.sh`, `providers/linux/session.sh`) under crash recovery, pid reuse and a
stalled display, with the facts from probe P12. Five processes: leader, session bus (with the registry), display, window manager, and one
launched app in its own process group. A process is live, dead, or a pid held by an unrelated process (`reused`, start time differs).
The leader and the app have a recorded pid and start time. The leader can be SIGKILLed at any step; any live process can be killed; the
display and the registry can stall. One lifecycle: start, stages, optional exec, then stop or rm.

| Action | Provider function it names |
|---|---|
| Start | `provider.sh` `do_start` (leader record written) |
| LeaderStage | `session.sh` `run_leader` (bus, display, window manager, `guest.env`) |
| Kill, StallDisplay, StallRegistry, PidReuse | outside events (SIGKILL, SIGSTOP and SIGCONT, a pid taken by another process; P12-2, P12-3, P12-15, P12-18) |
| ExecLaunch, ExecRecord | `provider.sh` `do_exec`, `session.sh` `record_launched` |
| Status | `session.sh` `health_check` and `compute_phase` |
| Begin("stop"), Begin("rm") | `provider.sh` `do_stop`, `do_rm` (rm is refused while the leader is alive) |
| SweepCollect | `session.sh` `collect_targets` (`environment_members` plus `recorded_members`) |
| SweepSignal | `session.sh` `signal_targets`, `signal_process` |
| SweepSettle | `session.sh` `wait_until_no_targets`, then `finish_stop` |

Constants: `EXEC_LOCKED` (FALSE: `exec` decides running and spawns without the sandbox lock, so the spawn can land after stop swept), `SWEEP` (FALSE: stop signals only the process group of a live leader, the pre-fix design), `STARTTIME_CHECK` (FALSE: a pid
alone names a process), `HEALTH_BY_PROTOCOL` (FALSE: a socket file and a bus name count as healthy).

Properties: `RunningMeansAnswered` (status `running` only if both bounded answers succeeded in that status call), `StopLeavesNoMember`
(after stop completes, no member is live), `NeverSignalNonMember` (no signal to a pid held by a process with another start time),
`RmOnlyWhenStopped` (rm completes only with no member live).

| Config | Meaning | TLC verdict (workers 1) |
|---|---|---|
| ProviderLifecycleFixed.cfg | all three TRUE, all four properties | No error. 288410 states generated, 44101 distinct, depth 24 |
| ProviderLifecycle.cfg | all three FALSE (today's pre-fix design) | `Invariant StopLeavesNoMember is violated`, depth 7 |
| ProviderLifecycleNoSweep.cfg | only `SWEEP` FALSE | `Invariant StopLeavesNoMember is violated`, depth 7 |
| ProviderLifecycleNoSweepRm.cfg | only `SWEEP` FALSE, rm | `Invariant RmOnlyWhenStopped is violated`, depth 7 |
| ProviderLifecycleNoStartTime.cfg | only `STARTTIME_CHECK` FALSE | `Invariant NeverSignalNonMember is violated`, depth 7 |
| ProviderLifecycleNoExecLock.cfg | only `EXEC_LOCKED` FALSE | `Invariant StopLeavesNoMember is violated` |
| ProviderLifecycleNoProtocol.cfg | only `HEALTH_BY_PROTOCOL` FALSE | `Invariant RunningMeansAnswered is violated`, depth 8 |

Pre-fix trace (`SWEEP` FALSE, P12-15): Start, LeaderStage (the session bus starts), SIGKILL of the leader, Begin("stop"), SweepCollect
(the leader is not alive, so the target set is empty), SweepSettle sets `stopDone` while the session bus is live. The same shape with the
display or the app fails too: the app has its own process group, so a group signal never reaches it (P12-12).
Pid reuse trace (`STARTTIME_CHECK` FALSE): Start, SIGKILL of the leader, PidReuse(leader), stop collects the reused pid from the record
and signals the unrelated process.

Assumptions and limits:
- One lifecycle (no restart after stop or rm), one app, one unrelated process taking one recorded pid. No fairness (safety only).
- TERM and KILL are one step: a signalled member dies. The `TIMEOUT` path of a member that survives KILL is not modeled.
- A launched app keeps `XDG_RUNTIME_DIR` in its environment, as `exec` sets it (P12-13 covers the removal at launch). An app that clears
  its own environment after start, and runs before `record_launched` records it, is outside this model and is not measured by P12.
- A pid reuser that carries the runtime directory in its environment is a member by the environment rule, so only the recorded start
  time protects it; the model treats the reuser as having no runtime directory in its environment.
- A leader spawning a process after the sweep started is covered by the re-collect loop in `SweepSettle`; the sweep never ends while a
  live process remains.
- Status and the health answers are read in one atomic step; the real bounded calls are separate exchanges with a time gap.
