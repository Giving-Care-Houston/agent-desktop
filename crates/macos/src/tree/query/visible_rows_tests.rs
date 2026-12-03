use super::window_offset;

#[test]
fn only_an_unbroken_run_inside_the_table_has_an_offset() {
    for total in 0..7_usize {
        for first in 0..8 {
            for last in 0..8 {
                for shown in 0..8 {
                    let consistent = shown > 0
                        && last + 1 == first + shown
                        && shown < total
                        && first + shown <= total;
                    let expected = consistent.then_some(first);
                    assert_eq!(
                        window_offset(first, last, shown, total),
                        expected,
                        "first {first} last {last} shown {shown} total {total}"
                    );
                }
            }
        }
    }
}
