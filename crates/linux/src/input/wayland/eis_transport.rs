//! The wire that performs the requests of an EIS session: the portal over the
//! session bus and the EIS socket it hands out.

use std::os::fd::OwnedFd;
use std::time::Duration;

use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics};

use super::eis_link::{Failure, ReisLink};
use super::eis_session::{EisConnection, Reply, Request};
use super::eis_wire::BusPortal;
use crate::input::held_scope::{HeldScope, unrecorded};
use crate::system::process::process_facts;

const RESTORE_START_BUDGET: Duration = Duration::from_secs(3);
const POLL_SLICE: Duration = Duration::from_millis(50);

pub(crate) struct Budget {
    pub(crate) deadline: Deadline,
    pub(crate) consent: Deadline,
}

/// The one wire that performs requests: the portal over the session bus and
/// the EIS socket it hands out.
pub(crate) struct EisWire {
    portal: BusPortal,
    link: Option<ReisLink>,
}

impl EisWire {
    pub(crate) fn new(portal: BusPortal) -> Self {
        Self { portal, link: None }
    }

    fn connect(&mut self, deadline: Deadline) -> Result<(), AdapterError> {
        let fd: OwnedFd = self.portal.connect_to_eis(deadline)?;
        self.link = Some(ReisLink::connect(fd, deadline)?);
        Ok(())
    }

    fn shut(&mut self) -> Result<(), AdapterError> {
        self.link = None;
        self.portal.close_session()
    }

    fn link(&mut self) -> Result<&mut ReisLink, String> {
        self.link
            .as_mut()
            .ok_or_else(|| "no input connection".to_owned())
    }

    fn perform_request(&mut self, request: &Request, budget: &Budget) -> Reply {
        let deadline = budget.deadline;
        let done = |result: Result<Reply, AdapterError>| result.unwrap_or_else(Reply::Fault);
        match request {
            Request::Lookup(token) => {
                done(self.portal.store_holds(token, deadline).map(Reply::Looked))
            }
            Request::Create => done(
                self.portal
                    .create_session(deadline)
                    .map(|()| Reply::Created),
            ),
            Request::Select(selection) => done(
                self.portal
                    .select_devices(selection, deadline)
                    .map(|()| Reply::Selected),
            ),
            Request::Start { restore } => {
                let wait = if *restore {
                    deadline.capped(RESTORE_START_BUDGET)
                } else {
                    budget.consent
                };
                done(self.portal.start(wait).map(Reply::Started))
            }
            Request::Connect => done(self.connect(deadline).map(|()| Reply::Connected)),
            Request::Close => match self.shut() {
                Ok(()) => Reply::Closed,
                Err(error) => Reply::NotClosed(error),
            },
            Request::Poll { blocking } => {
                let wait = if *blocking {
                    match deadline.remaining_slice(POLL_SLICE) {
                        Ok(wait) => wait,
                        Err(error) => {
                            return Reply::Expired(
                                error.with_disposition(DeliverySemantics::not_delivered()),
                            );
                        }
                    }
                } else {
                    Duration::ZERO
                };
                match self.link().and_then(|link| link.poll(wait)) {
                    Ok(events) => Reply::Events(events),
                    Err(why) => Reply::LinkFault(why),
                }
            }
            Request::Emit(input) => match self.link() {
                Err(why) => Reply::LinkFault(why),
                Ok(link) => match link.emit(input.clone()) {
                    Ok(()) => Reply::Emitted,
                    Err(Failure::Refused(error)) => Reply::Fault(error),
                    Err(Failure::Lost(why)) => Reply::LinkFault(why),
                },
            },
            Request::Finish(_) => Reply::Closed,
        }
    }
}

impl EisConnection for EisWire {
    fn perform(&mut self, request: &Request, budget: &Budget) -> Reply {
        self.perform_request(request, budget)
    }

    fn close(&mut self) -> Result<(), AdapterError> {
        self.shut()
    }

    fn keymap(&self) -> Option<String> {
        self.link.as_ref().and_then(ReisLink::keymap)
    }

    fn scope(&self) -> Result<HeldScope, AdapterError> {
        let link = self
            .link
            .as_ref()
            .ok_or_else(|| unrecorded("the input connection is not open"))?;
        let pid = link
            .peer_pid()
            .map_err(|error| unrecorded(&error.to_string()))?;
        let peer = process_facts::peer_instance(pid)
            .ok_or_else(|| unrecorded("the input server cannot be identified"))?;
        Ok(HeldScope {
            transport: "portal-eis".to_owned(),
            endpoint: "org.freedesktop.portal.Desktop".to_owned(),
            peer,
            seat: "eis".to_owned(),
        })
    }
}
