use super::{host_display_for, run_provider_script};
use agent_desktop_core::{ErrorCode, ProviderScriptRequest};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Workdir(PathBuf);

impl Workdir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ad-provider-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn request(&self, script: &str, timeout: Duration) -> ProviderScriptRequest {
        let path = self.0.join("script.sh");
        std::fs::write(&path, script).unwrap();
        ProviderScriptRequest {
            script: path,
            args: vec![self.0.join("pids").display().to_string()],
            env: Vec::new(),
            working_dir: self.0.clone(),
            timeout,
        }
    }

    fn pids(&self) -> Vec<i32> {
        std::fs::read_to_string(self.0.join("pids"))
            .unwrap()
            .split_whitespace()
            .map(|pid| pid.parse().unwrap())
            .collect()
    }
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn is_running(pid: i32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let state = stat
        .rsplit_once(')')
        .map_or("", |(_, rest)| rest.trim_start());
    !state.starts_with('Z')
}

#[test]
fn a_json_line_on_stdout_comes_back_with_status_zero() {
    let work = Workdir::new("json");

    let output =
        run_provider_script(&work.request("printf '{\"ok\":true}\\n'\n", Duration::from_secs(5)))
            .unwrap();

    assert_eq!(output.status, Some(0));
    assert_eq!(output.stdout, b"{\"ok\":true}\n");
}

#[test]
fn a_detached_process_does_not_block_the_return_and_stays_alive() {
    let work = Workdir::new("detached");
    let script = "setsid sh -c 'echo $$ > \"$1\"; exec sleep 30' sh \"$1\" &\nwhile [ ! -s \"$1\" ]; do sleep 0.01; done\n";
    let started = Instant::now();

    let output = run_provider_script(&work.request(script, Duration::from_secs(10))).unwrap();

    let detached = work.pids()[0];
    let alive = is_running(detached);
    unsafe { libc::kill(detached, libc::SIGKILL) };
    assert_eq!(output.status, Some(0));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(alive);
}

#[test]
fn a_stderr_flood_is_a_plain_error_and_leaves_no_child() {
    let work = Workdir::new("flood");
    let script = "echo $$ > \"$1\"\nyes | head -c 20971520 >&2\nsleep 30\n";

    let error = run_provider_script(&work.request(script, Duration::from_secs(20)))
        .expect_err("the flood must be refused");

    assert_eq!(error.code, ErrorCode::ActionFailed);
    assert!(error.message.contains("more output"));
    assert!(work.pids().iter().all(|pid| !is_running(*pid)));
}

#[test]
fn the_child_environment_holds_only_the_allowed_names_and_the_provider_variables() {
    const CALLER_ONLY: &str = "AD_PROVIDER_TEST_CALLER_ONLY";
    unsafe { std::env::set_var(CALLER_ONLY, "leak") };
    let work = Workdir::new("env");
    let mut request = work.request("env | cut -d= -f1\n", Duration::from_secs(5));
    request
        .env
        .push(("AD_PROVIDER_TEST_REQUESTED".into(), "1".into()));

    let output = run_provider_script(&request).unwrap();

    let names: Vec<String> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let unexpected: Vec<&String> = names
        .iter()
        .filter(|name| {
            ![
                "PATH",
                "HOME",
                "TMPDIR",
                "PWD",
                "SHLVL",
                "_",
                "AD_PROVIDER_TEST_REQUESTED",
            ]
            .contains(&name.as_str())
        })
        .collect();
    assert!(unexpected.is_empty(), "unexpected names {unexpected:?}");
    assert!(
        names
            .iter()
            .any(|name| name == "AD_PROVIDER_TEST_REQUESTED")
    );
}

fn stdin_request(work: &Workdir, verb: &str) -> ProviderScriptRequest {
    let mut request = work.request("cat\n", Duration::from_secs(5));
    request.args = vec![verb.to_owned()];
    request
}

fn with_stdin_text<T>(text: &str, run: impl FnOnce() -> T) -> T {
    static STDIN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = STDIN_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let source = std::env::temp_dir().join(format!("ad-provider-stdin-{}", std::process::id()));
    std::fs::write(&source, text).unwrap();
    let file = std::fs::File::open(&source).unwrap();
    let saved = unsafe { libc::dup(libc::STDIN_FILENO) };
    unsafe { libc::dup2(std::os::fd::AsRawFd::as_raw_fd(&file), libc::STDIN_FILENO) };
    let result = run();
    unsafe { libc::dup2(saved, libc::STDIN_FILENO) };
    unsafe { libc::close(saved) };
    let _ = std::fs::remove_file(&source);
    result
}

#[test]
fn the_exec_verb_gets_the_stdin_of_the_caller() {
    let work = Workdir::new("stdin-exec");

    let output = with_stdin_text("from stdin", || {
        run_provider_script(&stdin_request(&work, "exec")).unwrap()
    });

    assert_eq!(output.stdout, b"from stdin");
}

#[test]
fn a_verb_other_than_exec_reads_an_empty_stdin() {
    let work = Workdir::new("stdin-status");

    let output = with_stdin_text("from stdin", || {
        run_provider_script(&stdin_request(&work, "status")).unwrap()
    });

    assert!(output.stdout.is_empty());
}

fn request_for(verb: &str, window: Option<&str>) -> ProviderScriptRequest {
    ProviderScriptRequest {
        script: PathBuf::from("provider.sh"),
        args: vec![verb.to_owned()],
        env: window
            .map(|value| vec![("AD_SET_WINDOW".to_owned(), value.to_owned())])
            .unwrap_or_default(),
        working_dir: PathBuf::from("."),
        timeout: Duration::from_secs(1),
    }
}

fn host_session(key: &str) -> Option<String> {
    match key {
        "WAYLAND_DISPLAY" => Some("wayland-9".to_owned()),
        "XDG_RUNTIME_DIR" => Some("/run/user/1000".to_owned()),
        _ => None,
    }
}

#[test]
fn only_a_start_with_the_window_on_gets_the_host_display_under_host_names() {
    let forwarded = host_display_for(&request_for("start", Some("on")), host_session);
    assert_eq!(
        forwarded,
        vec![
            ("AD_HOST_WAYLAND_DISPLAY".to_owned(), "wayland-9".to_owned()),
            (
                "AD_HOST_XDG_RUNTIME_DIR".to_owned(),
                "/run/user/1000".to_owned()
            ),
        ]
    );
    for (verb, window) in [
        ("start", None),
        ("start", Some("off")),
        ("create", Some("on")),
        ("exec", Some("on")),
        ("status", Some("on")),
    ] {
        assert!(
            host_display_for(&request_for(verb, window), host_session).is_empty(),
            "{verb} with window {window:?} got the host display"
        );
    }
}
