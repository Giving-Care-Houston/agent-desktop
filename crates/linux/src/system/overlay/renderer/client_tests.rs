use agent_desktop_core::{CursorOverlayConfig, CursorOverlayInstruction, CursorPhase, Point};

use super::*;

fn present(phase: CursorPhase) -> CursorOverlayControl {
    let config = CursorOverlayConfig::enabled(None, 8).unwrap();
    let instruction = CursorOverlayInstruction::new(Point { x: 1.0, y: 2.0 }, &config, false)
        .unwrap()
        .with_phase(phase);
    CursorOverlayControl::present("s".into(), instruction)
}

#[test]
fn only_a_control_that_draws_may_start_a_renderer() {
    let id = || "s".to_owned();
    let drawing = [
        CursorOverlayControl::enable(id(), Default::default()),
        present(CursorPhase::Travel),
        present(CursorPhase::Drag),
        present(CursorPhase::Effect),
        present(CursorPhase::Caret),
    ];
    for control in drawing {
        assert!(may_start(&control), "{control:?}");
    }
    let quiet = [
        CursorOverlayControl::disable(id()),
        CursorOverlayControl::hide(id()),
        CursorOverlayControl::show(id()),
        present(CursorPhase::CaretFollow),
    ];
    for control in quiet {
        assert!(!may_start(&control), "{control:?}");
    }
}
