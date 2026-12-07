---- MODULE HeldRecord ----
\* The held-input record of one input call, at the grain of the codes it names, and the sweep of it by the next
\* call after the first one died. DeliveryPlan.tla models the record as one unit per scope; this module models
\* what the sweep reads from it.
EXTENDS Naturals, FiniteSets

CONSTANTS STRICT_PARSE, RELEASE_TRUTH, SWEEP_LEAVES

Codes == {1, 2}

VARIABLES phase, held, onDisk, named, bad, quarantined, parsed, sent, noted, told
vars == <<phase, held, onDisk, named, bad, quarantined, parsed, sent, noted, told>>
release == <<sent, noted, told>>

Init ==
  /\ phase = "Holding" /\ held = {} /\ onDisk = FALSE /\ named = {} /\ bad = {}
  /\ quarantined = FALSE /\ parsed = {} /\ sent = {} /\ noted = FALSE /\ told = FALSE

\* EdgeLedger::begin_down (HeldJournal::record_edges) or ReleaseGuard::edge (HeldJournal::record): the code is
\* written to the record before its down edge goes out.
Record(c) ==
  /\ phase = "Holding" /\ c \notin named
  /\ named' = named \cup {c} /\ onDisk' = TRUE
  /\ UNCHANGED <<phase, held, bad, quarantined, parsed>> /\ UNCHANGED release

\* WaylandSink::emit in edge_send::send_batch, or XtestSink::key and XtestSink::button: the down edge lands.
Press(c) ==
  /\ phase = "Holding" /\ c \in named
  /\ held' = held \cup {c}
  /\ UNCHANGED <<phase, onDisk, named, bad, quarantined, parsed>> /\ UNCHANGED release

\* Environment: SIGKILL. No destructor runs; the record and the device state stay.
Die ==
  /\ phase = "Holding"
  /\ phase' = "Dead"
  /\ UNCHANGED <<held, onDisk, named, bad, quarantined, parsed>> /\ UNCHANGED release

\* Environment: the entry of code c in the file no longer reads as a code: a value out of range, a list that is
\* not a list or is missing (disk damage, a hand edit, or a record of another build).
Damage(c) ==
  /\ onDisk /\ c \in named /\ c \notin bad
  /\ bad' = bad \cup {c}
  /\ UNCHANGED <<phase, held, onDisk, named, quarantined, parsed>> /\ UNCHANGED release

\* HeldJournal::classify through StaleEntry::parse, called by HeldJournal::release_stale_where and
\* HeldJournal::release_stale_edges. With STRICT_PARSE one entry that does not read makes the record Unreadable:
\* quarantine sets it aside and the call is refused with held_input_record_unreadable. Without it the entries that
\* read are kept and the rest are dropped (the pre-fix held_journal_entry::codes and remaps).
Read ==
  /\ phase = "Dead" /\ onDisk
  /\ IF STRICT_PARSE /\ bad # {}
     THEN /\ phase' = "Done" /\ quarantined' = TRUE /\ onDisk' = FALSE /\ told' = TRUE
          /\ UNCHANGED parsed
     ELSE /\ phase' = "Releasing" /\ parsed' = named \ bad
          /\ UNCHANGED <<quarantined, onDisk, told>>
  /\ UNCHANGED <<held, named, bad, sent, noted>>

\* held_sweep::sweep from the permissions report of a read-only command, before the next input call: a record that
\* does not read. With SWEEP_LEAVES the read-only sweep leaves it (HeldJournal::release_readable_stale on X11,
\* HeldJournal::release_readable_edges on Wayland) for the next input call's Read. Without it (the PR8 tip on
\* Wayland, release_stale_edges with its refusal dropped) the record is set aside and nobody is told.
SweepUnreadable ==
  /\ phase = "Dead" /\ onDisk /\ bad # {} /\ ~SWEEP_LEAVES
  /\ quarantined' = TRUE /\ onDisk' = FALSE
  /\ UNCHANGED <<phase, held, named, bad, parsed>> /\ UNCHANGED release

\* held_edges::release_entry (one WaylandSink::emit per batch, each answered) or held_journal::release_entry (the up
\* edges, then XtestSink::round_trip): the release of code c went out and was answered. With RELEASE_TRUTH
\* note_release_posted runs at once, so the report of the call says emergency_release_posted whatever comes after.
ReleaseOne(c) ==
  /\ phase = "Releasing" /\ c \in parsed \ sent
  /\ held' = held \ {c} /\ sent' = sent \cup {c}
  /\ noted' = (noted \/ RELEASE_TRUTH)
  /\ UNCHANGED <<phase, onDisk, named, bad, quarantined, parsed, told>>

\* A release that is not answered: the call is refused with held_input_recovery_failed and the record stays.
ReleaseFail ==
  /\ phase = "Releasing" /\ parsed \ sent # {}
  /\ phase' = "Done"
  /\ UNCHANGED <<held, onDisk, named, bad, quarantined, parsed>> /\ UNCHANGED release

\* HeldJournal::remove_released after every release was answered: the record is removed. Without RELEASE_TRUTH (the
\* PR8 tip) the release was noted only here, after the removal.
RemoveOk ==
  /\ phase = "Releasing" /\ sent = parsed
  /\ onDisk' = FALSE /\ phase' = "Done"
  /\ noted' = (noted \/ sent # {})
  /\ UNCHANGED <<held, named, bad, quarantined, parsed, sent, told>>

\* Environment: the removal fails (the directory is no longer writable). The record stays, so the next call
\* releases it again, and the call is refused with held_input_record_not_removed.
RemoveFail ==
  /\ phase = "Releasing" /\ sent = parsed
  /\ phase' = "Done"
  /\ UNCHANGED <<held, onDisk, named, bad, quarantined, parsed>> /\ UNCHANGED release

Stutter == UNCHANGED vars

Next ==
  \/ \E c \in Codes : Record(c) \/ Press(c) \/ Damage(c) \/ ReleaseOne(c)
  \/ Die \/ Read \/ SweepUnreadable \/ ReleaseFail \/ RemoveOk \/ RemoveFail \/ Stutter

Spec == Init /\ [][Next]_vars

\* D6, D4: every code held down is named by the record on disk, or that record was set aside by a call that was
\* refused with held_input_record_unreadable.
HeldAccounted == \A c \in held : (onDisk /\ c \in named) \/ (quarantined /\ told)
\* D1: once the call ends, its report says a release was posted iff a release went out and was answered.
ReleaseReported == phase = "Done" => (noted <=> sent # {})
====
