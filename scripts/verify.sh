#!/usr/bin/env bash
set -euo pipefail

cd "$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

usage() {
    cat <<'EOF'
Usage: scripts/verify.sh [mode]

Modes:
  quick        fmt, source rules, architecture, clippy and library tests (default)
  full         quick, then every test target for the host packages
  test NAME    one test by name across the host packages
  Also accepted with a leading `--`: --quick, --full, --test NAME.
  cross        core cross-compile checks and the dependency-isolation check
  e2e          macOS end-to-end harness (macOS hosts only)
  perf         macOS performance A/B against the merge base (macOS hosts only)

The host package set is selected here, so no caller has to remember that the
platform adapters only compile on their own OS.
EOF
}

resolve_python() {
    local candidate
    for candidate in python3 python py; do
        if command -v "$candidate" >/dev/null 2>&1 &&
            "$candidate" -I -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 8) else 1)' \
                >/dev/null 2>&1; then
            printf '%s\n' "$candidate"
            return 0
        fi
    done
    printf 'verify: no working Python 3.8+ interpreter on PATH (tried python3, python, py)\n' >&2
    return 1
}

case "$(uname -s)" in
    Darwin*) HOST_PACKAGES=(-p agent-desktop-core -p agent-desktop-macos -p agent-desktop -p agent-desktop-ffi) ;;
    MINGW* | MSYS* | CYGWIN* | Windows_NT) HOST_PACKAGES=(-p agent-desktop-core -p agent-desktop-windows -p agent-desktop -p agent-desktop-ffi) ;;
    Linux*) HOST_PACKAGES=(-p agent-desktop-core -p agent-desktop-linux -p agent-desktop -p agent-desktop-ffi) ;;
    *)
        printf 'verify: unrecognised host, scoping to the platform-neutral crates\n' >&2
        HOST_PACKAGES=(-p agent-desktop-core -p agent-desktop -p agent-desktop-ffi)
        ;;
esac

run() {
    printf '\n▶ %s\n' "$1"
    shift
    "$@"
}

quick() {
    local python
    python="$(resolve_python)"
    run "Rust source rules" "$python" -I scripts/check_rust_source.py
    run "Architecture boundaries" "$python" -I scripts/check_architecture.py "$PWD"
    run "Policy lane separation" "$python" -I scripts/check_policy_separation.py "$PWD"
    run "No application names in runtime source" scripts/check-no-app-names.sh
    run "CI workflow and cache hygiene" "$python" -I scripts/check_ci_hygiene.py
    run "cargo fmt --all -- --check" cargo fmt --all -- --check
    run "cargo clippy ${HOST_PACKAGES[*]} --all-targets" cargo clippy "${HOST_PACKAGES[@]}" --all-targets -- -D warnings
    run "cargo test --lib" scripts/cargo-test-isolated-home.sh test "${HOST_PACKAGES[@]}" --lib
}

mode="${1:-quick}"
case "$mode" in
    quick | --quick)
        quick
        ;;
    full | --full)
        quick
        run "every host test target" scripts/cargo-test-isolated-home.sh test "${HOST_PACKAGES[@]}"
        ;;
    test | --test)
        if [ "$#" -lt 2 ]; then
            usage >&2
            exit 2
        fi
        shift
        run "cargo test $*" scripts/cargo-test-isolated-home.sh test "${HOST_PACKAGES[@]}" "$@"
        ;;
    cross)
        run "core cross-compiles to Windows" cargo check -p agent-desktop-core --all-targets --target x86_64-pc-windows-msvc
        run "core cross-compiles to Linux" cargo check -p agent-desktop-core --all-targets --target x86_64-unknown-linux-gnu
        tree_output="$(cargo tree -p agent-desktop-core)"
        set +e
        printf '%s\n' "$tree_output" | grep -E 'agent-desktop-(macos|windows|linux)' >/dev/null
        grep_status=$?
        set -e
        if [ "$grep_status" -eq 0 ]; then
            printf 'verify: core depends on a platform crate\n' >&2
            exit 1
        elif [ "$grep_status" -ne 1 ]; then
            printf 'verify: failed to inspect cargo tree output (grep exit %s)\n' "$grep_status" >&2
            exit 1
        fi
        printf 'verify: core isolation holds\n'
        ;;
    e2e | perf)
        if [ "$(uname -s)" != "Darwin" ]; then
            printf 'verify: %s mode runs on macOS only\n' "$mode" >&2
            exit 2
        fi
        if [ "$mode" = "e2e" ]; then
            run "macOS end-to-end" env AGENT_DESKTOP_E2E_EXCLUSIVE=1 bash tests/e2e/run.sh
        else
            run "performance A/B" bash benchmarks/perf-baseline-compare.sh
        fi
        ;;
    -h | --help | help)
        usage
        exit 0
        ;;
    *)
        usage >&2
        exit 2
        ;;
esac

printf '\n✓ verify: %s passed\n' "$mode"
