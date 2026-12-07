---- MODULE SessionEpoch ----
EXTENDS Naturals

CONSTANTS FixOnce, FixCommit, FixOneConn, FixLostKey, FixKnownKey, Calls

Buses == {"A", "B"}
Types == {"x11", "wayland"}
Envs == [bus : Buses, dt : Types]
NoBus == "none"
DefaultEnv == [bus |-> "A", dt |-> "x11"]
EmptySlot == [has |-> FALSE, scope |-> DefaultEnv, conn |-> NoBus]

VARIABLES env, slot, pc, samp, got, ret, pubStale, obs, known, crossUse
vars == <<env, slot, pc, samp, got, ret, pubStale, obs, known, crossUse>>

Key(e) == IF FixLostKey THEN e.bus ELSE e
Match(sl, e) == sl.has /\ Key(sl.scope) = Key(e)
Other(b) == IF b = "A" THEN "B" ELSE "A"
OtherType(t) == IF t = "x11" THEN "wayland" ELSE "x11"

StateOf(sl, e) ==
  IF ~Match(sl, e) THEN "NeverOpened"
  ELSE IF sl.conn # NoBus THEN "Live" ELSE "Lost"

Init ==
  /\ env \in Envs
  /\ slot = EmptySlot
  /\ pc = [i \in Calls |-> "idle"]
  /\ samp = [i \in Calls |-> DefaultEnv]
  /\ got = [i \in Calls |-> NoBus]
  /\ ret = [i \in Calls |-> NoBus]
  /\ pubStale = FALSE
  /\ obs = [ph |-> "idle", guid |-> NoBus, walk |-> NoBus]
  /\ known = {}
  /\ crossUse = FALSE

\* Another thread edits the process environment: set_var on a bus endpoint.
FlipBus ==
  /\ env' = [env EXCEPT !.bus = Other(@)]
  /\ UNCHANGED <<slot, pc, samp, got, ret, pubStale, obs, known, crossUse>>

\* Another thread edits only the desktop type variable (XDG_SESSION_TYPE).
FlipDesktopType ==
  /\ env' = [env EXCEPT !.dt = OtherType(@)]
  /\ UNCHANGED <<slot, pc, samp, got, ret, pubStale, obs, known, crossUse>>

\* cached_connection::forget: the held connection closed, the slot keeps its scope.
CloseConnection ==
  /\ slot.conn # NoBus
  /\ slot' = [slot EXCEPT !.conn = NoBus]
  /\ UNCHANGED <<env, pc, samp, got, ret, pubStale, obs, known, crossUse>>

\* cached_connection::get, first part: environment(), drop on scope change, reuse a live connection.
GetSample(i) ==
  /\ pc[i] = "idle"
  /\ LET dropped == IF slot.has /\ ~Match(slot, env) THEN EmptySlot ELSE slot
     IN IF dropped.conn # NoBus
        THEN /\ slot' = dropped
             /\ pc' = [pc EXCEPT ![i] = "done"]
             /\ ret' = [ret EXCEPT ![i] = dropped.conn]
        ELSE /\ slot' = dropped
             /\ pc' = [pc EXCEPT ![i] = "sampled"]
             /\ ret' = ret
  /\ samp' = [samp EXCEPT ![i] = env]
  /\ UNCHANGED <<env, got, pubStale, obs, known, crossUse>>

\* bus::opening::open, signal::subscription::session and menu::overview::overview_active: connect. Today they read the environment again; the fix passes the sampled values.
GetOpen(i) ==
  /\ pc[i] = "sampled"
  /\ got' = [got EXCEPT ![i] = IF FixOnce THEN samp[i].bus ELSE env.bus]
  /\ pc' = [pc EXCEPT ![i] = "opened"]
  /\ UNCHANGED <<env, slot, samp, ret, pubStale, obs, known, crossUse>>

\* cached_connection::get, second part: re-lock, reuse a live match, else publish (compare-and-commit under the fix).
GetPublish(i) ==
  /\ pc[i] = "opened"
  /\ LET fresh == Key(env) = Key(samp[i])
     IN IF Match(slot, samp[i]) /\ slot.conn # NoBus
        THEN /\ ret' = [ret EXCEPT ![i] = slot.conn]
             /\ UNCHANGED <<slot, pubStale>>
        ELSE IF FixCommit /\ ~fresh
        THEN /\ UNCHANGED <<slot, ret, pubStale>>
        ELSE /\ slot' = [has |-> TRUE, scope |-> samp[i], conn |-> got[i]]
             /\ ret' = [ret EXCEPT ![i] = got[i]]
             /\ pubStale' = (pubStale \/ ~fresh)
  /\ pc' = [pc EXCEPT ![i] = "done"]
  /\ UNCHANGED <<env, samp, got, obs, known, crossUse>>

AcquiredSlot ==
  IF Match(slot, env) /\ slot.conn # NoBus THEN slot
  ELSE [has |-> TRUE, scope |-> env, conn |-> env.bus]

\* tree/observe/token_scope.rs guid_for, tree/placement place_nodes and live_read toolkit_of: each reads the connection of the one SharedBus::observing scope.
ObserveGuid ==
  /\ obs.ph = "idle"
  /\ slot' = AcquiredSlot
  /\ obs' = [ph |-> "guid", guid |-> AcquiredSlot.conn, walk |-> NoBus]
  /\ UNCHANGED <<env, pc, samp, got, ret, pubStale, known, crossUse>>

\* tree/walk/walker.rs: the walk. Today it calls get again; the fix reuses the handle guid_for used.
ObserveWalk ==
  /\ obs.ph = "guid"
  /\ IF FixOneConn
     THEN /\ obs' = [obs EXCEPT !.ph = "done", !.walk = obs.guid]
          /\ UNCHANGED slot
     ELSE /\ slot' = AcquiredSlot
          /\ obs' = [obs EXCEPT !.ph = "done", !.walk = AcquiredSlot.conn]
  /\ UNCHANGED <<env, pc, samp, got, ret, pubStale, known, crossUse>>

\* tree/live_read/live_offscreen.rs toolkit_of: the KNOWN map, keyed by unique name today.
UseToolkit(b) ==
  /\ LET k == IF FixKnownKey THEN b ELSE "name"
     IN IF \E x \in known : x.key = k
        THEN /\ crossUse' = (crossUse \/ \E x \in known : x.key = k /\ x.src # b)
             /\ UNCHANGED known
        ELSE /\ known' = known \cup {[key |-> k, src |-> b]}
             /\ UNCHANGED crossUse
  /\ UNCHANGED <<env, slot, pc, samp, got, ret, pubStale, obs>>

Next ==
  \/ FlipBus \/ FlipDesktopType \/ CloseConnection
  \/ \E i \in Calls : GetSample(i) \/ GetOpen(i) \/ GetPublish(i)
  \/ ObserveGuid \/ ObserveWalk
  \/ \E b \in Buses : UseToolkit(b)

Spec == Init /\ [][Next]_vars

SlotCoherent == slot.conn = NoBus \/ slot.conn = slot.scope.bus
ObservationCoherent == obs.ph = "done" => obs.guid = obs.walk
NoCrossBusToolkit == ~crossUse
NoStalePublish == ~pubStale
CallsCoherent == \A i \in Calls : pc[i] = "done" /\ ret[i] # NoBus => ret[i] = samp[i].bus

LostSurvivesDesktopTypeEdit ==
  [][(StateOf(slot, env) = "Lost" /\ slot' = slot /\ env'.bus = env.bus /\ env'.dt # env.dt)
     => StateOf(slot', env') = "Lost"]_vars
====
