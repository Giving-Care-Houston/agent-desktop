"""Run and check platform-independent change proofs.

A proof runs the same reviewed leg against the base and head commits in
detached worktrees. The runner records the harness exit status and copies the
harness's evidence; the checker maps a diff to the legs it requires and rejects
missing, stale, blocked, untrusted or unexpected results.

Usage:
  proof_change.py list
  proof_change.py run --leg ID --base REF --head REF [--proof-dir DIR] [--trusted]
  proof_change.py check --base REF --head REF [--proof-dir DIR] [--trusted]
  proof_change.py self-test
"""

from __future__ import annotations

import argparse
import fnmatch
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

SCRIPT_ROOT = Path(__file__).resolve().parent.parent
ROOT = Path(os.environ.get("AGENT_DESKTOP_PROOF_REPO", SCRIPT_ROOT)).resolve()
MANIFEST = Path(
    os.environ.get("AGENT_DESKTOP_PROOF_MANIFEST", ROOT / "proofs" / "legs.json")
).resolve()
PLATFORM_NAMES = {"darwin": "macos", "linux": "linux", "windows": "windows"}


def load_manifest():
    with open(MANIFEST, encoding="utf-8") as fh:
        data = json.load(fh)
    if data.get("schema") != 1:
        raise SystemExit("proofs/legs.json: unsupported schema")
    legs = data.get("legs")
    if not isinstance(legs, list) or not legs:
        raise SystemExit("proofs/legs.json: legs must be a non-empty list")
    ids = set()
    for leg in legs:
        for key in ("id", "platform", "command", "expect", "maps"):
            if key not in leg:
                raise SystemExit(f"proofs/legs.json: leg {leg.get('id', '?')} has no {key}")
        if leg["id"] in ids:
            raise SystemExit(f"proofs/legs.json: duplicate leg {leg['id']}")
        ids.add(leg["id"])
        if leg["platform"] not in PLATFORM_NAMES.values():
            raise SystemExit(f"proofs/legs.json: {leg['id']} names unknown platform {leg['platform']}")
        for side in ("base", "head"):
            if leg["expect"].get(side) not in ("same", "pass", "fail"):
                raise SystemExit(f"proofs/legs.json: {leg['id']} has no valid {side} expectation")
    return legs


def leg_by_id(legs, leg_id):
    for leg in legs:
        if leg["id"] == leg_id:
            return leg
    raise SystemExit(f"unknown proof leg: {leg_id}")


def host_platform():
    return PLATFORM_NAMES.get(platform.system().lower(), platform.system().lower())


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def git(ref, cwd=ROOT):
    return subprocess.run(
        ["git", *ref], cwd=cwd, capture_output=True, text=True, check=True
    ).stdout.strip()


def add_worktree(ref, path):
    subprocess.run(
        ["git", "worktree", "add", "--detach", str(path), ref],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )


def remove_worktree(path):
    subprocess.run(
        ["git", "worktree", "remove", "--force", str(path)],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if path.exists():
        shutil.rmtree(path, ignore_errors=True)
    subprocess.run(["git", "worktree", "prune"], cwd=ROOT, capture_output=True, text=True)


def side_status(exit_code):
    if exit_code == 0:
        return "pass"
    if exit_code in (2, 126, 127):
        return "blocked"
    return "fail"


def expected_status(expectation):
    return {"same": "pass", "pass": "pass", "fail": "fail"}[expectation]


def copy_reports(suite, destination, pattern, leg_dir):
    copied = []
    if not pattern or not suite.is_dir():
        return copied
    destination.mkdir(parents=True, exist_ok=True)
    for source in sorted(suite.glob(pattern)):
        if not source.is_file() or source.stat().st_size > 10 * 1024 * 1024:
            continue
        relative = source.relative_to(suite)
        target = destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
        copied.append({"path": str(target.relative_to(leg_dir)), "sha256": sha256(target)})
    return copied


def run_side(leg, worktree, leg_dir, side):
    side_dir = leg_dir / side
    side_dir.mkdir(parents=True, exist_ok=False)
    suite = side_dir / "suite"
    env = dict(os.environ)
    env.update(leg.get("env", {}))
    env["AGENT_DESKTOP_PROOF_DIR"] = str(side_dir)
    env["AGENT_DESKTOP_E2E_SUITE"] = str(suite)
    started = time.monotonic()
    timed_out = False
    try:
        completed = subprocess.run(
            leg["command"],
            cwd=worktree,
            env=env,
            capture_output=True,
            text=True,
            timeout=leg.get("timeout_s", 1800),
        )
        exit_code = completed.returncode
        stdout, stderr = completed.stdout, completed.stderr
    except subprocess.TimeoutExpired as error:
        timed_out = True
        exit_code = 124
        stdout = error.stdout or ""
        stderr = error.stderr or ""
        if isinstance(stdout, bytes):
            stdout = stdout.decode("utf-8", "replace")
        if isinstance(stderr, bytes):
            stderr = stderr.decode("utf-8", "replace")
    except OSError as error:
        exit_code = 127
        stdout = ""
        stderr = f"{type(error).__name__}: {error}\n"
    duration_ms = int((time.monotonic() - started) * 1000)
    (side_dir / "stdout.txt").write_text(stdout, encoding="utf-8")
    (side_dir / "stderr.txt").write_text(stderr, encoding="utf-8")
    reports = copy_reports(suite, side_dir / "reports", leg.get("report_glob"), leg_dir)
    return {
        "status": "timeout" if timed_out else side_status(exit_code),
        "exit_code": exit_code,
        "duration_ms": duration_ms,
        "stdout": f"{side}/stdout.txt",
        "stderr": f"{side}/stderr.txt",
        "stdout_sha256": sha256(side_dir / "stdout.txt"),
        "stderr_sha256": sha256(side_dir / "stderr.txt"),
        "reports": reports,
    }


def validate_summary(summary, leg, base_commit, head_commit, trusted):
    errors = []
    if summary.get("schema") != 1:
        errors.append("summary schema is not 1")
    if summary.get("leg") != leg["id"]:
        errors.append(f"summary names leg {summary.get('leg')!r}, want {leg['id']!r}")
    if summary.get("base_commit") != base_commit:
        errors.append("summary base commit is stale")
    if summary.get("head_commit") != head_commit:
        errors.append("summary head commit is stale")
    expect = summary.get("expect") or {}
    for side in ("base", "head"):
        if expect.get(side) not in ("same", "pass", "fail"):
            errors.append(f"summary has no valid {side} expectation")
    if trusted and not summary.get("trusted"):
        errors.append("summary is not from a trusted runner")
    runs = summary.get("runs") or {}
    for side in ("base", "head"):
        run = runs.get(side) or {}
        want = expected_status(expect.get(side, "same"))
        got = run.get("status")
        if got != want:
            errors.append(f"{side} run is {got!r}, want {want!r}")
        if got in ("blocked", "timeout"):
            errors.append(f"{side} run did not complete: {got}")
        proof_dir = summary.get("proof_dir", "")
        for name, digest in (("stdout", "stdout_sha256"), ("stderr", "stderr_sha256")):
            relative = run.get(name)
            if not relative:
                errors.append(f"{side} run has no {name} file")
                continue
            path = Path(proof_dir) / relative
            if not path.is_file():
                errors.append(f"{side} {name} file is missing: {relative}")
            elif sha256(path) != run.get(digest):
                errors.append(f"{side} {name} hash changed: {relative}")
        for report in run.get("reports") or []:
            path = summary.get("proof_dir", "")
            if path:
                report_path = Path(path) / report["path"]
                if not report_path.is_file():
                    errors.append(f"{side} report is missing: {report['path']}")
                elif sha256(report_path) != report["sha256"]:
                    errors.append(f"{side} report hash changed: {report['path']}")
    return errors


def check_expected(summary):
    errors = []
    for side in ("base", "head"):
        run = summary["runs"][side]
        want = expected_status(summary["expect"][side])
        if run["status"] != want:
            errors.append(f"{side} is {run['status']}, want {want}")
    return errors


def expected_for_commit(subject, leg):
    kind = subject.split(":", 1)[0].strip().lower()
    if kind in ("fix", "feat"):
        return {"base": "fail", "head": "pass"}
    if kind in ("refactor", "perf"):
        return {"base": "same", "head": "same"}
    return dict(leg["expect"])


def run_command(args):
    legs = load_manifest()
    leg = leg_by_id(legs, args.leg)
    if leg["platform"] != host_platform():
        raise SystemExit(f"{leg['id']} runs on {leg['platform']}, this host is {host_platform()}")
    trusted = os.environ.get("AGENT_DESKTOP_PROOF_TRUSTED") == "1"
    if args.trusted and not trusted:
        raise SystemExit("--trusted requires AGENT_DESKTOP_PROOF_TRUSTED=1")
    base_commit = git(["rev-parse", args.base])
    head_commit = git(["rev-parse", args.head])
    expect = {
        "base": args.base_expect or leg["expect"]["base"],
        "head": args.head_expect or leg["expect"]["head"],
    }
    proof_dir = Path(args.proof_dir).resolve()
    leg_dir = proof_dir / leg["id"]
    if leg_dir.exists():
        shutil.rmtree(leg_dir)
    leg_dir.mkdir(parents=True)
    worktrees = Path(tempfile.mkdtemp(prefix="agent-desktop-proof-"))
    started = datetime.now(timezone.utc).isoformat()
    summary = {
        "schema": 1,
        "leg": leg["id"],
        "platform": leg["platform"],
        "base_ref": args.base,
        "head_ref": args.head,
        "base_commit": base_commit,
        "head_commit": head_commit,
        "expect": expect,
        "trusted": trusted,
        "started_at": started,
        "proof_dir": str(leg_dir),
        "runs": {},
    }
    try:
        for side, ref in (("base", args.base), ("head", args.head)):
            worktree = worktrees / side
            add_worktree(ref, worktree)
            print(f"{leg['id']}: {side} {ref}", flush=True)
            summary["runs"][side] = run_side(leg, worktree, leg_dir, side)
    finally:
        for side in ("base", "head"):
            remove_worktree(worktrees / side)
        shutil.rmtree(worktrees, ignore_errors=True)
    summary["duration_ms"] = sum(
        summary["runs"][side]["duration_ms"] for side in ("base", "head")
    )
    with open(leg_dir / "summary.json", "w", encoding="utf-8") as fh:
        json.dump(summary, fh, indent=2, sort_keys=True)
        fh.write("\n")
    errors = check_expected(summary)
    if errors:
        for error in errors:
            print(f"{leg['id']}: {error}", file=sys.stderr)
        print(f"proof failed: {leg_dir}", file=sys.stderr)
        return 1
    print(f"proof passed: {leg_dir}")
    return 0


def changed_files(base, head):
    output = git(["diff", "--name-only", f"{base}...{head}"])
    return [line for line in output.splitlines() if line]


def base_has_gate(base):
    result = subprocess.run(
        ["git", "cat-file", "-e", f"{base}:scripts/proof_change.py"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    return result.returncode == 0


def harness_changed(files):
    prefixes = (
        "tests/e2e/",
        "tests/e2e-linux/",
        "tests/e2e-windows/",
        "tests/fixture-app/",
        "tests/fixture-app-windows/",
        "tests/real-apps/",
        "proofs/",
        "scripts/proof_change.py",
        ".github/workflows/proof-",
    )
    return [path for path in files if path.startswith(prefixes)]


def mapped_legs(legs, files, platform_name=None):
    required = []
    for leg in legs:
        if platform_name and leg["platform"] != platform_name:
            continue
        if any(fnmatch.fnmatch(path, pattern) for path in files for pattern in leg["maps"]):
            required.append(leg)
    return required


def required_command(args):
    legs = mapped_legs(load_manifest(), changed_files(args.base, args.head), args.platform)
    for leg in legs:
        print(leg["id"])
    return 0


def check_command(args):
    legs = load_manifest()
    base_commit = git(["rev-parse", args.base])
    head_commit = git(["rev-parse", args.head])
    subject = args.subject or git(["log", "-1", "--format=%s", head_commit])
    files = changed_files(args.base, args.head)
    required = mapped_legs(legs, files, args.platform)
    if not required:
        print("no mapped proof required")
        return 0
    errors = []
    changed_harness = harness_changed(files)
    if args.trusted and changed_harness and base_has_gate(args.base):
        errors.append(
            "trusted proof cannot cover a mapped change that also edits the harness, fixture, oracle or gate: "
            + ", ".join(changed_harness)
        )
    proof_dir = Path(args.proof_dir).resolve()
    for leg in required:
        summary_path = proof_dir / leg["id"] / "summary.json"
        if not summary_path.is_file():
            errors.append(f"{leg['id']}: missing {summary_path}")
            continue
        with open(summary_path, encoding="utf-8") as fh:
            summary = json.load(fh)
        want = expected_for_commit(subject, leg)
        if summary.get("expect") != want:
            errors.append(
                f"{leg['id']}: summary expects {summary.get('expect')}, commit {subject!r} requires {want}"
            )
        for error in validate_summary(
            summary, leg, base_commit, head_commit, args.trusted
        ):
            errors.append(f"{leg['id']}: {error}")
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        print(f"proof check failed: {len(errors)} finding(s)", file=sys.stderr)
        return 1
    print(f"proof check passed: {len(required)} leg(s)")
    return 0


def self_test():
    global MANIFEST
    leg = {
        "id": "self.test",
        "platform": host_platform(),
        "expect": {"base": "same", "head": "same"},
        "maps": ["crates/core/src/**"],
        "command": [sys.executable, "-c", "print('ok')"],
        "timeout_s": 30,
    }
    base = "a" * 40
    head = "b" * 40
    proof_dir = Path(tempfile.mkdtemp(prefix="proof-selftest-"))
    try:
        leg_dir = proof_dir / leg["id"]
        for side in ("base", "head"):
            side_dir = leg_dir / side
            side_dir.mkdir(parents=True)
            (side_dir / "stdout.txt").write_text("ok\n", encoding="utf-8")
            (side_dir / "stderr.txt").write_text("", encoding="utf-8")
        summary = {
            "schema": 1,
            "leg": leg["id"],
            "base_commit": base,
            "head_commit": head,
            "expect": leg["expect"],
            "trusted": True,
            "proof_dir": str(leg_dir),
            "runs": {
                "base": {
                    "status": "pass",
                    "stdout": "base/stdout.txt",
                    "stderr": "base/stderr.txt",
                    "stdout_sha256": sha256(leg_dir / "base" / "stdout.txt"),
                    "stderr_sha256": sha256(leg_dir / "base" / "stderr.txt"),
                    "reports": [],
                },
                "head": {
                    "status": "pass",
                    "stdout": "head/stdout.txt",
                    "stderr": "head/stderr.txt",
                    "stdout_sha256": sha256(leg_dir / "head" / "stdout.txt"),
                    "stderr_sha256": sha256(leg_dir / "head" / "stderr.txt"),
                    "reports": [],
                },
            },
        }
        if validate_summary(summary, leg, base, head, True):
            raise SystemExit("self-test: a clean summary was rejected")

        def rejected(label, mutate):
            candidate = json.loads(json.dumps(summary))
            mutate(candidate)
            if not validate_summary(candidate, leg, base, head, True):
                raise SystemExit(f"self-test: {label} was accepted")

        rejected("stale base", lambda item: item.update(base_commit="c" * 40))
        rejected("stale head", lambda item: item.update(head_commit="c" * 40))
        rejected("untrusted", lambda item: item.update(trusted=False))
        rejected("base fail", lambda item: item["runs"]["base"].update(status="fail"))
        rejected("head blocked", lambda item: item["runs"]["head"].update(status="blocked"))
        rejected("missing stdout", lambda item: item["runs"]["head"].pop("stdout"))
        rejected(
            "missing report",
            lambda item: item["runs"]["head"]["reports"].append(
                {"path": "head/reports/missing.json", "sha256": "0" * 64}
            ),
        )
        if mapped_legs([leg], ["crates/core/src/lib.rs"]) != [leg]:
            raise SystemExit("self-test: map did not select the leg")
        if mapped_legs([leg], ["docs/readme.md"]):
            raise SystemExit("self-test: map selected an unrelated path")
        if expected_for_commit("fix: repair it", leg) != {"base": "fail", "head": "pass"}:
            raise SystemExit("self-test: a fix does not require base failure")
        if expected_for_commit("refactor: move it", leg) != {"base": "same", "head": "same"}:
            raise SystemExit("self-test: a refactor does not require identical passes")
        if not harness_changed(["tests/e2e/run.sh", "proofs/legs.json"]):
            raise SystemExit("self-test: a harness path was not recognized")
        if harness_changed(["crates/core/src/lib.rs"]):
            raise SystemExit("self-test: a production path was treated as harness")
        saved_manifest = MANIFEST
        run_manifest = proof_dir / "legs.self.json"
        with open(run_manifest, "w", encoding="utf-8") as fh:
            json.dump(
                {
                    "schema": 1,
                    "legs": [
                        {
                            "id": "self.run",
                            "platform": host_platform(),
                            "command": [sys.executable, "-c", "print('ok')"],
                            "expect": {"base": "same", "head": "same"},
                            "maps": [],
                            "timeout_s": 30,
                        }
                    ],
                },
                fh,
            )
        MANIFEST = run_manifest
        args = argparse.Namespace(
            leg="self.run",
            base="HEAD",
            head="HEAD",
            proof_dir=str(proof_dir / "run"),
            trusted=False,
            base_expect=None,
            head_expect=None,
        )
        try:
            if run_command(args) != 0:
                raise SystemExit("self-test: a clean run did not pass")
            summary_path = proof_dir / "run" / "self.run" / "summary.json"
            with open(summary_path, encoding="utf-8") as fh:
                run_summary = json.load(fh)
            if validate_summary(
                run_summary,
                load_manifest()[0],
                git(["rev-parse", "HEAD"]),
                git(["rev-parse", "HEAD"]),
                False,
            ):
                raise SystemExit("self-test: a clean run summary was rejected")
        finally:
            MANIFEST = saved_manifest
        print("proof change self-test passed")
        return 0
    finally:
        shutil.rmtree(proof_dir, ignore_errors=True)


def list_command(_args):
    for leg in load_manifest():
        print(f"{leg['id']}\t{leg['platform']}\t{leg['expect']['base']}->{leg['expect']['head']}")
    return 0


def main():
    parser = argparse.ArgumentParser(prog="proof_change.py")
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("list")
    run = sub.add_parser("run")
    run.add_argument("--leg", required=True)
    run.add_argument("--base", required=True)
    run.add_argument("--head", default="HEAD")
    run.add_argument("--proof-dir", default="proof")
    run.add_argument("--trusted", action="store_true")
    run.add_argument("--base-expect", choices=("same", "pass", "fail"))
    run.add_argument("--head-expect", choices=("same", "pass", "fail"))
    check = sub.add_parser("check")
    check.add_argument("--base", required=True)
    check.add_argument("--head", default="HEAD")
    check.add_argument("--proof-dir", default="proof")
    check.add_argument("--platform", choices=sorted(set(PLATFORM_NAMES.values())))
    check.add_argument("--trusted", action="store_true")
    check.add_argument("--subject", help="declared change subject, such as the PR title")
    required = sub.add_parser("required")
    required.add_argument("--base", required=True)
    required.add_argument("--head", default="HEAD")
    required.add_argument("--platform", choices=sorted(set(PLATFORM_NAMES.values())))
    sub.add_parser("self-test")
    args = parser.parse_args()
    if args.action == "list":
        return list_command(args)
    if args.action == "run":
        return run_command(args)
    if args.action == "check":
        return check_command(args)
    if args.action == "required":
        return required_command(args)
    if args.action == "self-test":
        return self_test()
    return 2


if __name__ == "__main__":
    sys.exit(main())
