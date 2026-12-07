use std::os::unix::net::UnixListener;

use super::overview_active;
use crate::system::bus::bus_deadline::within;
use crate::system::context::cached_connection::Endpoints;

#[test]
fn the_overview_read_connects_to_the_sampled_endpoint_whatever_the_environment_says() {
    let directory = crate::system::test_support::scratch_dir::ScratchDir::new("ad-ovr").into_path();
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("bus");
    let listener = UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let sampled = Endpoints::for_session(&format!("unix:path={}", path.display()));
    let deadline = agent_desktop_core::Deadline::after(300).unwrap();
    let _ = within(deadline, async { Ok(overview_active(&sampled).await) });
    let accepted = listener.accept().is_ok();
    let _ = std::fs::remove_dir_all(&directory);
    assert!(accepted);
}
