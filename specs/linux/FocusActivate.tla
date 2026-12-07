---- MODULE FocusActivate ----
EXTENDS Naturals, Sequences

CONSTANTS FreshRead, AuthCheck, ModalFirst, AfterWriteDisposition, MaxWrites

NoView == [owner |-> "none", n |-> 0, stamp |-> 0]
Dispositions == {"not_delivered", "delivered_unverified"}

VARIABLES owner, clients, blocker, view, modalSeen, nwrites, log, ended, disposition
vars == <<owner, clients, blocker, view, modalSeen, nwrites, log, ended, disposition>>

Init ==
  /\ owner = "same"
  /\ clients = 1
  /\ blocker = FALSE
  /\ view = NoView
  /\ modalSeen = [checked |-> FALSE, blocked |-> FALSE]
  /\ nwrites = 0
  /\ log = <<>>
  /\ ended = FALSE
  /\ disposition = "none"

\* ReadSurface models focus_window::FocusWorld::surface, read through focus_gate::first_client
\* for R0 and focus_gate::reauthorize before each later write. The stamp is the number of
\* writes made before the read.
ReadSurface ==
  /\ ~ended
  /\ view' = [owner |-> owner, n |-> clients, stamp |-> nwrites]
  /\ UNCHANGED <<owner, clients, blocker, modalSeen, nwrites, log, ended, disposition>>

\* ModalBlocker models FocusWorld::modal_blocker (WM_TRANSIENT_FOR plus an AT-SPI MODAL frame),
\* called in focus_window::run after the already-active shortcut and before the first write.
ModalBlocker ==
  /\ ~ended
  /\ nwrites = 0
  /\ modalSeen' = [checked |-> TRUE, blocked |-> blocker]
  /\ UNCHANGED <<owner, clients, blocker, view, nwrites, log, ended, disposition>>

Authorizes(v) == v.owner = "same" /\ v.n = 1
Fresh(v) == IF FreshRead THEN v.stamp = nwrites ELSE TRUE
ModalAllows == IF ModalFirst THEN modalSeen.checked /\ ~modalSeen.blocked ELSE TRUE

\* Write models the four activation writes of focus_window::run: focus_send::switch_desktop (W1),
\* restore_minimized::lift (W2), control_send::activate_window timed (W3) and untimed (W4).
Write ==
  /\ ~ended
  /\ nwrites < MaxWrites
  /\ view # NoView
  /\ Fresh(view)
  /\ (AuthCheck => Authorizes(view))
  /\ ModalAllows
  /\ log' = Append(log, [auth |-> view.stamp, seenOwner |-> view.owner, seenN |-> view.n,
                         modalChecked |-> modalSeen.checked, modalBlocked |-> modalSeen.blocked])
  /\ nwrites' = nwrites + 1
  /\ UNCHANGED <<owner, clients, blocker, view, modalSeen, ended, disposition>>

\* Stop models the outer map_err of focus_window::run that stamps the prior delivery on every
\* error raised after a write.
Stop ==
  /\ ~ended
  /\ ended' = TRUE
  /\ disposition' = IF nwrites > 0 THEN AfterWriteDisposition ELSE "not_delivered"
  /\ UNCHANGED <<owner, clients, blocker, view, modalSeen, nwrites, log>>

OwnerReplaced ==
  /\ ~ended
  /\ owner' = "replaced"
  /\ UNCHANGED <<clients, blocker, view, modalSeen, nwrites, log, ended, disposition>>

TwinAppears ==
  /\ ~ended
  /\ clients' = 2
  /\ UNCHANGED <<owner, blocker, view, modalSeen, nwrites, log, ended, disposition>>

BlockerAppears ==
  /\ ~ended
  /\ blocker' = TRUE
  /\ UNCHANGED <<owner, clients, view, modalSeen, nwrites, log, ended, disposition>>

Finished == ended /\ UNCHANGED vars

Next == Finished \/ ReadSurface \/ ModalBlocker \/ Write \/ Stop \/ OwnerReplaced \/ TwinAppears \/ BlockerAppears

Spec == Init /\ [][Next]_vars

TypeOK == ended => disposition \in Dispositions

\* F1: every write after the first is authorized by a read taken after the previous write.
AuthorizedByFreshRead == \A i \in DOMAIN log : log[i].auth = i - 1

\* F1: every write was authorized by a read that saw the stored owner and one client.
AuthorizedOnSameOwnerAndOneClient ==
  \A i \in DOMAIN log : log[i].seenOwner = "same" /\ log[i].seenN = 1

\* D3: the modal check ran before the first write and found no blocker.
ModalCheckedBeforeFirstWrite ==
  \A i \in DOMAIN log : log[i].modalChecked /\ ~log[i].modalBlocked

\* F2: no error after the first write is not_delivered.
NoNotDeliveredAfterWrite == (ended /\ nwrites > 0) => disposition # "not_delivered"
====
