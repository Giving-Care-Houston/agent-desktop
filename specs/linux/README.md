# Linux specs

Checked with TLC from tla2tools 1.8.0 (`TLC2 Version 2026.12.03.193208`, pinned by sha256 in `scripts/check-specs.sh`).
Run everything: `bash scripts/check-specs.sh` (about 5 s; needs `java` on PATH). The script runs every `specs/linux/*.cfg`.
Last full run (2026-12-06, the PR8 final fixes integrated: P2 clipboard, held-record review, focus owner): `bash scripts/check-specs.sh` exit 0, 66 of 66 configs `ok` (each fixed config passes, each mutant violates its named property).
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
the owner, make it unprovable, add a twin client, or open a modal blocker at any step. TLC 2026.12.03 (rev 5073dc5), `-workers 1`,
safety only.

| Action | Rust function it names |
|---|---|
| ReadSurface | `FocusTxn::surface`, judged by `focus_plan::first_client` (R0) and `focus_plan::authorize` (before each later write) |
| ModalBlocker | `FocusTxn::modal_blocker` (`focus_send::transient_dialogs` plus an AT-SPI MODAL frame of the app) |
| Write | `FocusTxn::switch_desktop`, `FocusTxn::lift`, and `FocusTxn::send` and `FocusTxn::send_untimed` from `ask_and_wait` |
| Stop | `focus_plan::stamped` in the `map_err` at the end of `focus_window::run` |
| OwnerReplaced, OwnerUnverifiable, TwinAppears, BlockerAppears | outside events |

Constant `FirstAdmits` is the set of owners R0 lets authorize the first write: `{"same"}` is the code, `{"same", "unknown"}` is the
code before the R0 owner rule, which let an owner with no stored and no readable identity switch the desktop.

Properties: `AuthorizedByFreshRead`, `AuthorizedOnSameOwnerAndOneClient`, `ModalCheckedBeforeFirstWrite`, `NoNotDeliveredAfterWrite`.

| Config | Meaning | TLC verdict |
|---|---|---|
| FocusActivateFixed.cfg | all guards | No error. 2641 states generated, 702 distinct, depth 16 |
| FocusActivatePreFix.cfg | `FreshRead` FALSE (the resend reuses the first read) | `Invariant AuthorizedByFreshRead is violated`, depth 5 |
| FocusActivateNoAuthCheck.cfg | `AuthCheck` FALSE | `Invariant AuthorizedOnSameOwnerAndOneClient is violated`, depth 5 |
| FocusActivateNoModalCheck.cfg | `ModalFirst` FALSE | `Invariant ModalCheckedBeforeFirstWrite is violated`, depth 3 |
| FocusActivateNotDeliveredAfterWrite.cfg | an error after a write reads not_delivered | `Invariant NoNotDeliveredAfterWrite is violated`, depth 5 |
| FocusActivateUnknownOwner.cfg | R0 admits an unprovable owner | `Invariant AuthorizedOnSameOwnerAndOneClient is violated`, depth 5 |

UnknownOwner trace: ModalBlocker, OwnerUnverifiable, ReadSurface (sees `unknown`), Write.

Assumptions and limits: the properties judge what the authorizing read saw; an owner change between that read and its write is
outside them (the lift and both activation sends recheck the owner under a server grab in `OwnedWindow::run`; the desktop switch has
no check of its own, so its read is its only authorization). One owner, at most two clients; the post-write modal case only checks
the disposition, not `focus_outcome`. The environment can make a proven owner unprovable, which the code allows only when no
identity was stored, so the model is an over-approximation. A failed read is not a ReadSurface step: `focus_plan::first_client`
judges the client before an unproven owner, so it ends the run with the read's own cause, stamped with the prior delivery.

## ClipboardClaim.tla

Models one clipboard set as PR8 ships it, with the facts from probe P9. `set_clear.rs` `routed` picks one of two routes
and never changes it. On X11 a detached owner claims the selection and then publishes its record; the CLI waits for
the record, then reads the owner window, the offered targets and the bytes back. On Wayland the CLI runs `wl-copy`
on the bounded runner, whose forked server owns the selection, then reads the written type back with `wl-paste
--no-newline --type` and compares the bytes. The read cannot name the client that served it, so a match is `Ok`
(`accepted`) and that set is never verified. On either route an outside client can replace
the selection and the owner can crash at any step. `result` `verified` is the internal `Claim::BytesObserved`: the
public disposition of every successful set is `delivered_unverified` (`OperationReport::clipboard_written(false)`).

| Action | Rust function it names |
|---|---|
| WaylandRefuse | `set_clear.rs` `routed` and `wayland.rs` `tools_missing`, or a known-cause refusal of `wl-copy` (`wayland_errors.rs` `classify`, `failure_error`) |
| Launch | X11: `set_clear.rs` `set_with`, `start_owner` (`owner_spawn_spec.rs` `build_command`). Wayland: `wayland.rs` `ClipboardTools::write`, `run` (`bounded_command.rs` `run`, `StreamMode::File`) |
| OwnerClaim | X11: `owner_entry.rs` `run_owner`, `owner_wire.rs` `claim`. Wayland: the `wl-copy` server |
| OwnerPublish | `owner_record.rs` `publish` (X11 only) |
| OwnerCrash, Competitor | outside events (SIGKILL of the owner, P9-7; another client sets the selection, P9-5, P9-6) |
| OwnerCancelExit | `owner_serve.rs` `serve` returns on `OwnerEvent::Cleared`, then `owner_record.rs` `remove_own` |
| SeeRecord | `owner_spawn.rs` `await_handshake` (`owner_record.rs` `read_handshake`), `claim.rs` `Claim::recorded` |
| AwaitTimeout | `set_clear.rs` `set_with` on `Handshake::Failed`, `Exited` or `TimedOut`: `owner_spawn.rs` `kill_and_reap`, then `after_abort` |
| Locate | `claim.rs` `Claim::observe_formats` (the record's window holds the selection) |
| Read, Judge | `claim.rs` `Claim::observe_bytes` through `x11_requestor.rs` `X11Server::bytes`, then `set_with` |
| LaterLocate | `owner_record.rs` `records_in` from a later `set_with` or from `clear_with` |
| WlCopyEnd | `wayland.rs` `ClipboardTools::run`: exit 0, or `uncertain` after a timeout, a signal or an unknown failure |
| WlRead | `wayland.rs` `ClipboardTools::set` through `ClipboardTools::paste`; other bytes, no bytes or a failed read is `x11_read.rs` `unresponsive` |

Properties: `NeverVerifiedWithoutBytes`, `CrashIsUnknown`, `CompetitorIsUnverified`, `NoReplayAcrossRoutes`,
`RecordNamesLiveOwner`, `FailedMeansNeverClaimed`, `RecordedWhenVerified`, `WaylandNeverVerified`,
`WaylandOkServedBytes`. Each constant (`VERIFY_BYTES`, `CRASH_UNKNOWN`, `COMPETITOR_CHECK`, `NO_REPLAY`, `LIVE_CHECK`,
`ABORT_KILL`, `PRIOR_GUARD`, `WL_UNVERIFIED`, `WL_BYTES`) turns one guard off. A competitor offers the same types and
serves the same bytes or other bytes (`compSame`). On X11 the same bytes are the worst case, so the byte read-back alone
does not catch it and the owner-identity check stays. On Wayland every holder, the earlier one too, offers the written
type, so only the byte comparison keeps `Ok` from a holder that serves other bytes.

| Config | Meaning | TLC verdict (workers 1) |
|---|---|---|
| ClipboardClaimFixed.cfg | every guard on, all nine properties | No error. 1342 states generated, 696 distinct, depth 11 |
| ClipboardClaim.cfg | the pre-fix design (no byte read, crash, competitor, replay or live check) | `NeverVerifiedWithoutBytes` violated, depth 4 |
| ClipboardClaimNoBytes.cfg | `VERIFY_BYTES` FALSE | `NeverVerifiedWithoutBytes` violated, depth 5 (Launch, OwnerClaim, OwnerPublish, SeeRecord) |
| ClipboardClaimNoCrashUnknown.cfg | `CRASH_UNKNOWN` FALSE | `CrashIsUnknown` violated, depth 4 (Launch, OwnerClaim, AwaitTimeout) |
| ClipboardClaimNoRecord.cfg | `CRASH_UNKNOWN` FALSE | `RecordedWhenVerified` violated, depth 4 |
| ClipboardClaimNoCompetitorCheck.cfg | `COMPETITOR_CHECK` FALSE | `CompetitorIsUnverified` violated, depth 9 |
| ClipboardClaimNoReplayGuard.cfg | `NO_REPLAY` FALSE | `NoReplayAcrossRoutes` violated, depth 2 (WaylandRefuse) |
| ClipboardClaimNoLiveCheck.cfg | `LIVE_CHECK` FALSE | `RecordNamesLiveOwner` violated, depth 7 |
| ClipboardClaimNoAbortKill.cfg | `ABORT_KILL` FALSE | `FailedMeansNeverClaimed` violated, depth 4 (Launch, AwaitTimeout, OwnerClaim) |
| ClipboardClaimNoPriorGuard.cfg | `PRIOR_GUARD` FALSE | `FailedMeansNeverClaimed` violated, depth 4 |
| ClipboardClaimNoWlUnverified.cfg | `WL_UNVERIFIED` FALSE: an accepted read-back counts as verified | `WaylandNeverVerified` violated, depth 5 (Launch, OwnerClaim, WlCopyEnd, WlRead) |
| ClipboardClaimNoWlBytes.cfg | `WL_BYTES` FALSE: the pre-fix check of the listed type only | `WaylandOkServedBytes` violated, depth 4 (Launch, WlCopyEnd, WlRead accepts the earlier holder's type) |

Bounds: one CLI request, one owner, one competitor, one later lookup; no pid reuse; a prior owner never retakes the
selection during a set. PR10 replaces `wl-copy` with a data-control owner (`owner_data_control.rs`, read back through
`data_control_reader.rs`); that change adds its owner, its record and its byte read-back to this model, together with
the code it binds.

## ClipboardRetire.tla

Models the end of one X11 clipboard set once the owner's handshake is `Ready`, with one earlier recorded owner. The
owner publishes its record only after `owner_wire.rs` `claim` saw it hold the selection, so every earlier owner has
lost it by then. The set must signal each earlier owner whatever the read-back sees, and an owner keeps its record
until it is proven gone, so a later set or clear can still retire it. `clear_with` uses the same `retire`.

| Action | Rust function it names |
|---|---|
| Init | `owner_spawn.rs` `await_handshake` returned `Handshake::Ready`; `owner_record.rs` `records_in` read the earlier owner |
| RetireEarlier | `set_clear.rs` `retire` (`signal.rs` `send`, then `exits_within`) over every earlier record in `set_with` |
| Observe | `claim.rs` `Claim::observe_formats`, `Claim::observe_bytes` |
| Return | `set_with` returns `Ok` on `Claim::BytesObserved`, `x11_read.rs` `unresponsive` otherwise |
| EarlyCleared | `owner_serve.rs` `serve` returns on `OwnerEvent::Cleared`, then `owner_record.rs` `remove_own` |
| EarlyExit | a delivered TERM ends the owner after the bounded wait, leaving its record |
| Prune | `owner_record.rs` `records_in` drops the record of an owner that is gone |

Properties: `RetiredOnceClaimed`, no set that saw the handshake ends with an earlier owner still running and never
signalled; `RecordedWhileAlive`, an owner that may still run keeps its record. `RETIRE_ON_UNKNOWN` FALSE is the
pre-fix order, which retired only after `Claim::BytesObserved`. `KEEP_UNPROVEN` FALSE is the pre-fix `retire`, which
dropped the record whatever the signal did.

| Config | Meaning | TLC verdict (workers 1) |
|---|---|---|
| ClipboardRetireFixed.cfg | both guards on, both properties | No error. 65 states generated, 28 distinct, depth 5 |
| ClipboardRetireNoUnknownRetire.cfg | retire only after `Claim::BytesObserved` | `RetiredOnceClaimed` violated, depth 3 (Observe unknown, Return) |
| ClipboardRetireNoKeepUnproven.cfg | the record goes whatever the signal did | `RecordedWhileAlive` violated, depth 2 (RetireEarlier with a refused TERM) |

Bounds: one earlier owner; a refused or delivered TERM; the bounded wait sees the owner gone or not.

## DeliveryPlan.tla

Models the KTD7 delivery lifecycle (Idle, Requested, Resolved, Planned, Prepared, InFlight, the readbacks, Releasing) with the KTD13 held-input journal and the next command's sweep, and the focus write that comes before the first edge (D3, R15). One command, two routes, one compositor restart on the same socket path, one seat replacement, one modal dialog, a runtime directory that is present or absent; the injector can be killed at any step. TLC 2026.12.03 (rev 5073dc5), `-workers 1`, safety only, no fairness (`HeldEventuallyCleared` is the safety form: after the sweep nothing stays held). Each action's comment names the Rust function it models.

| Action | Rust function it names |
|---|---|
| Request | `deliver.rs` `request` (`Gesture::Standalone` refused by `reject_standalone`), `LinuxAdapter::key_event`, core `commands/input_hold_policy.rs` `reject` |
| Resolve, Plan | `deliver.rs` `decided` (its `Lifecycle` steps), `session_route::input_facts`, `deliver.rs` `decide`, `session_route::input_route_with` and `route_for` |
| CheckBlockers | `focus_window::run` through `FocusTxn::modal_blocker`, before its first activation write. X11 only: `actions/adapter.rs` `headed_focus_on` returns `Ok(None)` on a Wayland session, so no Wayland focus write is checked. Best effort: a blocker is known only when an X11 transient of the client maps one to one onto a showing modal frame; a failed or timed-out read finds none and the activation goes on |
| CheckRecordable | `target_keyboard.rs` `target_steps`: `LiveWorld::held_input_recordable` (`held_scope::require_recordable`) before `keyboard_focus::prepare`; `actions/adapter.rs` `headed_focus_on` before core activates the window; `key_dispatch.rs` `press_in` before the first gate |
| FocusWrite | `control_send::activate_window` from `focus_window::run`, `keyboard_focus::grab` through `LiveWorld::focus_target` in `keyboard_focus::prepare`, or the click into an editable field that `keyboard_focus_plan::Preparation` asks for |
| FocusRejected, RejectedRefuse | `keyboard_focus_plan::grab_verdict` returning `Ok(false)` for a GrabFocus the toolkit rejects (through `mutation::classify_write`), then `Preparation::see` and `Preparation::refuse`, reported through `Prepared::account` with `Prepared::Untouched` |
| FocusRefuse | `keyboard_focus_plan::grab_verdict` (`reply_lost`), `Preparation::refuse` (`after_focus`) |
| GateRefuse | the focus gate of `target_keyboard::target_steps`, run again by `x11::worker::gate_passed` and `edge_send::send_batch`; reported through `keyboard_focus::Prepared::account` |
| Connect | `x11::session::run_journaled` or `edge_send::attempt` (`WaylandSink::open`), then `HeldJournal::open` and `HeldJournal::arm` |
| ArmFail | `HeldJournal::open` or `HeldJournal::arm` failing in `x11::worker::execute` or `edge_send::attempt`; reported through `Prepared::account` |
| NothingToSend | `x11::worker::execute` with no plan, `ReleaseGuard::finish` |
| WriteDown | `ReleaseGuard::key` and `button` (`ReleaseGuard::edge`), or `EdgeLedger::begin_down` then `WaylandSink::emit` in `edge_send::send_batch` |
| WriteFail | `SinkError::Closed` (X11) or `session_bus::is_transport_failure` (Wayland) on the first write; on X11 `ReleaseGuard::edge` calls `ReleaseState::mark_started` before the write, so `ReleaseState::enrich_error` reports `delivery_uncertain` with `physical_delivery_started` |
| Readback | `x11::worker::execute` (`verify::check`) or `edge_send::drive` |
| BeginRelease, ReleaseUp | `ReleaseGuard::finish` (`release_everything`), or `edge_send::release_held`, `WaylandSink::finish`, `EdgeLedger::end_up` and `session_ended` |
| NewCommand, Sweep, SweepDone | `held_sweep::sweep` from the permissions hook, `HeldJournal::release_stale` and `release_stale_edges`, `HeldJournal::classify` |
| Kill, Restart, Reseat, OpenModal | outside events (SIGKILL, a compositor restart on the same path, a seat replacement, a modal dialog) |

WriteFail counts the attempted write in `written` and reports `uncertain`, as the code does. The PR8 model reported it through `LateReport` as `not_delivered`; that report on the fixed config violates `RefusalTruthful` at depth 7 (Request, Resolve, Plan, Connect, Restart, WriteFail). Not modelled: a `hold_receiver` refusal in `x11::worker::execute` before the first burst steps the lifecycle through InFlight and UnknownOrPartial to Finished, where the model ends it in Refused; no edge went out and its disposition stays `not_delivered`.

The phase table `deliver_phase.rs` `advance` must equal the phase edges of this model's `Next`:
`deliver_phase_tests.rs` `the_edge_table_is_the_fixed_models_phase_edges_over_every_pair` reads this file.

Constants: `JOURNAL`, `SCOPE_CHECK`, `SINGLE_ROUTE`, `REFUSE_STANDALONE`, `CHECK_BEFORE_FOCUS`, `FOCUS_TRUTH`, `RECORD_FIRST` (the runtime directory is checked before the focus write), `GATE_TRUTH` (a focus gate refusal after the focus write keeps that write in its report), `ARM_TRUTH` (a journal or first-write failure after the focus write keeps it), `GRAB_TRUTH` (a GrabFocus the toolkit rejects is no focus write). Properties: `NoFallbackAfterWrite`, `JournalBeforeDown`, `SweepScoped`, `HeldEventuallyCleared`, `StandaloneRefused`, `KnownBlockerUnsent` (a modal present at Plan never sees a focus write), `RefusalTruthful` (a Refused delivery reports not_delivered iff no focus write and no edge went out or was attempted, and names `focus_outcome` iff a focus write went out), `UnrecordableUnsent` (a session that cannot record held input never sees a focus write). Every refusal ends in `Refused` with a report; no refusal reaches `Finished`.

| Config | Meaning | TLC verdict (states generated, depth) |
|---|---|---|
| DeliveryPlanFixed.cfg | all ten constants TRUE | No error. 21778 states generated, 7248 distinct, depth 16 |
| DeliveryPlan.cfg | every constant FALSE: the pre-fix delivery (no journal when `XDG_RUNTIME_DIR` is unset) | `JournalBeforeDown` violated, 529 states, depth 6 |
| DeliveryPlanNoJournal.cfg | `JOURNAL` FALSE | `JournalBeforeDown` violated, 385 states, depth 6 |
| DeliveryPlanNoJournalHeld.cfg | `JOURNAL` FALSE | `HeldEventuallyCleared` violated, 3810 states, depth 9 |
| DeliveryPlanNoScope.cfg | `SCOPE_CHECK` FALSE: sweep by path | `SweepScoped` violated, 3869 states, depth 9 |
| DeliveryPlanNoSingleRoute.cfg | `SINGLE_ROUTE` FALSE | `NoFallbackAfterWrite` violated, 3911 states, depth 9 |
| DeliveryPlanNoRefuse.cfg | `REFUSE_STANDALONE` FALSE | `StandaloneRefused` violated, 15 states, depth 3 |
| DeliveryPlanNoBlockerCheck.cfg | `CHECK_BEFORE_FOCUS` FALSE: the D3 pre-fix path | `KnownBlockerUnsent` violated, 1296 states, depth 7 (OpenModal, Plan, CheckRecordable, FocusWrite) |
| DeliveryPlanNoFocusTruth.cfg | `FOCUS_TRUTH` FALSE: a lost GrabFocus reply reported not_delivered | `RefusalTruthful` violated, 1812 states, depth 8 (Plan, CheckBlockers, CheckRecordable, FocusWrite, FocusRefuse) |
| DeliveryPlanNoRecordFirst.cfg | `RECORD_FIRST` FALSE: GrabFocus before the runtime directory check | `UnrecordableUnsent` violated, 369 states, depth 6 (Plan, CheckBlockers, FocusWrite with no runtime directory) |
| DeliveryPlanNoGateTruth.cfg | `GATE_TRUTH` FALSE: focus shown, then lost before the first key, reported not_delivered | `RefusalTruthful` violated, 1820 states, depth 8 (Plan, CheckBlockers, CheckRecordable, FocusWrite(ok), GateRefuse) |
| DeliveryPlanNoArmTruth.cfg | `ARM_TRUTH` FALSE: the journal arm fails after GrabFocus, reported not_delivered | `RefusalTruthful` violated, 1822 states, depth 8 (Plan, CheckBlockers, CheckRecordable, FocusWrite(ok), ArmFail) |
| DeliveryPlanNoGrabTruth.cfg | `GRAB_TRUTH` FALSE: a GrabFocus the toolkit rejects, then a refusal reported as after a focus write | `RefusalTruthful` violated, 1829 states, depth 8 (Plan, CheckBlockers, CheckRecordable, FocusRejected, RejectedRefuse) |

The PR8 tip before the review fix had `RECORD_FIRST`, `GATE_TRUTH` and `ARM_TRUTH` FALSE; each of those three configs reproduces one review finding, and `target_keyboard::target_steps` with `keyboard_focus::Prepared::account` closes them (`ordering_tests.rs`: `an_unrecordable_session_refuses_before_any_focus_write_or_key`; `keyboard_focus_pointer_tests.rs`: `an_answered_grab_followed_by_a_refusal_reports_the_grab`; `keyboard_focus_tests.rs`: `a_session_with_no_runtime_directory_refuses_before_the_grab`). `GRAB_TRUTH` binds the rejected grab of `keyboard_focus_plan::grab_verdict` and `Preparation`: `keyboard_focus_pointer_tests.rs` `every_focus_outcome_clicks_only_an_unfocused_editable_field_and_reports_a_write_only_after_one` enumerates every input of the reducer (608 cases: focus read, 19 grab replies, the two settles, editable, click allowed), and `field_seam` runs the real prepare over an AT-SPI peer whose GrabFocus answers `NotSupported`; both fail when `grab_verdict` stops reading the rejection or `Preparation::refuse` reports every refusal as written.

Pre-fix trace for `SCOPE_CHECK` FALSE: Connect writes the record, GateRefuse ends the call with the record kept (the model keeps every record a refusal or a SIGKILL leaves), the compositor restarts on the same path, and the next command sweeps by path and posts a release to the new endpoint (P6-9, P6-16).

Assumptions and limits: the model folds core's activation (`ref_action_single.rs`, before `request`) and the plan's GrabFocus into one `FocusWrite`; the modal check is check-before-write at either position; a modal that opens after the check and before the write is allowed and reported delivered_unverified. A refusal after the first edge is the readback path (`Readback`), not `Refused`. The runtime directory does not change during the command.

## GroupSignal.tla

Models how `system/process/bounded_command.rs` `run` and the interrupt handler in `system/process/interrupt_forwarding.rs` stop a
child's process group with `kill(-group)`. The group id is the leader's pid; once this process reaps the leader and no member
runs, the kernel may give the id to an unrelated group. One run, one leader, one forwarded interrupt that may arrive at any step.
TLC 2026.12.03 (rev 5073dc5), `-workers 2`, safety only.

| Action | Rust function it names |
|---|---|
| LeaderExits | the command exits on its own or on the group SIGTERM |
| MainObserveExit | `bounded_command::wait_for_exit` through `leader_exited` (`waitid` with `WNOWAIT`); `Exit::ReapedElsewhere` on `ECHILD` |
| MainTerm, MainGrace, MainKill | `bounded_command::stop_group`: SIGTERM, the grace loop over `group_members::group_has_running_member`, SIGKILL |
| MainRelease, MainQuiesce | `interrupt_forwarding::ActiveGroup::release`: clear the slot, then wait for `HANDLERS_IN_FLIGHT` to reach 0 |
| MainReap | `bounded_command::reap`, the one `try_wait` that frees the pid |
| HandlerEnter, HandlerExit | `interrupt_forwarding::forward` around `stop_all_groups` |
| HandlerTermRead/Send, HandlerPoll, HandlerKillRead/Send | `stop_all_groups`: each `for_each_group` loads the slot, then signals or polls |

Properties: `SignalOnlyWhileLeaderHeld` (a signal goes to the group only while this process holds its leader unreaped) and
`ReapedAtEnd`.

| Config | Meaning | TLC verdict |
|---|---|---|
| GroupSignalFixed.cfg | all guards | No error. 126 states generated, 78 distinct, depth 16 |
| GroupSignalPreFix.cfg | the code before the fix | `Invariant SignalOnlyWhileLeaderHeld is violated`, depth 5: the leader exits, `try_wait` reaps it, then SIGTERM |
| GroupSignalNoObserveWithoutReap.cfg | `wait_for_exit` and the grace loop reap with `try_wait` | `Invariant SignalOnlyWhileLeaderHeld is violated` |
| GroupSignalNoHandlerKeepsLeader.cfg | the handler's poll reaps with `waitpid` | `Invariant SignalOnlyWhileLeaderHeld is violated` |
| GroupSignalNoReleaseBeforeReap.cfg | the slot is cleared only after the reap | `Invariant SignalOnlyWhileLeaderHeld is violated` |
| GroupSignalNoQuiesce.cfg | `release` does not wait for a handler in flight | `Invariant SignalOnlyWhileLeaderHeld is violated` |

Assumptions and limits: each slot load and each `kill` is atomic; group members are not modelled, because the property is about
the leader alone; a slot reused by a later run is out of scope; a host that sets SIGCHLD to `SIG_IGN` makes the kernel reap the
leader, which `Exit::ReapedElsewhere` covers by never signalling.
## HeldRecord.tla

Models one held-input record at the grain of the codes it names: a call writes each code to its record before the down
edge, dies, and the next call's sweep reads the record, releases what it read and removes it. DeliveryPlan.tla keeps
the record as one unit per scope; this module checks what the sweep reads from the file. Two codes, one dead call, one
sweep. TLC 2026.12.03 (rev 5073dc5), `-workers 1`, safety only, no fairness.

| Action | Rust function it names |
|---|---|
| Record | `EdgeLedger::begin_down` (`HeldJournal::record_edges`) or `ReleaseGuard::edge` (`HeldJournal::record`) |
| Press | `WaylandSink::emit` in `edge_send::send_batch`, or `XtestSink::key` and `XtestSink::button` |
| Read | `HeldJournal::classify` through `StaleEntry::parse`, called by `HeldJournal::release_stale_where` and `HeldJournal::release_stale_edges`; an Unreadable record goes to `quarantine` |
| SweepUnreadable | `held_sweep::sweep` (from `permissions::report`) meeting a record that does not read: enabled only without `SWEEP_LEAVES`; with it `HeldJournal::release_readable_stale` (X11) and `HeldJournal::release_readable_edges` (Wayland) leave the record for the next input call's Read |
| ReleaseOne, ReleaseFail | `held_edges::release_entry` (one answered `WaylandSink::emit` per batch, then `note_release_posted`) or `held_journal::release_entry` (the up edges and `XtestSink::round_trip`, then `note_release_posted` in `release_stale_where`) |
| RemoveOk, RemoveFail | `held_journal::remove_released` (`held_scope::record_not_removed` when the removal fails) |
| Die, Damage | outside events (SIGKILL; an entry that no longer reads as its code: a value out of range, a list that is not a list or is missing) |

Constants: `STRICT_PARSE` (one entry that does not read makes the record Unreadable), `RELEASE_TRUTH` (an answered
release is noted for the report when it is answered, not after the record is removed), `SWEEP_LEAVES` (the read-only
sweep leaves a record that does not read). Properties: `HeldAccounted` (every code held down is named by the record
on disk, or that record was set aside by a call refused with `held_input_record_unreadable`),
`ReleaseReported` (when the call ends, its report says a release was posted iff a release went out and was answered).
The X11 release is one answered step for all its codes (one round trip); the model lets each code's release be
answered alone, which is the Wayland case and covers the X11 one.

| Config | Meaning | TLC verdict (states generated, depth) |
|---|---|---|
| HeldRecordFixed.cfg | all three constants TRUE | No error. 506 states generated, 170 distinct, depth 10 |
| HeldRecordLenientParse.cfg | `STRICT_PARSE` FALSE: the PR8 tip, whose `codes` and `remaps` dropped entries that did not read and read a missing list as empty | `HeldAccounted` violated, depth 7 (Record, Press, Damage, Die, Read, RemoveOk) |
| HeldRecordLateNote.cfg | `RELEASE_TRUTH` FALSE: the PR8 tip, which noted the release only after the record was removed | `ReleaseReported` violated, depth 6 (Record, Die, Read, ReleaseOne, RemoveFail) |
| HeldRecordSilentSweep.cfg | `SWEEP_LEAVES` FALSE: the PR8 tip on Wayland, whose read-only sweep called `release_stale_edges` and dropped its refusal | `HeldAccounted` violated, depth 6 (Record, Press, Damage, Die, SweepUnreadable) |

`held_journal_tests.rs` `a_record_with_a_list_that_does_not_read_is_set_aside_and_nothing_is_released` binds `Read`
to the code: it damages a real record three ways (a key out of range, a button list that is a string, a missing
`evdev_buttons`) and fails when `codes` drops entries again. `held_journal_release_tests.rs` binds `ReleaseOne`,
`ReleaseFail` and `RemoveFail`: an X11 call and a Wayland sweep whose record cannot be removed, and a Wayland sweep
whose second release is not answered, each report `emergency_release_posted`; all three fail on the PR8 tip code.
`edge_send_sweep_tests.rs` `the_read_only_sweep_leaves_a_record_that_does_not_read_for_the_next_input_to_refuse` binds
`SweepUnreadable` and fails when the sweep sets the record aside again.

The read-only sweep also ends by the deadline of the permissions report that runs it: every budget is the report
deadline capped at one second (`Deadline::capped`), where the PR8 tip used detached budgets. TLC models no clock, so
this bound is checked by tests only: `held_sweep_tests.rs` `an_x11_sweep_sends_nothing_once_the_report_deadline_has_passed`
and `edge_send_sweep_tests.rs` `the_read_only_sweep_sends_nothing_once_the_report_deadline_has_passed` fail with the
detached budgets.
