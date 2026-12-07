use super::window_context::{Decode, Encode, ReadDisplays, ReadWindow};
use crate::system::x11::capture::grab::Grabber;
use crate::system::x11::stacking::types::StackingSource;

/// Everything a capture reads from outside the process, behind seams a test
/// replaces.
pub(crate) struct CaptureEnv<'a> {
    pub(crate) grabber: &'a dyn Grabber,
    pub(crate) stacking: &'a dyn StackingSource,
    pub(crate) read_window: Box<ReadWindow<'a>>,
    pub(crate) read_displays: Box<ReadDisplays<'a>>,
    pub(crate) decode: Decode,
    pub(crate) encode: Encode,
    pub(crate) stopped: fn(u32) -> bool,
}
