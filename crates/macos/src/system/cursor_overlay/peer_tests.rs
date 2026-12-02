use super::*;

#[test]
fn the_peer_of_a_socket_is_named_by_its_process_id() {
    let (left, right) = UnixStream::pair().unwrap();

    assert_eq!(peer_pid(&left), Some(std::process::id()));
    assert_eq!(peer_pid(&right), Some(std::process::id()));
}

#[test]
fn the_image_of_the_peer_is_matched_by_the_shared_predicate() {
    assert!(image_is_renderer(Path::new("/opt/agent-desktop")));
    assert!(image_is_renderer(Path::new(
        "/x/agent-desktop-darwin-arm64"
    )));
    assert!(!image_is_renderer(Path::new("/usr/bin/python3")));
    assert!(!image_is_renderer(Path::new("/x/agent-desktop-darwin-arm")));
    assert!(image_path_of(std::process::id()).is_some());
}
