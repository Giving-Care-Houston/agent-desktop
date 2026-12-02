use super::*;

struct Rows {
    index: i32,
    occupant: &'static str,
    toolkit: &'static str,
    counted: bool,
    writes: std::cell::Cell<usize>,
}

impl IndexLookup for Rows {
    fn select(&self, index: i32) -> Result<WriteReply, AdapterError> {
        assert_eq!(index, self.index);
        self.writes.set(self.writes.get() + 1);
        Ok(WriteReply::Done)
    }
    fn accessible_indices(&self) -> bool {
        supports_indices(&crate::system::process::toolkit_id::ToolkitId {
            name: Some(self.toolkit.into()),
            version: Some("4.14.5".into()),
        })
    }

    fn counted_indices(&self) -> Result<bool, AdapterError> {
        Ok(self.counted)
    }

    fn index(&self, _: &AtspiElement) -> Result<i32, AdapterError> {
        assert!(self.accessible_indices() || self.counted);
        Ok(self.index)
    }
    fn child(&self, index: i32) -> Result<(String, String), AdapterError> {
        assert_eq!(index, self.index);
        Ok((":1.2".into(), self.occupant.into()))
    }
}

#[test]
fn selection_writes_only_the_revalidated_row_and_refuses_gtk4_indices() {
    let item = AtspiElement::new(":1.2", "/mouse", 7);
    let valid = Rows {
        index: 2,
        occupant: "/mouse",
        toolkit: "Qt",
        counted: false,
        writes: Default::default(),
    };
    assert_eq!(write(&valid, &item).unwrap(), WriteReply::Done);
    assert_eq!(valid.writes.get(), 1);
    let replaced = Rows {
        index: 2,
        occupant: "/appearance",
        toolkit: "Qt",
        counted: false,
        writes: Default::default(),
    };
    let error = write(&replaced, &item).unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleRef);
    assert_eq!(error.disposition, DeliverySemantics::not_delivered());
    assert_eq!(replaced.writes.get(), 0);
    let gtk = Rows {
        index: 2,
        occupant: "/mouse",
        toolkit: "GTK",
        counted: false,
        writes: Default::default(),
    };
    let error = write(&gtk, &item).unwrap_err();
    assert_eq!(error.code, ErrorCode::ActionNotSupported);
    let details = error.details.unwrap();
    assert_eq!(details["kind"], "selection_index_unproven");
    assert_eq!(details["retryable"], false);
    assert_eq!(gtk.writes.get(), 0);
}

fn gtk_rows(counted: bool, occupant: &'static str) -> Rows {
    Rows {
        index: 2,
        occupant,
        toolkit: "GTK",
        counted,
        writes: Default::default(),
    }
}

#[test]
fn a_counted_write_never_widens_the_plain_gtk4_refusal() {
    let item = AtspiElement::new(":1.2", "/mouse", 7);
    let agreed = gtk_rows(true, "/mouse");
    let error = write(&agreed, &item).unwrap_err();
    assert_eq!(error.details.unwrap()["kind"], UNPROVEN_INDEX_KIND);
    assert_eq!(agreed.writes.get(), 0);
}

struct Cells {
    transient: bool,
}

impl IndexLookup for Cells {
    fn select(&self, _: i32) -> Result<WriteReply, AdapterError> {
        Ok(WriteReply::Done)
    }
    fn accessible_indices(&self) -> bool {
        true
    }
    fn counted_indices(&self) -> Result<bool, AdapterError> {
        Ok(true)
    }
    fn index(&self, _: &AtspiElement) -> Result<i32, AdapterError> {
        Ok(98_305)
    }
    fn child(&self, _: i32) -> Result<(String, String), AdapterError> {
        Ok((":1.2".into(), "/recreated".into()))
    }
    fn names_item(&self, item: &AtspiElement, child: &(String, String)) -> bool {
        self.transient || (child.0 == item.bus_name() && child.1 == item.path())
    }
}

#[test]
fn a_transient_cell_recreated_at_another_address_is_still_the_child_at_its_index() {
    let item = AtspiElement::new(":1.2", "/original", 7);
    assert_eq!(resolve(&Cells { transient: true }, &item).unwrap(), 98_305);
    let error = resolve(&Cells { transient: false }, &item).unwrap_err();
    assert_eq!(error.code, ErrorCode::StaleRef);
}

#[test]
fn every_proof_and_occupant_writes_only_where_the_policy_allows() {
    let item = AtspiElement::new(":1.2", "/mouse", 7);
    let mut cases = 0;
    for (toolkit, accessible) in [("Qt", true), ("GTK", false)] {
        for counted in [false, true] {
            for (occupant, named) in [("/mouse", true), ("/appearance", false)] {
                let rows = |_: ()| Rows {
                    index: 2,
                    occupant,
                    toolkit,
                    counted,
                    writes: Default::default(),
                };
                let plain = rows(());
                let plain_result = write(&plain, &item);
                assert_eq!(plain.writes.get(), usize::from(accessible && named));
                assert_eq!(plain_result.is_ok(), accessible && named);
                let counting = rows(());
                let counting_result = write_counted(&counting, &item);
                let allowed = accessible || counted;
                assert_eq!(counting.writes.get(), usize::from(allowed && named));
                assert_eq!(counting_result.is_ok(), allowed && named);
                if !allowed {
                    assert_eq!(
                        counting_result.unwrap_err().details.unwrap()["kind"],
                        UNPROVEN_INDEX_KIND
                    );
                }
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 8);
}

#[test]
fn the_proof_is_verified_counted_or_unproven_and_counts_only_when_needed() {
    let never = || -> Result<bool, AdapterError> { panic!("counted without need") };
    assert_eq!(IndexProof::of(true, never).unwrap(), IndexProof::Verified);
    assert_eq!(
        IndexProof::of(false, || Ok(true)).unwrap(),
        IndexProof::Counted
    );
    assert_eq!(
        IndexProof::of(false, || Ok(false)).unwrap(),
        IndexProof::Unproven
    );
    assert!(IndexProof::of(false, || Err(AdapterError::internal("bus"))).is_err());
}

#[test]
fn a_counted_list_needs_its_count_and_its_items_to_prove_one_list() {
    let counted = |presented, answered_last, refused_past, foreign| CountedList {
        presented,
        answered_last,
        refused_past,
        foreign,
    };
    assert!(counted(3, true, true, None).proves_same_list());
    assert!(!counted(0, true, true, None).proves_same_list());
    assert!(!counted(3, false, true, None).proves_same_list());
    assert!(!counted(3, true, false, None).proves_same_list());
    assert!(!counted(3, true, true, Some(0)).proves_same_list());
}

#[test]
fn a_presented_child_is_an_item_only_when_its_state_permits_selection() {
    use crate::tree::vocabulary::state_bits::SELECTED;
    assert!(selectable(&[1 << SELECTABLE]));
    assert!(!selectable(&[1 << SELECTED]));
    assert!(!selectable(&[]));
}
