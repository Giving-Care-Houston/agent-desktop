use super::*;
use core_foundation::{
    base::TCFType, boolean::CFBoolean, dictionary::CFDictionary, number::CFNumber, string::CFString,
};

#[test]
fn a_dock_level_window_is_read_into_the_stack() {
    let bounds = CFDictionary::from_CFType_pairs(&[
        (CFString::new("X"), CFNumber::from(10).as_CFType()),
        (CFString::new("Y"), CFNumber::from(20).as_CFType()),
        (CFString::new("Width"), CFNumber::from(30).as_CFType()),
        (CFString::new("Height"), CFNumber::from(40).as_CFType()),
    ]);
    let dictionary = CFDictionary::from_CFType_pairs(&[
        (
            CFString::new("kCGWindowLayer"),
            CFNumber::from(25).as_CFType(),
        ),
        (
            CFString::new("kCGWindowIsOnscreen"),
            CFBoolean::from(true).as_CFType(),
        ),
        (
            CFString::new("kCGWindowOwnerPID"),
            CFNumber::from(77).as_CFType(),
        ),
        (
            CFString::new("kCGWindowNumber"),
            CFNumber::from(9).as_CFType(),
        ),
        (CFString::new("kCGWindowBounds"), bounds.as_CFType()),
    ]);
    let record = stack_record(&dictionary).unwrap().unwrap();
    assert_eq!(
        (record.pid, record.window_number, record.visible),
        (77, 9, true)
    );
    assert_eq!(record.bounds.width, 30.0);
}
