use super::tests::sample;
use super::*;

fn minimal_call(tool: &Tool) -> Map<String, Value> {
    let definition = tool.definition();
    let properties = &definition["inputSchema"]["properties"];
    let required = definition["inputSchema"]["required"].as_array();
    required
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|name| (name.to_string(), sample(&properties[name])))
        .collect()
}

#[test]
fn each_access_rule_agrees_with_what_the_parsed_command_says() {
    let mut checked = 0;
    for tool in tools() {
        let argv = tool.argv(&minimal_call(&tool)).expect("argv");
        let Ok(cli) = Cli::try_parse_from(std::iter::once("agent-desktop".to_string()).chain(argv))
        else {
            continue;
        };
        let mutating = cli.command.expect("a command").is_mutating();
        let rule = command_access(&tool.path);
        assert_eq!(
            mutating,
            rule == CommandAccess::Mutating,
            "{} is {rule:?} but is_mutating() is {mutating}",
            tool.name
        );
        checked += 1;
    }
    assert!(checked > 60, "only {checked} commands were compared");
}

#[test]
fn a_read_only_server_serves_the_commands_that_can_change_nothing() {
    let names = admitted(true)
        .into_iter()
        .map(|tool| tool.name)
        .collect::<Vec<_>>();
    for served in [
        "desktop_snapshot",
        "desktop_wait",
        "desktop_screenshot",
        "desktop_clipboard_get",
        "desktop_permissions",
        "desktop_session_list",
        "desktop_trace_show",
    ] {
        assert!(names.iter().any(|name| name == served), "{served}");
    }
    for changing in [
        "desktop_click",
        "desktop_clipboard_set",
        "desktop_launch",
        "desktop_session_start",
        "desktop_trace_export",
        "desktop_batch",
        "desktop_sandbox_exec",
    ] {
        assert!(!names.iter().any(|name| name == changing), "{changing}");
    }
    assert!(admitted(false).len() > names.len());
}

#[test]
fn a_call_mutates_when_an_argument_makes_its_command_mutating() {
    let screenshot = admitted(true)
        .into_iter()
        .find(|tool| tool.name == "desktop_screenshot")
        .expect("served");
    let path = Map::from_iter([("output_path".to_string(), Value::from("/tmp/x.png"))]);
    assert!(screenshot.mutates(&path));
    assert!(!screenshot.mutates(&Map::new()));

    let permissions = admitted(true)
        .into_iter()
        .find(|tool| tool.name == "desktop_permissions")
        .expect("served");
    assert!(!permissions.mutates(&Map::new()));
    assert!(!permissions.mutates(&Map::from_iter([("guide".into(), false.into())])));
    assert!(permissions.mutates(&Map::from_iter([("guide".into(), true.into())])));
}
