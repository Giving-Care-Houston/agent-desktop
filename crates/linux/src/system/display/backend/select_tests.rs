use std::cell::Cell;

use super::*;
use crate::system::display::display_cause::Cause;
use crate::system::display::display_unavailable::Unavailable;

const IDS: [BackendId; 3] = [BackendId::Mutter, BackendId::WaylandOutput, BackendId::X11];
const CAPABILITIES: [Capability; 2] = [Capability::Displays, Capability::CursorOverlay];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stance {
    Absent,
    Offers,
    OffersButLacks,
}

const STANCES: [Stance; 3] = [Stance::Absent, Stance::Offers, Stance::OffersButLacks];

struct Fake {
    id: BackendId,
    offers: &'static [Capability],
    calls: Cell<u32>,
}

impl CompositorBackend for Fake {
    fn id(&self) -> BackendId {
        self.id
    }

    fn capabilities(&self) -> &'static [Capability] {
        self.offers
    }
}

fn sessions() -> [DisplayServer; 3] {
    [
        DisplayServer::Wayland,
        DisplayServer::X11(":0".into()),
        DisplayServer::Unavailable(Unavailable {
            cause: Cause::NotConfigured,
            detail: String::new(),
        }),
    ]
}

fn expected_order(session: &DisplayServer) -> Vec<BackendId> {
    match session {
        DisplayServer::Wayland => vec![BackendId::Mutter, BackendId::WaylandOutput],
        DisplayServer::X11(_) => vec![BackendId::X11],
        DisplayServer::Unavailable(_) => vec![],
    }
}

#[test]
fn every_session_availability_and_capability_picks_the_first_answering_offering_backend() {
    for session in sessions() {
        for capability in CAPABILITIES {
            for code in 0..STANCES.len().pow(IDS.len() as u32) {
                let stances = [STANCES[code % 3], STANCES[code / 3 % 3], STANCES[code / 9]];
                check(&session, capability, stances);
            }
        }
    }
}

fn check(session: &DisplayServer, capability: Capability, stances: [Stance; 3]) {
    let fakes: Vec<Fake> = IDS
        .iter()
        .zip(stances)
        .filter(|(_, stance)| *stance != Stance::Absent)
        .map(|(id, stance)| Fake {
            id: *id,
            offers: if stance == Stance::Offers {
                &CAPABILITIES
            } else {
                &[]
            },
            calls: Cell::new(0),
        })
        .collect();
    let backends: Vec<&dyn CompositorBackend> = fakes
        .iter()
        .map(|fake| fake as &dyn CompositorBackend)
        .collect();
    let stance_of = |id: BackendId| stances[IDS.iter().position(|known| *known == id).unwrap()];
    let chosen = answer(capability, session, &backends, |backend| {
        let fake = fakes.iter().find(|fake| fake.id == backend.id()).unwrap();
        fake.calls.set(fake.calls.get() + 1);
        Ok(Some(backend.id()))
    })
    .unwrap();
    let order = expected_order(session);
    let winner = order
        .iter()
        .copied()
        .find(|id| stance_of(*id) == Stance::Offers);
    let context = format!("{session:?} {capability:?} {stances:?}");
    assert_eq!(chosen, winner, "{context}");
    for fake in &fakes {
        let should_call = winner == Some(fake.id);
        assert_eq!(
            fake.calls.get(),
            u32::from(should_call),
            "{:?} in {context}",
            fake.id
        );
    }
}

#[test]
fn a_backend_that_declines_lets_the_walk_reach_none() {
    let mutter = Fake {
        id: BackendId::Mutter,
        offers: &[Capability::Displays],
        calls: Cell::new(0),
    };
    let backends: [&dyn CompositorBackend; 1] = [&mutter];
    let result: Option<()> = answer(
        Capability::Displays,
        &DisplayServer::Wayland,
        &backends,
        |_| Ok(None),
    )
    .unwrap();
    assert_eq!(result, None);
}

#[test]
fn an_error_from_a_backend_stops_the_walk() {
    let mutter = Fake {
        id: BackendId::Mutter,
        offers: &[Capability::Displays],
        calls: Cell::new(0),
    };
    let result: Result<Option<()>, _> = answer(
        Capability::Displays,
        &DisplayServer::Wayland,
        &[&mutter],
        |_| Err(AdapterError::internal("boom")),
    );
    assert!(result.is_err());
}

#[test]
fn the_real_backends_offer_what_the_order_relies_on() {
    let x11 = X11 {
        display: ":0".into(),
    };
    assert_eq!(Mutter.capabilities(), [Capability::Displays]);
    assert_eq!(WaylandOutput.capabilities(), [Capability::Displays]);
    assert_eq!(x11.capabilities(), CAPABILITIES);
}
