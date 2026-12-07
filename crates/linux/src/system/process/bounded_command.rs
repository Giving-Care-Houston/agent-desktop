use std::io::Read;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_desktop_core::{AdapterError, Deadline, DeliverySemantics, ErrorCode};

use super::interrupt_forwarding::{ActiveGroup, BlockedSignals};

pub(crate) const STDERR_TAIL_BYTES: usize = 4096;
pub(crate) const OUTPUT_LIMIT_KIND: &str = "subprocess_output_limit";
const STREAM_CAP_BYTES: usize = 8 * 1024 * 1024;
const MAX_CLEANUP_RESERVE: Duration = Duration::from_millis(250);
const TERM_GRACE: Duration = Duration::from_millis(100);
const EOF_GRACE: Duration = Duration::from_millis(250);
const FIRST_PAUSE: Duration = Duration::from_millis(1);
const LONGEST_PAUSE: Duration = Duration::from_millis(20);
pub(crate) struct BoundedCommand {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) working_dir: PathBuf,
    pub(crate) deadline: Deadline,
}

#[derive(Debug)]
pub(crate) struct BoundedOutput {
    pub(crate) status: Option<i32>,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr_tail: Vec<u8>,
}

#[derive(Default)]
struct StreamState {
    bytes: Vec<u8>,
    tail: Vec<u8>,
}

struct Drain {
    state: Arc<Mutex<StreamState>>,
    finished: Receiver<()>,
    exceeded: Arc<AtomicBool>,
}

pub(crate) fn run(command: &BoundedCommand) -> Result<BoundedOutput, AdapterError> {
    let remaining = command.deadline.remaining();
    if remaining.is_zero() {
        return Err(AdapterError::timeout(
            "The command has no cleanup budget left",
        ));
    }
    let work_deadline = command
        .deadline
        .reserving((remaining / 4).min(MAX_CLEANUP_RESERVE));
    let blocked = BlockedSignals::block();
    let active = ActiveGroup::reserve()?;
    let mut child = spawn(command)?;
    let group = i32::try_from(child.id()).map_err(|_| {
        let _ = child.kill();
        let _ = child.wait();
        AdapterError::internal("The child process id does not fit a process group id")
    })?;
    active.bind(group);
    drop(blocked);
    let stdout = child
        .stdout
        .take()
        .map(|pipe| start_drain(pipe, StreamKind::Whole));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| start_drain(pipe, StreamKind::Tail));
    let outcome = wait_for_exit(
        &mut child,
        &[stdout.as_ref(), stderr.as_ref()],
        work_deadline,
    );
    match outcome {
        Ok(status) => {
            let grace = command.deadline.remaining().min(EOF_GRACE);
            stop_group(&mut child, group, command.deadline);
            finish(status, stdout, stderr, grace)
        }
        Err(error) => {
            let failures = stop_group(&mut child, group, command.deadline);
            let mut error = if exceeded(stdout.as_ref()) || exceeded(stderr.as_ref()) {
                output_limit_error(stdout.as_ref(), stderr.as_ref())
            } else {
                error
            };
            if !failures.is_empty() {
                error = error.with_platform_detail(failures.join("; "));
            }
            Err(error)
        }
    }
}

fn clear_signal_mask() -> std::io::Result<()> {
    let mut empty: libc::sigset_t = unsafe { std::mem::zeroed() };
    unsafe { libc::sigemptyset(&mut empty) };
    unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &empty, std::ptr::null_mut()) };
    Ok(())
}

fn spawn(command: &BoundedCommand) -> Result<Child, AdapterError> {
    let mut spawning = Command::new(&command.program);
    unsafe { spawning.pre_exec(clear_signal_mask) };
    spawning
        .args(&command.args)
        .env_clear()
        .envs(command.env.iter().map(|(name, value)| (name, value)))
        .current_dir(&command.working_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|error| {
            AdapterError::internal(format!("Could not start the command: {error}"))
                .with_disposition(DeliverySemantics::not_delivered())
        })
}

fn wait_for_exit(
    child: &mut Child,
    drains: &[Option<&Drain>],
    deadline: Deadline,
) -> Result<ExitStatus, AdapterError> {
    let mut pause = FIRST_PAUSE;
    loop {
        if drains
            .iter()
            .flatten()
            .any(|drain| drain.exceeded.load(Ordering::SeqCst))
        {
            return Err(AdapterError::internal(
                "The command output went over its cap",
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) if error.raw_os_error() == Some(libc::ECHILD) => {
                return Ok(ExitStatus::from_raw(libc::SIGTERM));
            }
            Err(error) => {
                return Err(AdapterError::internal(format!(
                    "Could not read the command status: {error}"
                )));
            }
        }
        let slice = deadline
            .remaining_slice(pause)
            .map_err(|_| AdapterError::timeout("The command did not finish in time"))?;
        std::thread::sleep(slice);
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

fn finish(
    status: ExitStatus,
    stdout: Option<Drain>,
    stderr: Option<Drain>,
    grace: Duration,
) -> Result<BoundedOutput, AdapterError> {
    if grace.is_zero() {
        return Err(AdapterError::timeout("The command did not finish in time"));
    }
    for drain in [&stdout, &stderr].into_iter().flatten() {
        let _ = drain.finished.recv_timeout(grace);
    }
    if exceeded(stdout.as_ref()) || exceeded(stderr.as_ref()) {
        return Err(output_limit_error(stdout.as_ref(), stderr.as_ref()));
    }
    Ok(BoundedOutput {
        status: status
            .code()
            .or_else(|| status.signal().map(|signal| 128 + signal)),
        stdout: snapshot(stdout.as_ref(), |state| state.bytes.clone()),
        stderr_tail: snapshot(stderr.as_ref(), |state| state.tail.clone()),
    })
}

fn exceeded(drain: Option<&Drain>) -> bool {
    drain.is_some_and(|drain| drain.exceeded.load(Ordering::SeqCst))
}

fn snapshot(drain: Option<&Drain>, read: impl Fn(&StreamState) -> Vec<u8>) -> Vec<u8> {
    drain
        .and_then(|drain| drain.state.lock().ok().map(|state| read(&state)))
        .unwrap_or_default()
}

fn output_limit_error(stdout: Option<&Drain>, stderr: Option<&Drain>) -> AdapterError {
    let tail =
        |drain| String::from_utf8_lossy(&snapshot(drain, |state| state.tail.clone())).into_owned();
    AdapterError::new(
        ErrorCode::AppUnresponsive,
        "The command output went over its cap",
    )
    .with_details(serde_json::json!({
        "kind": OUTPUT_LIMIT_KIND,
        "limit_bytes": STREAM_CAP_BYTES,
        "stderr_tail": tail(stderr),
        "stdout_tail": tail(stdout),
    }))
}

#[derive(Clone, Copy)]
enum StreamKind {
    Whole,
    Tail,
}

fn start_drain<R: Read + Send + 'static>(mut pipe: R, kind: StreamKind) -> Drain {
    let state = Arc::new(Mutex::new(StreamState::default()));
    let exceeded = Arc::new(AtomicBool::new(false));
    let (done, finished) = mpsc::channel();
    let shared = Arc::clone(&state);
    let flag = Arc::clone(&exceeded);
    std::thread::spawn(move || {
        let mut chunk = [0_u8; 8192];
        let mut total = 0_usize;
        while let Ok(read) = pipe.read(&mut chunk) {
            if read == 0 {
                break;
            }
            total += read;
            if let Ok(mut held) = shared.lock() {
                if matches!(kind, StreamKind::Whole) && total <= STREAM_CAP_BYTES {
                    held.bytes.extend_from_slice(&chunk[..read]);
                }
                append_tail(&mut held.tail, &chunk[..read]);
                if total > STREAM_CAP_BYTES {
                    flag.store(true, Ordering::SeqCst);
                }
            }
        }
        let _ = done.send(());
    });
    Drain {
        state,
        finished,
        exceeded,
    }
}

fn append_tail(tail: &mut Vec<u8>, chunk: &[u8]) {
    tail.extend_from_slice(chunk);
    let overflow = tail.len().saturating_sub(STDERR_TAIL_BYTES);
    tail.drain(..overflow);
}

fn stop_group(child: &mut Child, group: i32, deadline: Deadline) -> Vec<String> {
    let mut failures = Vec::new();
    signal_group(group, libc::SIGTERM, &mut failures);
    let grace = deadline.capped(TERM_GRACE);
    while !grace.is_expired() && group_exists(group) {
        let _ = child.try_wait();
        std::thread::sleep(grace.remaining().min(Duration::from_millis(5)));
    }
    signal_group(group, libc::SIGKILL, &mut failures);
    let mut pause = FIRST_PAUSE;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return failures,
            Err(error) if error.raw_os_error() == Some(libc::ECHILD) => return failures,
            Ok(None) if !deadline.is_expired() => {
                std::thread::sleep(deadline.remaining().min(pause));
                pause = (pause * 2).min(LONGEST_PAUSE);
            }
            Ok(None) | Err(_) => {
                failures.push("the command could not be reaped before the deadline".to_owned());
                return failures;
            }
        }
    }
}

fn signal_group(group: i32, signal: i32, failures: &mut Vec<String>) {
    if unsafe { libc::kill(-group, signal) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            failures.push(format!("signal {signal} to process group {group}: {error}"));
        }
    }
}

fn group_exists(group: i32) -> bool {
    unsafe { libc::kill(-group, 0) == 0 }
}

#[cfg(test)]
#[path = "bounded_command_tests.rs"]
pub(super) mod tests;
