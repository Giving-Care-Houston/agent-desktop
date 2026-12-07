from __future__ import annotations

import contextlib
import os
import re
import shutil
import signal
import subprocess
import time
from pathlib import Path

from oracle import x11
from oracle.atspi_raw import poll
from oracle.proc import members
from runner.helper import nodes, require
from runner.legs import implementation
from runner.session import HARNESS_ROOT
from runner.verdict import LegContext

SANDBOX = "e2e"
ZOO = HARNESS_ROOT / "apps" / "zoo_gtk3.py"
BUTTON = "zoo-button"
RUNNING_DEADLINE_S = 60.0
INPUT_EVENT = re.compile(r"MotionNotify|ButtonPress|ButtonRelease|\((?:Motion|ButtonPress|ButtonRelease|RawMotion|RawButtonPress|RawButtonRelease)\)")


def sandbox(ctx: LegContext, *argv: str, ok: bool = True):
    reply = ctx.product(["sandbox", *argv], headed=False, timeout_s=120.0)
    if ok:
        require(reply.ok, f"sandbox {argv}: {reply.raw}")
    return reply


def guest(ctx: LegContext, *argv: str, ok: bool = True):
    reply = ctx.product(["sandbox", "exec", SANDBOX, "--", *argv], headed=False, timeout_s=120.0)
    if ok:
        require(reply.ok, f"guest {argv}: {reply.raw}")
    return reply


def state_of(reply) -> str | None:
    return (reply.data or {}).get("state")


def runtime_dir(ctx: LegContext) -> Path:
    found = sorted(ctx.tier.state_root.rglob("runtime_dir"))
    found = [path for path in found if path.parent.name == SANDBOX]
    require(len(found) == 1, f"expected one runtime_dir record for {SANDBOX}: {found}")
    return Path(found[0].read_text().strip())


def poll_status(ctx: LegContext, deadline_s: float, stop_on: tuple[str, ...]) -> list[str]:
    seen: list[str] = []

    def reached():
        current = state_of(sandbox(ctx, "status", SANDBOX))
        if not seen or seen[-1] != current:
            seen.append(current)
        return current in stop_on

    poll(reached, deadline_s)
    return seen


def wait_running(ctx: LegContext) -> list[str]:
    seen = poll_status(ctx, RUNNING_DEADLINE_S, ("running", "broken"))
    require(seen and seen[-1] == "running", f"sandbox never reached running: {seen}")
    return seen


def host_logger(ctx: LegContext, path: Path) -> subprocess.Popen:
    env = dict(ctx.tier.env)
    if shutil.which("xinput"):
        argv = ["xinput", "test-xi2", "--root"]
    elif shutil.which("xev"):
        argv = ["xev", "-root", "-event", "mouse"]
    else:
        raise NotImplementedError("neither xinput nor xev is installed for the host input logger")
    stream = path.open("wb")
    child = subprocess.Popen(argv, env=env, stdout=stream, stderr=subprocess.STDOUT, start_new_session=True)
    stream.close()
    return child


def input_events(path: Path) -> int:
    return len(INPUT_EVENT.findall(path.read_text(errors="replace"))) if path.exists() else 0


def prove_logger_sees_host_input(ctx: LegContext, path: Path) -> None:
    x, y = x11.pointer(ctx.tier)
    baseline = input_events(path)

    def moved():
        subprocess.run(["xdotool", "mousemove", str(x + 3), str(y + 3), "mousemove", str(x), str(y)],
                       env=ctx.tier.env, check=True, timeout=5)
        return input_events(path) > baseline

    require(poll(moved, 5.0), "the host input logger saw no motion from a control move; it cannot prove silence")
    require(x11.pointer(ctx.tier) == (x, y), "the control move did not restore the pointer")


def stop_logger(child: subprocess.Popen) -> None:
    with contextlib.suppress(ProcessLookupError):
        os.killpg(child.pid, signal.SIGTERM)
    try:
        child.wait(timeout=3)
    except subprocess.TimeoutExpired:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(child.pid, signal.SIGKILL)
        child.wait(timeout=3)


def guest_button_ref(ctx: LegContext, window: str) -> str:
    def find():
        reply = guest(ctx, "snapshot", "--window-id", window, "-i", ok=False)
        if not reply.ok:
            return None
        refs = {item["ref_id"] for item in nodes(reply.data) if item.get("name") == BUTTON
                and isinstance(item.get("ref_id"), str)}
        return refs.pop() if len(refs) == 1 else None

    found = poll(find, 30.0)
    require(found, f"the guest snapshot never showed one {BUTTON} ref")
    return found


def activations(log: Path) -> int:
    return log.read_text().count('"event": "activate"') if log.exists() else 0


def teardown(ctx: LegContext, rt: Path | None) -> list[tuple[int, str, str]]:
    sandbox(ctx, "stop", SANDBOX, ok=False)
    sandbox(ctx, "rm", SANDBOX, ok=False)
    survivors = members(rt) if rt is not None else []
    for pid, _start, _comm in survivors:
        with contextlib.suppress(ProcessLookupError, PermissionError):
            os.kill(pid, signal.SIGKILL)
    return survivors


@implementation("sandbox.x11_isolated_click")
def x11_isolated_click(ctx: LegContext) -> None:
    log = ctx.tier.runtime_dir / "sandbox-zoo.log"
    log.unlink(missing_ok=True)
    events = ctx.tier.runtime_dir / "host-input.log"
    events.unlink(missing_ok=True)
    ctx.before("proc.sandbox_members", [])
    ctx.before("applog.guest_activations", activations(log))
    ctx.before("x11.pointer", x11.pointer(ctx.tier))
    ctx.before("x11.active_window", x11.active_window(ctx.tier))
    ctx.before("x11.host_windows", x11.stacking_xids(ctx.tier))
    ctx.before("x11.host_input_events", 0)
    rt = None
    logger = None
    survivors: list[tuple[int, str, str]] = []
    try:
        sandbox(ctx, "install")
        sandbox(ctx, "create", SANDBOX, "--provider", "linux", "--set", "display=x11")
        sandbox(ctx, "start", SANDBOX)
        rt = runtime_dir(ctx)
        wait_running(ctx)
        require(members(rt), "a running sandbox has no member process under its runtime directory")
        launched = guest(ctx, "launch", "python3", "--arg", str(ZOO), "--arg", str(log))
        require(launched.ok, launched.raw)
        window = ((launched.data or {}).get("window") or {}).get("id")
        require(window, f"the guest launch reported no window id: {launched.raw}")
        ref = guest_button_ref(ctx, window)
        logger = host_logger(ctx, events)
        time.sleep(0.5)
        prove_logger_sees_host_input(ctx, events)
        pointer = x11.pointer(ctx.tier)
        active = x11.active_window(ctx.tier)
        windows = x11.stacking_xids(ctx.tier)
        mark = input_events(events)
        clicked = guest(ctx, "--headed", "click", ref)
        require(clicked.ok, clicked.raw)
        require(clicked.elapsed_ms < 10000, f"the guest click waited {clicked.elapsed_ms} ms; it contends with the host lease")
        require(poll(lambda: activations(log) == 1, 5.0, floor_s=0.3), "the guest app log shows no activation")
        require(activations(log) == 1, f"expected exactly one guest activation, saw {activations(log)}")
        time.sleep(0.5)
        host_events = input_events(events) - mark
        ctx.after("applog.guest_activations", activations(log))
        ctx.after("x11.host_input_events", host_events)
        ctx.after("x11.pointer", x11.pointer(ctx.tier))
        ctx.after("x11.active_window", x11.active_window(ctx.tier))
        ctx.after("x11.host_windows", x11.stacking_xids(ctx.tier))
        require(host_events == 0, f"the host logger saw {host_events} pointer events during the guest click")
        require(x11.pointer(ctx.tier) == pointer, "the host pointer moved")
        require(x11.active_window(ctx.tier) == active, "the host active window changed")
        require(x11.stacking_xids(ctx.tier) == windows, "a window appeared on the host display")
    finally:
        if logger is not None:
            stop_logger(logger)
        survivors = teardown(ctx, rt)
        log.unlink(missing_ok=True)
        events.unlink(missing_ok=True)
    require(not survivors, f"processes of the stopped sandbox survived stop and rm: {survivors}")
    ctx.after("proc.sandbox_members", [item[0] for item in survivors])
    ctx.restored("proc.sandbox_members", [])
    ctx.restored("applog.guest_activations", activations(log))
    ctx.restored("x11.host_input_events", 0)
    ctx.restored("x11.pointer", x11.pointer(ctx.tier))
    ctx.restored("x11.active_window", x11.active_window(ctx.tier))
    ctx.restored("x11.host_windows", x11.stacking_xids(ctx.tier))
    require(sandbox(ctx, "status", SANDBOX, ok=False).ok is False, "the removed sandbox still answers status")


def stalled_display(rt: Path) -> int | None:
    for pid, _start, comm in members(rt):
        if comm == "Xvfb":
            return pid
    return None


@implementation("sandbox.stalled_display_never_running")
def stalled_display_never_running(ctx: LegContext) -> None:
    """Test evidence: a frozen Xvfb must take a running sandbox through running, working, broken, in that order."""
    ctx.before("proc.sandbox_members", [])
    rt = None
    frozen = None
    survivors: list[tuple[int, str, str]] = []
    try:
        sandbox(ctx, "install")
        sandbox(ctx, "create", SANDBOX, "--provider", "linux", "--set", "display=x11")
        sandbox(ctx, "start", SANDBOX)
        rt = runtime_dir(ctx)
        before_freeze = wait_running(ctx)
        frozen = poll(lambda: stalled_display(rt), 20.0)
        require(frozen, "the guest Xvfb was not found")
        os.kill(frozen, signal.SIGSTOP)
        seen = poll_status(ctx, 45.0, ("running", "broken"))
        ctx.after("proc.sandbox_members", sorted(item[0] for item in members(rt)))
        order = [before_freeze[-1], *seen]
        require(order == ["running", "working", "broken"], f"a stalled display did not go running, working, broken in order: {order}")
        refused = guest(ctx, "list-apps", ok=False)
        require(not refused.ok, "exec ran against a broken sandbox")
    finally:
        if frozen is not None:
            with contextlib.suppress(ProcessLookupError):
                os.kill(frozen, signal.SIGCONT)
        survivors = teardown(ctx, rt)
    require(not survivors, f"processes of the stopped sandbox survived stop and rm: {survivors}")
    ctx.restored("proc.sandbox_members", [])
