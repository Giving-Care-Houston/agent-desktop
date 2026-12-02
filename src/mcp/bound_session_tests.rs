use super::*;
use serde_json::json;

const IDS: [&str; 3] = ["sa", "sb", "sc"];

fn tool_at(path: &[&str]) -> Tool {
    super::super::catalog::tools()
        .into_iter()
        .find(|tool| tool.path == path)
        .expect("tool exists")
}

fn envelope(ok: bool, id: &str) -> Value {
    json!({ "ok": ok, "data": { "session_id": id } })
}

fn events() -> Vec<Event<'static>> {
    IDS.iter()
        .flat_map(|id| [Event::Started(id), Event::Ended(id)])
        .collect()
}

fn walk(
    binding: Binding,
    depth: usize,
    trail: &mut Vec<Event<'static>>,
    visit: &mut dyn FnMut(&Binding, &[Event<'static>]),
) {
    visit(&binding, trail);
    if depth == 0 {
        return;
    }
    for event in events() {
        trail.push(event);
        walk(next(binding.clone(), event), depth - 1, trail, visit);
        trail.pop();
    }
}

fn adopted_by_oracle(trail: &[Event<'_>]) -> Option<String> {
    let mut held: Option<String> = None;
    for event in trail {
        match event {
            Event::Started(id) => held = Some((*id).to_owned()),
            Event::Ended(id) if held.as_deref() == Some(id) => held = None,
            Event::Ended(_) => {}
        }
    }
    held
}

#[test]
fn every_unbound_sequence_up_to_depth_seven_matches_the_independent_oracle() {
    let mut visited = 0_usize;
    walk(
        Binding::Unbound,
        7,
        &mut Vec::new(),
        &mut |binding, trail| {
            visited += 1;
            let expected = adopted_by_oracle(trail).map_or(Binding::Unbound, Binding::Adopted);
            assert_eq!(*binding, expected, "{trail:?}");
        },
    );
    assert_eq!(visited, (0..=7).map(|n| 6_usize.pow(n)).sum::<usize>());
}

#[test]
fn a_pinned_binding_survives_every_sequence_up_to_depth_seven() {
    walk(
        Binding::Pinned,
        7,
        &mut Vec::new(),
        &mut |binding, trail| {
            assert_eq!(*binding, Binding::Pinned, "{trail:?}");
        },
    );
}

#[test]
fn only_an_adopted_session_adds_a_session_flag() {
    let base = vec!["--headed".to_owned()];
    let pinned = BoundSession::new(true);
    pinned.observe(&tool_at(&["session", "start"]), &envelope(true, "sa"));
    assert_eq!(pinned.globals(&base), base);

    let session = BoundSession::new(false);
    assert_eq!(session.globals(&base), base);
    session.observe(&tool_at(&["session", "start"]), &envelope(true, "sa"));
    assert_eq!(session.globals(&base), ["--headed", "--session=sa"]);
    session.observe(&tool_at(&["session", "end"]), &envelope(true, "sa"));
    assert_eq!(session.globals(&base), base);
}

#[test]
fn a_failed_start_or_an_unrelated_tool_adopts_nothing() {
    let session = BoundSession::new(false);
    session.observe(&tool_at(&["session", "start"]), &envelope(false, "sa"));
    session.observe(&tool_at(&["session", "list"]), &envelope(true, "sa"));
    session.observe(&tool_at(&["status"]), &envelope(true, "sa"));
    session.observe(
        &tool_at(&["session", "start"]),
        &json!({ "ok": true, "data": {} }),
    );
    session.observe(&tool_at(&["session", "start"]), &Value::Null);
    assert!(session.globals(&[]).is_empty());
}

#[test]
fn ending_another_session_keeps_the_adopted_one() {
    let session = BoundSession::new(false);
    session.observe(&tool_at(&["session", "start"]), &envelope(true, "sa"));
    session.observe(&tool_at(&["session", "end"]), &envelope(true, "sb"));
    assert_eq!(session.globals(&[]), ["--session=sa"]);
}

#[test]
fn a_second_start_replaces_the_adopted_session() {
    let session = BoundSession::new(false);
    session.observe(&tool_at(&["session", "start"]), &envelope(true, "sa"));
    session.observe(&tool_at(&["session", "start"]), &envelope(true, "sb"));
    assert_eq!(session.globals(&[]), ["--session=sb"]);
}
