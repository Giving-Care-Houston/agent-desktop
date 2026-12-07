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


## SessionEpoch.tla

Models the epoch race measured by probe P1 (rows P1-2 to P1-8): the endpoint scope that `get` samples, the open that reads
the environment again, the slot publish, `guid_for` plus the walk, the lost-bus state, and the `KNOWN` toolkit map.
Two threads call `get`, one observation runs, and the environment can change at any step. Five constants switch the U5b fix elements.

| Action | Rust function it names |
|---|---|
| GetSample | `system/context/cached_connection.rs` `get` (environment read, drop on scope change, reuse) |
| GetOpen | `system/bus/opening.rs` open path (`FixOnce`: reads the sampled values, not the environment) |
| GetPublish | `cached_connection::get` second lock (`FixCommit`: publish only if the scope is unchanged) |
| CloseConnection | `cached_connection::forget` |
| ObserveGuid, ObserveWalk | `tree/observe/token_scope.rs` `guid_for`, `tree/walk/walker.rs` (`FixOneConn`: one handle) |
| UseToolkit | `tree/live_read/live_offscreen.rs` `toolkit_of` and `KNOWN` (`FixKnownKey`: key by bus, not unique name) |
| FlipBus, FlipDesktopType | another thread editing the process environment |

`FixLostKey` changes `Key`, the scope that `get` and `state` compare: bus authority only, not the full environment.

Properties: `SlotCoherent`, `ObservationCoherent`, `NoCrossBusToolkit`, `NoStalePublish`, `CallsCoherent`, and the action property
`LostSurvivesDesktopTypeEdit`.

Assumptions and limits: two buses (A, B), two desktop types, two concurrent `get` calls (single shot), one observation, one
unique name shared by both buses. The owner and process instance parts of the `KNOWN` key are not modeled; only the bus part is.
Connection close is a nondeterministic step. No fairness is assumed (safety properties only).

| Config | Meaning | TLC verdict (workers 1) |
|---|---|---|
| SessionEpochFixed.cfg | all five fixes | No error. 743732 states generated, 126992 distinct, depth 17 |
| SessionEpoch.cfg | no fix (today's code) | `Invariant NoCrossBusToolkit is violated` (P1-7), depth 3 |
| SessionEpochPreFixSlot.cfg | no fix, only `SlotCoherent` | `Invariant SlotCoherent is violated` (P1-3, P1-4) |
| SessionEpochNoOnce.cfg | fixed, without read-once | `Invariant SlotCoherent is violated`, depth 6 |
| SessionEpochNoCommit.cfg | fixed, without compare-and-commit | `Invariant NoStalePublish is violated`, depth 5 |
| SessionEpochNoOneConn.cfg | fixed, without one handle per observation | `Invariant ObservationCoherent is violated`, depth 4 (P1-5) |
| SessionEpochNoLostKey.cfg | fixed, lost state keyed by full scope | `Action property LostSurvivesDesktopTypeEdit is violated`, depth 4 (P1-2) |
| SessionEpochNoKnownKey.cfg | fixed, `KNOWN` keyed by unique name | `Invariant NoCrossBusToolkit is violated`, depth 3 (P1-7) |

Pre-fix trace for P1-3 (SessionEpochNoOnce, which differs from the pre-fix code only in the other fixes): GetSample(c1) with env A,
FlipBus to B, GetOpen(c1) connects B, FlipBus back to A, GetPublish(c1) stores bus B under scope A. The slot stays wrong while env stays A (P1-4).

Finding: with read-once on, compare-and-commit is not needed for `SlotCoherent`. It guards a different property,
`NoStalePublish` (no publish under a scope that changed during the open). Without read-once, compare-and-commit alone does not
fix `SlotCoherent`, because the environment can return to A before the publish.

## SurfaceOp.tla

Models one window operation of `system/window/window_op*.rs` as a transaction over the surface reads of U12: read the frame, decide,
write, read again; a follow-up write (the resize move-back, restore's unmaximize then place give-back) needs a new read. The
environment can resize the window, replace the owner process, or add a twin frame at any step. At most two writes per operation.

| Action | Rust function it names |
|---|---|
| ReadSurface | `system/window/surface_read.rs` `read_surface` |
| Settle | `system/window/window_op.rs` `settle`: the client facts it polls are read fresh, so it is a `ReadSurface` for the next decision |
| WriteWindow | `system/x11/control/control_send.rs` `write_window` |
| UserResize, OwnerReplaced, TwinAppears | outside events (a user drag, pid reuse, a second frame of the same title) |

Constants: `FreshRead` (FALSE: the read taken before the first write authorizes every later write, the pre-fix design) and
`AuthCheck` (FALSE: a write is made whatever the read saw).

Properties: `AuthorizedByFreshRead` (every write is authorized by a read taken after the previous write) and
`AuthorizedOnSameOwnerAndOneClient` (the authorizing read saw the stored owner and exactly one client).

| Config | Meaning | TLC verdict (workers 1) |
|---|---|---|
| SurfaceOpFixed.cfg | both fixes, both properties | No error. 493 states generated, 117 distinct, depth 10 |
| SurfaceOpPreFix.cfg | `FreshRead` FALSE (follow-up write on the before read) | `Invariant AuthorizedByFreshRead is violated`, depth 4 |
| SurfaceOpNoAuthCheck.cfg | `AuthCheck` FALSE | `Invariant AuthorizedOnSameOwnerAndOneClient is violated`, depth 4 |

Pre-fix trace: ReadSurface, WriteWindow, WriteWindow. The second write carries the stamp of the read taken before the first write.
NoAuthCheck trace: OwnerReplaced, ReadSurface (sees the replaced owner), WriteWindow.

Assumptions and limits: the owner check inside `write_window` is atomic with the write, so a change between a fresh read and its
write is not modeled; one owner, one frame, at most two clients; no fairness (safety only).

## FocusActivate.tla

Models `system/focus/focus_window.rs` `run`: up to four activation writes (switch desktop, lift, timed activate, untimed resend), each
needing a surface read taken after the previous write, and a modal-blocker check before the first write. The environment can replace
the owner, add a twin client, or open a modal blocker at any step. TLC 2026.12.03 (rev 5073dc5), `-workers 1`, safety only.

| Action | Rust function it names |
|---|---|
| ReadSurface | `FocusWorld::surface` read through `focus_gate::first_client` (R0) and `focus_gate::reauthorize` (before each later write) |
| ModalBlocker | `FocusWorld::modal_blocker` (`focus_send::transient_dialogs` plus an AT-SPI MODAL frame of the app) |
| Write | `focus_send::switch_desktop`, `restore_minimized::lift`, `control_send::activate_window` timed and untimed |
| Stop | the `map_err` at the end of `focus_window::run` that stamps the prior delivery |
| OwnerReplaced, TwinAppears, BlockerAppears | outside events |

Properties: `AuthorizedByFreshRead`, `AuthorizedOnSameOwnerAndOneClient`, `ModalCheckedBeforeFirstWrite`, `NoNotDeliveredAfterWrite`.

| Config | Meaning | TLC verdict |
|---|---|---|
| FocusActivateFixed.cfg | all guards | No error. 1112 states generated, 338 distinct, depth 15 |
| FocusActivatePreFix.cfg | `FreshRead` FALSE (the resend reuses the first read) | `Invariant AuthorizedByFreshRead is violated`, depth 5 |
| FocusActivateNoAuthCheck.cfg | `AuthCheck` FALSE | `Invariant AuthorizedOnSameOwnerAndOneClient is violated` |
| FocusActivateNoModalCheck.cfg | `ModalFirst` FALSE | `Invariant ModalCheckedBeforeFirstWrite is violated` |
| FocusActivateNotDeliveredAfterWrite.cfg | an error after a write reads not_delivered | `Invariant NoNotDeliveredAfterWrite is violated` |

Assumptions and limits: the write is atomic with its owner check; one owner, at most two clients; the post-write modal case only
checks the disposition, not `focus_outcome`.
