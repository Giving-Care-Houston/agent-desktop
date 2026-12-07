---- MODULE SpatialGuard ----
EXTENDS Integers, Sequences

CONSTANTS ThreeReads, EpochCompare, MaxBursts

\* world encodes (position, scale) as 0..3: bit 0 is the window position, bit 1 the scale.
\* -1 means not read yet.
VARIABLES world, aim, guard, hit, cover, hitCover, bursts, log
vars == <<world, aim, guard, hit, cover, hitCover, bursts, log>>

Init ==
  /\ world = 0
  /\ aim = -1
  /\ guard = -1
  /\ hit = -1
  /\ cover = FALSE
  /\ hitCover = FALSE
  /\ bursts = 0
  /\ log = <<>>

\* target_pointer::aim -> bounds: the read that chooses the point, once per command.
ReadAim ==
  /\ aim = -1
  /\ aim' = world
  /\ UNCHANGED <<world, guard, hit, cover, hitCover, bursts, log>>

\* physical_aim::validate and pointer_hit_test. Before the fix each takes its own read;
\* after it one read feeds both.
ReadGuardAndHit ==
  /\ ~ThreeReads
  /\ aim # -1
  /\ guard = -1
  /\ guard' = world
  /\ hit' = world
  /\ hitCover' = cover
  /\ UNCHANGED <<world, aim, cover, bursts, log>>

ReadGuard ==
  /\ ThreeReads
  /\ aim # -1
  /\ guard = -1
  /\ guard' = world
  /\ UNCHANGED <<world, aim, hit, cover, hitCover, bursts, log>>

ReadHit ==
  /\ ThreeReads
  /\ aim # -1
  /\ hit = -1
  /\ hit' = world
  /\ hitCover' = cover
  /\ UNCHANGED <<world, aim, guard, cover, bursts, log>>

\* send_plans: one burst, only when the guard and the hit test passed.
Send ==
  /\ bursts < MaxBursts
  /\ guard # -1
  /\ hit # -1
  /\ ~hitCover
  /\ (EpochCompare => (aim = guard /\ guard = hit))
  /\ log' = Append(log, [aim |-> aim, guard |-> guard, hit |-> hit])
  /\ bursts' = bursts + 1
  /\ guard' = -1
  /\ hit' = -1
  /\ UNCHANGED <<world, aim, cover, hitCover>>

MoveWindow ==
  /\ world' = IF world % 2 = 0 THEN world + 1 ELSE world - 1
  /\ UNCHANGED <<aim, guard, hit, cover, hitCover, bursts, log>>

Rescale ==
  /\ world' = (world + 2) % 4
  /\ UNCHANGED <<aim, guard, hit, cover, hitCover, bursts, log>>

MapCover ==
  /\ cover' = TRUE
  /\ UNCHANGED <<world, aim, guard, hit, hitCover, bursts, log>>

Next == ReadAim \/ ReadGuardAndHit \/ ReadGuard \/ ReadHit \/ Send
        \/ MoveWindow \/ Rescale \/ MapCover

Spec == Init /\ [][Next]_vars

\* One pointer burst is certified by one epoch: the point was aimed, guarded and
\* hit-tested through the same transform.
OneEpochPerBurst == \A i \in DOMAIN log : log[i].aim = log[i].guard /\ log[i].guard = log[i].hit
====
