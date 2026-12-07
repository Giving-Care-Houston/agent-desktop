use super::*;
use crate::system::window::native_correlation::NativeCorrelation;
use crate::tree::placement::transform::{Space, Transform};

fn state_with(correlation: NativeCorrelation, visible: Extents) -> SurfaceState {
    let mut state = SurfaceState::for_test(correlation);
    state.placement = Placement::Known {
        visible,
        shadow: (0, 0, 0, 0),
        transform: Transform::at_for_test(4, (visible.x, visible.y), Space::Window),
    };
    state
}

#[test]
fn a_frame_with_one_client_is_placed_at_the_client_it_draws() {
    let drawn = Extents {
        x: 120,
        y: 80,
        width: 400,
        height: 300,
    };
    let state = state_with(NativeCorrelation::UniqueBijection(7), drawn);
    let place = place_from(&state).expect("a unique client places the frame");
    assert_eq!(place.origin, (120, 80));
    assert_eq!(place.drawn, Some(drawn));
    assert_eq!(place.scale, Quarter::UNIT);
}

#[test]
fn a_frame_two_clients_or_none_could_be_has_no_place_even_with_a_rectangle() {
    let drawn = Extents {
        x: 120,
        y: 80,
        width: 400,
        height: 300,
    };
    for correlation in [
        NativeCorrelation::Ambiguous(vec![7, 8]),
        NativeCorrelation::Incomplete,
    ] {
        assert_eq!(place_from(&state_with(correlation, drawn)), None);
    }
}

#[test]
fn a_unique_client_without_a_known_placement_has_no_place() {
    let state = SurfaceState::for_test(NativeCorrelation::UniqueBijection(7));
    assert_eq!(place_from(&state), None);
}
