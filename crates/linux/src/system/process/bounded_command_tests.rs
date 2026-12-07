use super::{
    BoundedCommand, STDERR_TAIL_BYTES, StreamKind, finish, run, start_drain, wait_for_exit,
};
use agent_desktop_core::{Deadline, ErrorCode};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(in crate::system::process) const PID_FILE_ENV: &str = "AD_BOUNDED_TEST_PID_FILE";
pub(in crate::system::process) const SCRIPT_ENV: &str = "AD_BOUNDED_TEST_SCRIPT";
pub(in crate::system::process) const OBEYS_TERM: &str = "echo $$ > \"$1\"; sleep 30; :";
pub(in crate::system::process) const IGNORES_TERM: &str =
    "trap '' TERM; echo $$ > \"$1\"; sleep 30; :";

pub(in crate::system::process) fn command(
    script: &str,
    pid_file: &Path,
    timeout: Duration,
) -> BoundedCommand {
    BoundedCommand {
        program: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            script.into(),
            "sh".into(),
            pid_file.display().to_string(),
        ],
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        working_dir: std::env::temp_dir(),
        deadline: Deadline::from_duration(timeout).unwrap(),
    }
}

pub(in crate::system::process) fn pid_file(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("ad-bounded-{label}-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

pub(in crate::system::process) fn group_has_running_member(group: i32) -> bool {
    std::fs::read_dir("/proc")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<i32>().ok())
        .any(|pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            let rest = stat
                .rsplit_once(')')
                .map_or("", |(_, rest)| rest.trim_start());
            let mut fields = rest.split_whitespace();
            let state = fields.next().unwrap_or("Z");
            let process_group = fields.nth(1).and_then(|field| field.parse::<i32>().ok());
            state != "Z" && process_group == Some(group)
        })
}

pub(in crate::system::process) fn group_ends(group: i32) -> bool {
    let started = Instant::now();
    while group_has_running_member(group) {
        if started.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

#[test]
fn deadline_stops_the_whole_group_including_a_term_ignoring_leader() {
    let pids = pid_file("deadline");
    let script = "trap '' TERM; echo $$ > \"$1\"; sleep 30 & wait";
    let started = Instant::now();

    let error = run(&command(script, &pids, Duration::from_secs(2)))
        .expect_err("the command must time out");

    assert_eq!(error.code, ErrorCode::Timeout);
    assert!(started.elapsed() < Duration::from_secs(4));
    assert!(group_ends(wait_for_pid(&pids)));
}

#[test]
fn stderr_flood_is_a_limit_error_with_a_tail_and_no_survivor() {
    let pids = pid_file("flood");
    let script = "echo $$ > \"$1\"; yes | head -c 20971520 >&2; sleep 30";

    let error = run(&command(script, &pids, Duration::from_secs(20)))
        .expect_err("the flood must be refused");

    let details = error.details.expect("limit details");
    assert_eq!(details["kind"], "subprocess_output_limit");
    assert_eq!(
        details["stderr_tail"].as_str().unwrap().len(),
        STDERR_TAIL_BYTES
    );
    assert!(group_ends(wait_for_pid(&pids)));
}

#[test]
fn a_signal_death_reports_128_plus_the_signal() {
    let pids = pid_file("signal");

    let output = run(&command("kill -TERM $$", &pids, Duration::from_secs(5))).unwrap();

    assert_eq!(output.status, Some(143));
}

#[test]
fn stdout_and_a_stderr_tail_come_back_on_a_normal_exit() {
    let pids = pid_file("normal");
    let script = "echo out; yes e | head -c 10000 >&2; exit 3";

    let output = run(&command(script, &pids, Duration::from_secs(5))).unwrap();

    assert_eq!(output.status, Some(3));
    assert_eq!(output.stdout, b"out\n");
    assert_eq!(output.stderr_tail.len(), STDERR_TAIL_BYTES);
}

#[test]
#[ignore = "re-executed as a child by an_interrupted_host_takes_the_active_group_with_it"]
fn helper_runs_a_slow_command() {
    let Some(pid_file) = std::env::var_os(PID_FILE_ENV) else {
        return;
    };
    let script = std::env::var(SCRIPT_ENV).unwrap_or_default();
    let _ = run(&command(
        &script,
        Path::new(&pid_file),
        Duration::from_secs(60),
    ));
}

#[test]
fn an_interrupted_host_takes_the_active_group_with_it() {
    assert_group_dies_with_host("obeys", OBEYS_TERM);
}

#[test]
fn an_interrupted_host_kills_a_group_that_ignores_term() {
    assert_group_dies_with_host("ignores", IGNORES_TERM);
}

pub(in crate::system::process) fn helper_name(helper: &str) -> String {
    let module = module_path!();
    let local = module.split_once("::").map_or(module, |(_, rest)| rest);
    format!("{local}::{helper}")
}

fn assert_group_dies_with_host(label: &str, script: &str) {
    let pids = pid_file(&format!("host-{label}"));
    let mut host = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &helper_name("helper_runs_a_slow_command"),
        ])
        .env(PID_FILE_ENV, &pids)
        .env(SCRIPT_ENV, script)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let group = loop {
        if let Ok(pid) = std::fs::read_to_string(&pids)
            .unwrap_or_default()
            .trim()
            .parse::<i32>()
        {
            break pid;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the helper never started"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(group_has_running_member(group));

    unsafe { libc::kill(host.id() as i32, libc::SIGTERM) };
    host.wait().unwrap();

    let survived = group_has_running_member(group);
    if survived {
        unsafe { libc::kill(-group, libc::SIGKILL) };
    }
    assert!(!survived, "the group outlived its interrupted host");
}

#[test]
fn a_grandchild_holding_stdout_does_not_outlive_a_successful_run() {
    let pids = pid_file("grandchild");
    let script = "echo $$ > \"$1\"; sleep 30 & exit 0";

    let output = run(&command(script, &pids, Duration::from_secs(10))).unwrap();

    assert_eq!(output.status, Some(0));
    assert!(group_ends(wait_for_pid(&pids)));
}

pub(in crate::system::process) fn wait_for_pid(path: &Path) -> i32 {
    let started = Instant::now();
    loop {
        if let Ok(pid) = std::fs::read_to_string(path)
            .unwrap_or_default()
            .trim()
            .parse::<i32>()
        {
            return pid;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the helper never started"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn open_pipe() -> (std::fs::File, std::fs::File) {
    use std::os::fd::FromRawFd;
    let mut ends = [0_i32; 2];
    assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
    unsafe {
        (
            std::fs::File::from_raw_fd(ends[0]),
            std::fs::File::from_raw_fd(ends[1]),
        )
    }
}

#[test]
fn no_grace_left_is_a_timeout_and_never_a_truncated_success() {
    use std::io::Write;
    use std::os::unix::process::ExitStatusExt;
    let (reader, mut writer) = open_pipe();
    writer.write_all(&[b'x'; 1024]).unwrap();
    let drain = start_drain(reader, StreamKind::Whole);

    let outcome = finish(
        std::process::ExitStatus::from_raw(0),
        Some(drain),
        None,
        Duration::ZERO,
    );

    assert_eq!(outcome.unwrap_err().code, ErrorCode::Timeout);
}

#[test]
fn a_reader_that_never_sees_eof_does_not_block_a_success_with_grace_left() {
    use std::io::Write;
    use std::os::unix::process::ExitStatusExt;
    let (reader, mut writer) = open_pipe();
    writer.write_all(b"done\n").unwrap();
    let drain = start_drain(reader, StreamKind::Whole);

    let output = finish(
        std::process::ExitStatus::from_raw(0),
        Some(drain),
        None,
        Duration::from_millis(100),
    )
    .unwrap();

    assert_eq!(output.stdout, b"done\n");
    drop(writer);
}

#[test]
fn a_child_reaped_by_the_interrupt_handler_counts_as_exited() {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "exit 0"])
        .spawn()
        .unwrap();
    unsafe { libc::waitpid(child.id() as i32, std::ptr::null_mut(), 0) };

    let status = wait_for_exit(
        &mut child,
        &[],
        Deadline::from_duration(Duration::from_secs(5)).unwrap(),
    );

    assert!(status.is_ok());
}
