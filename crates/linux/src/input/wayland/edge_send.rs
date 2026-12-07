//! The Wayland delivery driver. It is the only caller of `WaylandSink`: it
//! journals every down edge, gates before every batch that presses or moves,
//! pauses between batches, and releases what the call holds when a batch fails.

use std::thread::sleep;
use std::time::Duration;

use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics};
use serde_json::json;

use super::desktop_error::semantic_action_refusal;
use super::layout::refuse_unreachable;
use super::remote_desktop::RemoteDesktop;
use super::sink::{Edge, Kept, SessionSlot, SinkNeed, WaylandSink};
use crate::input::deliver::{Delivery, Gate};
use crate::input::held_journal::HeldJournal;
use crate::input::held_journal::edges::EdgeLedger;
use crate::input::held_scope::{no_private_runtime, runtime_root};
use crate::input::held_sweep::reported;
use crate::input::keyboard::key_names::KEYSYM_SHIFT_L;
use crate::input::keyboard::keysym_step::KeysymStep;

const RECOVERY_BUDGET_MS: u64 = 1_000;
const DRAIN: Duration = Duration::from_millis(150);
const SHIFT_SETTLE: Duration = Duration::from_millis(100);

static KEPT: SessionSlot<RemoteDesktop> = SessionSlot::new();

/// One flush of edges. The driver gates before it and pauses `settle` after it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Batch {
    pub(crate) edges: Vec<Edge>,
    pub(crate) settle: Duration,
}

impl Batch {
    pub(crate) fn of(edges: Vec<Edge>, settle: Duration) -> Self {
        Self { edges, settle }
    }
}

/// Ends the session an earlier delivery left open, before the process exits.
pub fn end_input_session() {
    KEPT.end();
}

#[derive(Default)]
struct Progress {
    events: u32,
    emitted: bool,
    keyboard: bool,
}

fn with_fields(error: AdapterError, fields: serde_json::Value) -> AdapterError {
    let mut details = error.details.clone().unwrap_or_else(|| json!({}));
    if let (Some(map), Some(extra)) = (details.as_object_mut(), fields.as_object()) {
        map.extend(
            extra
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
    error.with_details(details)
}

pub(crate) fn with_progress(mut error: AdapterError, delivered_events: u32) -> AdapterError {
    if delivered_events > 0 || error.disposition == DeliverySemantics::uncertain() {
        error.message = if delivered_events == 0 {
            "A keyboard event was attempted but its delivery could not be confirmed".to_owned()
        } else {
            format!(
                "At least {delivered_events} keyboard events were confirmed before Wayland delivery stopped (including any bootstrap keys); further delivery is uncertain"
            )
        };
        error.suggestion = Some(
            "Read the target's state before retrying; keyboard input may already have been sent"
                .to_owned(),
        );
        return with_fields(
            error,
            json!({
                "physical_delivery_started": true,
                "delivered_events": delivered_events,
            }),
        )
        .with_disposition(DeliverySemantics::uncertain());
    }
    if error.disposition != DeliverySemantics::Unknown {
        return error;
    }
    with_fields(error, json!({ "physical_delivery_started": false }))
        .with_disposition(DeliverySemantics::not_delivered())
}

fn pointer_progress(error: AdapterError, disposition: DeliverySemantics) -> AdapterError {
    with_fields(error, json!({ "physical_delivery_started": true }))
        .with_disposition(disposition)
        .with_suggestion("Inspect the target with 'snapshot' before retrying; some physical input may already have been delivered")
}

fn attempted(error: AdapterError, progress: &Progress) -> AdapterError {
    if error.disposition != DeliverySemantics::Unknown {
        return error;
    }
    if !progress.keyboard {
        return pointer_progress(error, DeliverySemantics::uncertain());
    }
    with_fields(
        error,
        json!({
            "physical_delivery_started": true,
            "delivered_events": progress.events,
        }),
    )
    .with_disposition(DeliverySemantics::uncertain())
}

fn shaped(error: AdapterError, progress: &Progress) -> AdapterError {
    if progress.keyboard {
        return with_progress(error, progress.events);
    }
    if progress.emitted && error.disposition != DeliverySemantics::uncertain() {
        return pointer_progress(error, DeliverySemantics::delivered_unverified());
    }
    error
}

fn settle(duration: Duration, deadline: Deadline) {
    if !duration.is_zero() {
        sleep(deadline.remaining().min(duration));
    }
}

fn release_held(sink: &mut dyn WaylandSink, ledger: &mut EdgeLedger) {
    let Ok(recovery) = Deadline::detached_after(RECOVERY_BUDGET_MS) else {
        return;
    };
    for batch in ledger.release_batches() {
        if sink.emit(&batch, recovery).is_err() {
            return;
        }
        batch.iter().for_each(|edge| ledger.end_up(edge));
    }
}

fn send_batch(
    sink: &mut dyn WaylandSink,
    batch: &Batch,
    ledger: &mut EdgeLedger,
    gate: Gate<'_>,
    deadline: Deadline,
    progress: &mut Progress,
) -> Result<(), AdapterError> {
    let releasing = batch.edges.iter().all(|edge| !edge.needs_gate());
    let budget = if releasing && !progress.keyboard {
        Deadline::detached_after(RECOVERY_BUDGET_MS).unwrap_or(deadline)
    } else {
        deadline
    };
    budget.ensure_remaining()?;
    if !releasing {
        gate()?;
    }
    for edge in &batch.edges {
        ledger.begin_down(edge)?;
    }
    sink.emit(&batch.edges, budget)
        .map_err(|error| attempted(error, progress))?;
    for edge in &batch.edges {
        progress.emitted |= !matches!(edge, Edge::Frame | Edge::Sync);
        progress.events += u32::from(edge.counts_as_event());
        ledger.end_up(edge);
    }
    Ok(())
}

/// Sends every batch behind its gate and returns the events confirmed. A
/// failed batch releases what the call holds before the error returns.
pub(crate) fn drive(
    sink: &mut dyn WaylandSink,
    batches: &[Batch],
    ledger: &mut EdgeLedger,
    gate: Gate<'_>,
    deadline: Deadline,
) -> Result<u32, AdapterError> {
    let mut progress = Progress {
        keyboard: batches
            .iter()
            .flat_map(|batch| &batch.edges)
            .any(|edge| matches!(edge, Edge::Key { .. })),
        ..Progress::default()
    };
    for batch in batches {
        if let Err(error) = send_batch(sink, batch, ledger, &mut *gate, deadline, &mut progress) {
            release_held(sink, ledger);
            let unreleased = batch.edges.iter().any(Edge::is_release) && !ledger.is_clear();
            let error = shaped(error, &progress);
            return Err(if unreleased {
                with_fields(error, json!({ "physical_delivery_started": true }))
                    .with_disposition(DeliverySemantics::uncertain())
            } else {
                error
            });
        }
        settle(batch.settle, deadline);
    }
    Ok(progress.events)
}

fn lead_batches() -> Vec<Batch> {
    let shift = |down| {
        vec![Edge::Key {
            keysym: KEYSYM_SHIFT_L,
            down,
        }]
    };
    vec![
        Batch::of(shift(true), Duration::ZERO),
        Batch::of(shift(false), SHIFT_SETTLE),
    ]
}

fn keysym_batches(chunks: &[Vec<KeysymStep>]) -> Vec<Batch> {
    let mut batches: Vec<Batch> = chunks
        .iter()
        .flatten()
        .map(|step| {
            Batch::of(
                vec![Edge::Key {
                    keysym: step.keysym,
                    down: step.down,
                }],
                Duration::ZERO,
            )
        })
        .collect();
    if let Some(last) = batches.last_mut() {
        last.settle = DRAIN;
    }
    batches
}

fn sent_nothing(error: &AdapterError) -> bool {
    error.disposition == DeliverySemantics::not_delivered()
}

struct Call<'a> {
    need: &'a SinkNeed,
    plan: &'a [Batch],
    retains: bool,
    deadline: Deadline,
}

fn attempt(
    kept: Option<Kept<RemoteDesktop>>,
    call: &Call<'_>,
    gate: Gate<'_>,
) -> Result<Delivery, AdapterError> {
    let deadline = call.deadline;
    let root = runtime_root();
    let resumed = kept.is_some();
    let (mut sink, scope) = match kept {
        Some(kept) => (kept.sink, kept.scope),
        None => {
            if root.is_none() {
                return Err(no_private_runtime());
            }
            let mut sink =
                RemoteDesktop::connect(deadline).map_err(|error| with_progress(error, 0))?;
            let scope = sink
                .open(call.need, deadline)
                .map_err(|error| with_progress(error, 0))?;
            (sink, scope)
        }
    };
    let prepared = HeldJournal::open(root.as_deref(), scope.clone()).and_then(|journal| {
        let posted = !resumed && journal.release_stale_edges(&mut sink, deadline)?;
        journal.arm()?;
        Ok((journal, posted))
    });
    let (journal, posted) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            if let Ok(recovery) = Deadline::detached_after(RECOVERY_BUDGET_MS) {
                let _ = sink.finish(false, recovery);
            }
            return Err(error);
        }
    };
    let mut ledger = EdgeLedger::new(journal);
    let lead = if resumed || !call.need.keyboard {
        Vec::new()
    } else {
        lead_batches()
    };
    let plan: Vec<Batch> = lead.iter().chain(call.plan).cloned().collect();
    let outcome = drive(&mut sink, &plan, &mut ledger, gate, deadline);
    let keep = outcome.is_ok() && call.retains;
    let finished = Deadline::detached_after(RECOVERY_BUDGET_MS)
        .map_err(|error| with_progress(error, 0))
        .and_then(|recovery| sink.finish(keep, recovery));
    if !keep && finished.is_ok() {
        ledger.session_ended();
    }
    ledger.close();
    let delivered = outcome?;
    finished.map_err(|error| pointer_progress(error, DeliverySemantics::delivered_unverified()))?;
    if keep {
        KEPT.keep(Kept { sink, scope });
    }
    Ok(Delivery {
        delivered_events: delivered.saturating_sub(lead.len() as u32),
        emergency_release_posted: posted,
    })
}

fn run(call: &Call<'_>, gate: Gate<'_>) -> Result<Delivery, AdapterError> {
    let kept = if call.retains { KEPT.take() } else { None };
    let reused = kept.is_some();
    let mut outcome = attempt(kept, call, &mut *gate);
    if reused && outcome.as_ref().is_err_and(sent_nothing) {
        outcome = attempt(None, call, gate);
    }
    reported(outcome)
}

pub(crate) fn send_chunks(
    chunks: &[Vec<KeysymStep>],
    gate: Gate<'_>,
    deadline: Deadline,
) -> Result<Delivery, AdapterError> {
    for chunk in chunks {
        refuse_unreachable(chunk)?;
    }
    let plan = keysym_batches(chunks);
    if plan.is_empty() {
        return Ok(Delivery {
            delivered_events: 0,
            emergency_release_posted: false,
        });
    }
    let need = SinkNeed {
        keyboard: true,
        pointer_output: None,
    };
    let call = Call {
        need: &need,
        plan: &plan,
        retains: true,
        deadline,
    };
    run(&call, gate)
}

/// Sends pointer batches on a session of their own that ends with the call.
pub(crate) fn send_pointer(
    output: String,
    plan: &[Batch],
    gate: Gate<'_>,
    deadline: Deadline,
) -> Result<Delivery, AdapterError> {
    let need = SinkNeed {
        keyboard: false,
        pointer_output: Some(output),
    };
    let call = Call {
        need: &need,
        plan,
        retains: false,
        deadline,
    };
    run(&call, gate)
}

pub(crate) fn pointer_refusal(what: &'static str) -> AdapterError {
    semantic_action_refusal(format!(
        "{what} is not available through the compositor on Wayland"
    ))
    .with_details(json!({
        "cause": "wayland_session",
        "physical_delivery_started": false,
    }))
}

#[cfg(test)]
#[path = "edge_send_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "edge_send_pointer_tests.rs"]
mod pointer_tests;

#[cfg(test)]
#[path = "edge_send_replay_tests.rs"]
mod replay_tests;

#[cfg(test)]
#[path = "edge_send_sweep_tests.rs"]
mod sweep_tests;
