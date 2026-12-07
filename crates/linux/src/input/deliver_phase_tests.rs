use std::collections::BTreeSet;

use super::*;

const SPEC: &str = include_str!("../../../../specs/linux/DeliveryPlan.tla");

fn named(name: &str) -> Option<Phase> {
    Some(match name {
        "Requested" => Phase::Requested,
        "Resolved" => Phase::Resolved,
        "Planned" => Phase::Planned,
        "Prepared" => Phase::Prepared,
        "InFlight" => Phase::InFlight,
        "Verified" => Phase::Verified,
        "Unverified" => Phase::Unverified,
        "Unknown" => Phase::UnknownOrPartial,
        "Releasing" => Phase::Releasing,
        "Finished" => Phase::Finished,
        "Refused" => Phase::Refused,
        _ => return None,
    })
}

fn quoted(text: &str) -> Vec<&str> {
    text.split('"').skip(1).step_by(2).collect()
}

/// The values the readback parameter takes, from the model's `Next`.
fn readbacks() -> Vec<String> {
    let next = SPEC.split("Next ==").nth(1).expect("the model has a Next");
    let line = next
        .lines()
        .find(|line| line.contains("Readback(o)"))
        .expect("Next names Readback");
    quoted(line).into_iter().map(str::to_owned).collect()
}

/// The `from -> to` phase edges of the fixed model: every action block that
/// guards on a phase and sets the next one. An alternative that only a
/// switched-off guard enables is not an edge of the fixed model.
fn spec_edges() -> BTreeSet<(Phase, Phase)> {
    let mut edges = BTreeSet::new();
    let body = SPEC.split("Init ==").nth(1).expect("an Init");
    let actions = body.split("\n\\*").skip(1);
    for block in actions {
        let fixed: Vec<&str> = block
            .lines()
            .filter(|line| !line.trim_start().starts_with("\\/ ~"))
            .collect();
        let text = fixed.join("\n");
        let froms: Vec<&str> = text
            .lines()
            .filter(|line| line.contains("phase = \"") || line.contains("phase \\in {"))
            .flat_map(quoted)
            .collect();
        let tos: Vec<String> = text
            .lines()
            .filter(|line| line.contains("phase' ="))
            .flat_map(|line| {
                if line.contains("phase' = o") {
                    readbacks()
                } else {
                    quoted(line).into_iter().map(str::to_owned).collect()
                }
            })
            .collect();
        for from in froms.iter().filter_map(|from| named(from)) {
            for to in tos.iter().filter_map(|to| named(to)) {
                edges.insert((from, to));
            }
        }
    }
    edges
}

#[test]
fn the_edge_table_is_the_fixed_models_phase_edges_over_every_pair() {
    let edges = spec_edges();
    assert!(edges.len() >= 12, "the model's edges were read: {edges:?}");
    for from in PHASES {
        for to in PHASES {
            assert_eq!(
                advance(from, to),
                edges.contains(&(from, to)),
                "{from:?} -> {to:?}"
            );
        }
    }
}

#[test]
fn a_lifecycle_refuses_a_move_the_table_does_not_have_and_keeps_its_phase() {
    let mut life = Lifecycle::at(Phase::Planned);
    life.step(Phase::Prepared).expect("armed");
    life.step(Phase::InFlight).expect("writing");
    let error = life.step(Phase::Prepared).expect_err("no way back");
    assert!(error.message.contains("InFlight"));
    assert_eq!(life.phase(), Phase::InFlight);
    life.step(Phase::Unverified).expect("read back");
    life.step(Phase::Releasing).expect("releasing");
    life.step(Phase::Finished).expect("done");
    assert!(life.step(Phase::Finished).is_err());
}
