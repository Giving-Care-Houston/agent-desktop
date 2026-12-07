---- MODULE SurfaceOp ----
EXTENDS Naturals, Sequences

CONSTANTS FreshRead, AuthCheck, MaxWrites

Owners == {"same", "replaced"}
NoView == [owner |-> "none", n |-> 0, stamp |-> 0]

VARIABLES owner, clients, rect, view, nwrites, log
vars == <<owner, clients, rect, view, nwrites, log>>

Init ==
  /\ owner = "same"
  /\ clients = 1
  /\ rect = 0
  /\ view = NoView
  /\ nwrites = 0
  /\ log = <<>>

\* read_surface: one read of the owner process and the one client list. The stamp is
\* the number of writes made before the read.
ReadSurface ==
  /\ view' = [owner |-> owner, n |-> clients, stamp |-> nwrites]
  /\ UNCHANGED <<owner, clients, rect, nwrites, log>>

\* The decision before a write: the owner is the stored process and one client is the frame's.
Authorizes(v) == v.owner = "same" /\ v.n = 1

\* FreshRead: a write needs a read taken after the previous write. Without it the first
\* read (stamp 0) authorizes every later write.
Fresh(v) == IF FreshRead THEN v.stamp = nwrites ELSE TRUE

\* write_window: the primary write, then the follow-up (resize move-back, restore's
\* unmaximize then place).
WriteWindow ==
  /\ nwrites < MaxWrites
  /\ view # NoView
  /\ Fresh(view)
  /\ (AuthCheck => Authorizes(view))
  /\ log' = Append(log, [auth |-> view.stamp, seenOwner |-> view.owner, seenN |-> view.n])
  /\ nwrites' = nwrites + 1
  /\ rect' = (rect + 1) % 3
  /\ UNCHANGED <<owner, clients, view>>

\* settle: the poll after a write reads the client facts fresh, so it is a new ReadSurface
\* for the follow-up decision; it names the same action.
Settle == ReadSurface

\* Environment: the user resizes, the owner process is replaced, a twin frame appears.
UserResize ==
  /\ rect' = (rect + 1) % 3
  /\ UNCHANGED <<owner, clients, view, nwrites, log>>

OwnerReplaced ==
  /\ owner' = "replaced"
  /\ UNCHANGED <<clients, rect, view, nwrites, log>>

TwinAppears ==
  /\ clients' = 2
  /\ UNCHANGED <<owner, rect, view, nwrites, log>>

Next == ReadSurface \/ WriteWindow \/ UserResize \/ OwnerReplaced \/ TwinAppears

Spec == Init /\ [][Next]_vars

\* Every write is authorized by a read taken after the previous write.
AuthorizedByFreshRead == \A i \in DOMAIN log : log[i].auth = i - 1

\* Every write was authorized by a read that saw the stored owner and one client.
AuthorizedOnSameOwnerAndOneClient ==
  \A i \in DOMAIN log : log[i].seenOwner = "same" /\ log[i].seenN = 1
====
