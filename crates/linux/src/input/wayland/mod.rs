mod compositor_owner;
pub(crate) mod desktop_error;
pub(crate) mod edge_report;
pub(crate) mod edge_send;
pub(crate) mod layout;
pub(crate) mod pointer_gesture;
pub(crate) mod pointer_map;
pub(crate) mod pointer_send;
pub(crate) mod pointer_virtual;
pub(crate) mod remote_desktop;
pub(crate) mod sink;
pub(crate) mod virtual_devices;
pub(crate) mod virtual_keymap;
pub(crate) mod virtual_seat;

#[cfg(test)]
mod mutter_peer;
