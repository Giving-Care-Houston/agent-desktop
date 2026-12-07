---- MODULE DeliveryPlan ----
EXTENDS Naturals, FiniteSets

CONSTANTS JOURNAL, SCOPE_CHECK, SINGLE_ROUTE, REFUSE_STANDALONE, CHECK_BEFORE_FOCUS, FOCUS_TRUTH,
          RECORD_FIRST, GATE_TRUTH, ARM_TRUTH, GRAB_TRUTH

Routes == {"x11", "wayland"}
Scopes == [r : Routes, g : 0..1, s : 0..1]

VARIABLES phase, intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray,
          modal, modalAtPlan, checked, focusWrote, focusReply, reported,
          recordable, recChecked, named
base == <<phase, intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
focus == <<modal, modalAtPlan, checked, focusWrote, focusReply, reported, recordable, recChecked, named>>
vars == <<phase, intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray,
          modal, modalAtPlan, checked, focusWrote, focusReply, reported, recordable, recChecked, named>>

Cur(r) == [r |-> r, g |-> gen, s |-> seat]
ConnOf(r) == CHOOSE c \in conns : c.r = r
Other(r) == IF r = "x11" THEN "wayland" ELSE "x11"
Active == {"Requested", "Resolved", "Planned", "Prepared", "InFlight", "Verified", "Unverified", "Unknown", "Releasing"}
Ended == {"Dead", "Finished", "Refused"}

\* The report of a refusal after the focus preparation: a focus write that went out keeps the delivery off
\* not_delivered and names focus_outcome when the guard is on.
LateReport(truth) == IF focusWrote /\ truth THEN "delivered_unverified" ELSE "not_delivered"

Init ==
  /\ phase = "Idle" /\ intent = "none" /\ chosen = "none"
  /\ conns = {} /\ written = {} /\ devHeld = {} /\ journal = {}
  /\ gen = 0 /\ seat = 0 /\ looked = FALSE /\ stray = FALSE
  /\ modal = FALSE /\ modalAtPlan = FALSE /\ checked = FALSE
  /\ focusWrote = FALSE /\ focusReply = "none" /\ reported = "none"
  /\ recordable \in BOOLEAN /\ recChecked = FALSE /\ named = FALSE

\* deliver::request (Gesture::Standalone -> deliver::reject_standalone), LinuxAdapter::key_event and core
\* commands/input_hold_policy.rs reject: key-down, key-up, mouse-down and mouse-up are refused before any display
\* lookup, not_delivered.
Request(i) ==
  /\ phase = "Idle"
  /\ intent' = i
  /\ phase' = IF i = "standalone" /\ REFUSE_STANDALONE THEN "Refused" ELSE "Requested"
  /\ reported' = IF i = "standalone" /\ REFUSE_STANDALONE THEN "not_delivered" ELSE reported
  /\ UNCHANGED <<chosen, conns, written, devHeld, journal, gen, seat, looked, stray,
                 modal, modalAtPlan, checked, focusWrote, focusReply, recordable, recChecked, named>>

\* deliver::decided steps Requested to Resolved and reads the service facts (session_route::input_facts).
Resolve ==
  /\ phase = "Requested"
  /\ phase' = "Resolved" /\ looked' = TRUE
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, stray>>
  /\ UNCHANGED focus

\* deliver::decide through session_route::input_route_with and route_for, then deliver::decided steps Planned: one
\* route is chosen from the advertised capabilities. The modal open now is the one a known-blocker check must see.
Plan(r) ==
  /\ phase = "Resolved"
  /\ phase' = "Planned" /\ chosen' = r
  /\ modalAtPlan' = modal
  /\ UNCHANGED <<intent, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, checked, focusWrote, focusReply, reported, recordable, recChecked, named>>

\* focus_window::run, through FocusTxn::modal_blocker, before its first activation write: a modal dialog of the
\* target application refuses before any focus write, not_delivered. With CHECK_BEFORE_FOCUS FALSE the check does
\* not exist.
CheckBlockers ==
  /\ CHECK_BEFORE_FOCUS /\ phase = "Planned" /\ ~checked /\ ~focusWrote
  /\ IF modal
     THEN /\ phase' = "Refused" /\ reported' = "not_delivered" /\ UNCHANGED checked
     ELSE /\ checked' = TRUE /\ UNCHANGED <<phase, reported>>
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, focusWrote, focusReply, recordable, recChecked, named>>

\* target_keyboard::target_steps calls LiveWorld::held_input_recordable (held_scope::require_recordable) before
\* keyboard_focus::prepare, and actions/adapter.rs headed_focus_on runs the same check before core activates the
\* window: a session that cannot record held input refuses before any focus write, not_delivered.
\* With RECORD_FIRST FALSE the check runs only when the X11 worker or the Wayland attempt opens the journal.
CheckRecordable ==
  /\ RECORD_FIRST /\ phase = "Planned" /\ ~recChecked /\ ~focusWrote
  /\ IF recordable
     THEN /\ recChecked' = TRUE /\ UNCHANGED <<phase, reported>>
     ELSE /\ phase' = "Refused" /\ reported' = "not_delivered" /\ UNCHANGED recChecked
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, checked, focusWrote, focusReply, recordable, named>>

\* The focus write: control_send::activate_window from focus_window::run (core's headed activation),
\* keyboard_focus::grab (GrabFocus) through LiveWorld::focus_target in keyboard_focus::prepare, or the one click
\* into an editable field that keyboard_focus_plan::Preparation asks for after a grab that was rejected or did not
\* show. Its reply is ok or lost.
FocusWrite(reply) ==
  /\ phase = "Planned" /\ ~focusWrote
  /\ CHECK_BEFORE_FOCUS => checked
  /\ RECORD_FIRST => recChecked
  /\ focusWrote' = TRUE /\ focusReply' = reply
  /\ UNCHANGED <<phase, intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, checked, reported, recordable, recChecked, named>>

\* keyboard_focus_plan::grab_verdict (reply_lost) and Preparation::refuse (after_focus): the focus write did not
\* show the focus, because a modal took it, the reply was lost or the read never saw it. With FOCUS_TRUTH the report
\* keeps the write: a lost reply is uncertain, any other is delivered_unverified, both name focus_outcome (R15).
FocusRefuse ==
  /\ phase = "Planned" /\ focusWrote
  /\ phase' = "Refused"
  /\ reported' = IF FOCUS_TRUTH
                 THEN (IF focusReply = "lost" THEN "uncertain" ELSE "delivered_unverified")
                 ELSE "not_delivered"
  /\ named' = FOCUS_TRUTH
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, checked, focusWrote, focusReply, recordable, recChecked>>

\* keyboard_focus_plan::grab_verdict returns Ok(false) when the toolkit rejects GrabFocus (GTK 4 answers
\* NotSupported, which mutation::classify_write reads as absent): nothing was written. Preparation::see then asks
\* for the click into an editable field (a FocusWrite) or refuses, and Preparation::refuse reports that refusal
\* through Prepared::account with Prepared::Untouched. With GRAB_TRUTH FALSE every refusal after the grab is reported as
\* after a focus write.
FocusRejected ==
  /\ phase = "Planned" /\ ~focusWrote /\ focusReply = "none"
  /\ CHECK_BEFORE_FOCUS => checked
  /\ RECORD_FIRST => recChecked
  /\ focusReply' = "rejected"
  /\ UNCHANGED <<phase, intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, checked, focusWrote, reported, recordable, recChecked, named>>

RejectedRefuse ==
  /\ phase = "Planned" /\ ~focusWrote /\ focusReply = "rejected"
  /\ phase' = "Refused"
  /\ reported' = IF GRAB_TRUTH THEN "not_delivered" ELSE "delivered_unverified"
  /\ named' = ~GRAB_TRUTH
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, checked, focusWrote, focusReply, recordable, recChecked>>

\* The focus gate of target_keyboard::target_steps (frame active and target focused), run before the send and again
\* by x11::worker::gate_passed and edge_send::send_batch before each burst: the focus moved after the preparation
\* showed it, so the call is refused before an edge. Prepared::account keeps the focus write in the report.
GateRefuse ==
  /\ phase \in {"Planned", "Prepared"} /\ written = {} /\ focusReply # "lost"
  /\ phase' = "Refused"
  /\ reported' = LateReport(GATE_TRUTH)
  /\ named' = (GATE_TRUTH /\ focusWrote)
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, checked, focusWrote, focusReply, recordable, recChecked>>

\* x11::session::run_journaled opens the X11 sink, or edge_send::attempt calls WaylandSink::open, then
\* HeldJournal::open and HeldJournal::arm write the record (transport, endpoint, peer, seat) before any edge. With
\* SINGLE_ROUTE FALSE, a failed or unverified delivery may connect a second route.
Connect(r) ==
  /\ \/ phase = "Planned" /\ r = chosen /\ focusReply # "lost"
     \/ ~SINGLE_ROUTE /\ phase \in {"Unverified", "Unknown"} /\ r = Other(chosen)
  /\ JOURNAL => recordable
  /\ phase' = "Prepared" /\ chosen' = r
  /\ conns' = conns \cup {Cur(r)}
  /\ journal' = IF JOURNAL THEN journal \cup {Cur(r)} ELSE journal
  /\ UNCHANGED <<intent, written, devHeld, gen, seat, looked, stray>>
  /\ UNCHANGED focus

\* HeldJournal::open and HeldJournal::arm in x11::worker::execute or edge_send::attempt: no runtime directory, no
\* readable process identity or a directory that cannot be written refuses with held_input_unrecorded before any
\* edge. Prepared::account keeps an earlier focus write in the report when ARM_TRUTH.
ArmFail ==
  /\ JOURNAL /\ phase = "Planned" /\ focusReply # "lost"
  /\ phase' = "Refused"
  /\ reported' = LateReport(ARM_TRUTH)
  /\ named' = (ARM_TRUTH /\ focusWrote)
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, checked, focusWrote, focusReply, recordable, recChecked>>

\* x11::worker::execute with no plan to send: the call was armed and ReleaseGuard::finish clears its record.
NothingToSend ==
  /\ phase = "Prepared"
  /\ journal' = journal \ {Cur(chosen)}
  /\ phase' = "Finished"
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, gen, seat, looked, stray>>
  /\ UNCHANGED focus

\* ReleaseGuard::key or ReleaseGuard::button (ReleaseGuard::edge records the held code, then the XtestSink writes),
\* or EdgeLedger::begin_down then WaylandSink::emit in edge_send::send_batch: the first mutating write. It lands
\* only on the endpoint the connection was made to.
WriteDown ==
  /\ phase = "Prepared"
  /\ ConnOf(chosen) = Cur(chosen)
  /\ devHeld' = devHeld \cup {Cur(chosen)}
  /\ written' = written \cup {chosen}
  /\ phase' = "InFlight"
  /\ UNCHANGED <<intent, chosen, conns, journal, gen, seat, looked, stray>>
  /\ UNCHANGED focus

\* A first write on a dead connection (SinkError::Closed on X11, session_bus::is_transport_failure on Wayland).
\* ReleaseGuard::edge calls ReleaseState::mark_started before the sink write, so ReleaseState::enrich_error reports
\* the failure delivery_uncertain with physical_delivery_started: whether the write landed is unknown. The
\* attempted write counts in `written` and holds nothing; Prepared::account names focus_outcome after a focus write.
WriteFail ==
  /\ phase = "Prepared"
  /\ ConnOf(chosen) # Cur(chosen)
  /\ phase' = "Refused"
  /\ written' = written \cup {chosen}
  /\ reported' = "uncertain"
  /\ named' = (ARM_TRUTH /\ focusWrote)
  /\ UNCHANGED <<intent, chosen, conns, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED <<modal, modalAtPlan, checked, focusWrote, focusReply, recordable, recChecked>>

\* x11::worker::execute (verify::check and its Lifecycle steps) or edge_send::drive: Verified, Unverified or
\* UnknownOrPartial.
Readback(o) ==
  /\ phase = "InFlight"
  /\ phase' = o
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED focus

\* ReleaseGuard::finish, or edge_send::release_held and WaylandSink::finish in edge_send::attempt, begins the
\* release.
BeginRelease ==
  /\ phase \in {"Verified", "Unverified", "Unknown"}
  /\ phase' = "Releasing"
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED focus

\* ReleaseGuard::finish (release_everything, then the record is cleared) or EdgeLedger::end_up and
\* EdgeLedger::session_ended: the injector posts the release on every connection that is still current, then
\* clears the record.
ReleaseUp ==
  /\ phase = "Releasing"
  /\ LET rel == {c \in conns : c = Cur(c.r)}
     IN /\ devHeld' = devHeld \ rel
        /\ journal' = journal \ rel
  /\ phase' = "Finished"
  /\ UNCHANGED <<intent, chosen, conns, written, gen, seat, looked, stray>>
  /\ UNCHANGED focus

\* Environment: SIGKILL or abort at any step. No destructor runs, the journal file and the device state stay.
Kill ==
  /\ phase \in Active
  /\ phase' = "Dead"
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED focus

\* Environment: the compositor restarts on the same socket path. Old held state is gone.
Restart ==
  /\ gen < 1
  /\ gen' = gen + 1 /\ devHeld' = {}
  /\ UNCHANGED <<phase, intent, chosen, conns, written, journal, seat, looked, stray>>
  /\ UNCHANGED focus

\* Environment: a transient seat is replaced. Old held state is gone.
Reseat ==
  /\ seat < 1
  /\ seat' = seat + 1 /\ devHeld' = {}
  /\ UNCHANGED <<phase, intent, chosen, conns, written, journal, gen, looked, stray>>
  /\ UNCHANGED focus

\* Environment: a modal dialog of the target application opens at any step before the focus write lands.
OpenModal ==
  /\ phase \in {"Idle", "Requested", "Resolved", "Planned"} /\ ~focusWrote
  /\ modal' = TRUE
  /\ UNCHANGED base
  /\ UNCHANGED <<modalAtPlan, checked, focusWrote, focusReply, reported, recordable, recChecked, named>>

\* held_sweep::sweep from the read-only permissions hook, and HeldJournal::release_stale (x11::worker::execute,
\* x11::session::read_keymap) or HeldJournal::release_stale_edges (edge_send::attempt) before any new input: the
\* next command starts and sweeps the journal.
NewCommand ==
  /\ phase \in Ended
  /\ phase' = "Sweeping"
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED focus

\* HeldJournal::classify inside release_stale and release_stale_edges. SCOPE_CHECK: post only on the exact
\* recorded scope (HeldScope equality). Otherwise post by transport path to the current endpoint.
Sweep(j) ==
  /\ phase = "Sweeping" /\ j \in journal
  /\ journal' = journal \ {j}
  /\ IF SCOPE_CHECK
     THEN /\ devHeld' = IF j = Cur(j.r) THEN devHeld \ {j} ELSE devHeld
          /\ stray' = stray
     ELSE /\ devHeld' = devHeld \ {Cur(j.r)}
          /\ stray' = (stray \/ j # Cur(j.r))
  /\ UNCHANGED <<phase, intent, chosen, conns, written, gen, seat, looked>>
  /\ UNCHANGED focus

\* HeldJournal::release_stale and release_stale_edges return once no record of this endpoint is left.
SweepDone ==
  /\ phase = "Sweeping" /\ journal = {}
  /\ phase' = "Swept"
  /\ UNCHANGED <<intent, chosen, conns, written, devHeld, journal, gen, seat, looked, stray>>
  /\ UNCHANGED focus

Stutter == UNCHANGED vars

Next ==
  \/ \E i \in {"press", "standalone"} : Request(i)
  \/ Resolve \/ \E r \in Routes : Plan(r)
  \/ CheckBlockers \/ CheckRecordable \/ \E rep \in {"ok", "lost"} : FocusWrite(rep) \/ FocusRefuse
  \/ FocusRejected \/ RejectedRefuse
  \/ GateRefuse
  \/ \E r \in Routes : Connect(r)
  \/ ArmFail \/ NothingToSend \/ WriteDown \/ WriteFail
  \/ \E o \in {"Verified", "Unverified", "Unknown"} : Readback(o)
  \/ BeginRelease \/ ReleaseUp \/ Kill \/ Restart \/ Reseat \/ OpenModal \/ NewCommand
  \/ \E j \in Scopes : Sweep(j)
  \/ SweepDone \/ Stutter

Spec == Init /\ [][Next]_vars

NoFallbackAfterWrite == Cardinality(written) <= 1
JournalBeforeDown == devHeld \subseteq journal
SweepScoped == ~stray
HeldEventuallyCleared == phase = "Swept" => devHeld = {}
StandaloneRefused == intent = "standalone" => (written = {} /\ devHeld = {} /\ ~looked)
\* D3: a modal present at Plan never sees a focus write.
KnownBlockerUnsent == modalAtPlan => ~focusWrote
\* R15: a Refused delivery reports not_delivered iff no focus write and no edge went out or was attempted, and a refusal names
\* focus_outcome iff a focus write went out.
RefusalTruthful ==
  phase = "Refused" => (/\ (reported = "not_delivered") <=> (~focusWrote /\ written = {})
                        /\ focusWrote <=> named)
\* KTD7: a session that cannot record held input never sees a focus write.
UnrecordableUnsent == (JOURNAL /\ ~recordable) => ~focusWrote
====
