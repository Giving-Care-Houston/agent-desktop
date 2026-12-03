use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Unsupported,
    OpensMenu,
    LeavesNoMenu,
}

const OUTCOMES: [Outcome; 3] = [
    Outcome::Unsupported,
    Outcome::OpensMenu,
    Outcome::LeavesNoMenu,
];

fn run(script: [Outcome; 3]) -> (bool, Vec<String>) {
    let log = std::cell::RefCell::new(Vec::new());
    let current = std::cell::Cell::new(Outcome::Unsupported);
    let result = run_ladder(
        &["AXPress", "AXShowMenu", "AXOpen"],
        |action| {
            log.borrow_mut().push(format!("do {action}"));
            let index = ["AXPress", "AXShowMenu", "AXOpen"]
                .iter()
                .position(|rung| *rung == action)
                .unwrap();
            current.set(script[index]);
            Ok(script[index] != Outcome::Unsupported)
        },
        || Ok(current.get() == Outcome::OpensMenu),
        || log.borrow_mut().push("cleanup".into()),
    )
    .unwrap();
    (result, log.into_inner())
}

#[test]
fn every_rung_outcome_sequence_follows_the_ladder_rules() {
    let mut sequences = 0;
    for first in OUTCOMES {
        for second in OUTCOMES {
            for third in OUTCOMES {
                sequences += 1;
                let script = [first, second, third];
                let (opened, log) = run(script);
                let mut expected = Vec::new();
                let mut expected_opened = false;
                for (index, action) in ["AXPress", "AXShowMenu", "AXOpen"].iter().enumerate() {
                    expected.push(format!("do {action}"));
                    match script[index] {
                        Outcome::Unsupported => {}
                        Outcome::OpensMenu => {
                            expected_opened = true;
                            break;
                        }
                        Outcome::LeavesNoMenu => expected.push("cleanup".into()),
                    }
                }
                assert_eq!(opened, expected_opened, "{script:?}");
                assert_eq!(log, expected, "{script:?}");
            }
        }
    }
    assert_eq!(sequences, 27);
}

#[test]
fn press_runs_before_show_menu_and_open() {
    assert_eq!(MENU_OPEN_LADDER, ["AXPress", "AXShowMenu", "AXOpen"]);
}

#[test]
fn a_failed_perform_stops_the_ladder_without_cleanup() {
    let mut calls = 0;
    let result = run_ladder(
        &["AXPress", "AXShowMenu"],
        |_| {
            calls += 1;
            Err(AdapterError::timeout("denied"))
        },
        || Ok(true),
        || panic!("no cleanup after an error"),
    );
    assert!(result.is_err());
    assert_eq!(calls, 1);
}
