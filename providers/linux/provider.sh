#!/bin/sh
set -eu

json_str() {
  printf '%s' "$1" | LC_ALL=C awk '
    BEGIN { RS = "\001" }
    {
      out = ""
      n = length($0)
      for (i = 1; i <= n; i++) {
        c = substr($0, i, 1)
        if (c == "\\" || c == "\"") out = out "\\" c
        else if (c == "\t") out = out "\\t"
        else if (c == "\r") out = out "\\r"
        else if (c == "\n") out = out "\\n"
        else if (c !~ /[[:cntrl:]]/) out = out c
      }
      printf "%s", out
    }
  '
}

# emit_ok state message [next] [data-json]
emit_ok() {
  printf '{"ok":true,"state":"%s","message":"%s"' "$1" "$(json_str "$2")"
  if [ -n "${3:-}" ]; then
    printf ',"next":"%s"' "$(json_str "$3")"
  fi
  if [ -n "${4:-}" ]; then
    printf ',"data":%s' "$4"
  fi
  printf '}\n'
}

# emit_fail code message suggestion [unchanged]; "unchanged" tells agent-desktop that nothing was altered.
emit_fail() {
  printf '{"ok":false,"code":"%s","message":"%s","suggestion":"%s"' "$1" "$(json_str "$2")" "$(json_str "$3")"
  if [ "${4:-}" = unchanged ]; then
    printf ',"data":{"changed":false}'
  fi
  printf '}\n'
}

AD_SANDBOX_DIR=${AD_SANDBOX_DIR:-}
AD_PROVIDER_DIR=${AD_PROVIDER_DIR:-}
AD_BINARY=${AD_BINARY:-}
SCRIPT_PATH=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
SCRIPT_DIR=$(dirname "$SCRIPT_PATH")
# shellcheck source=session.sh
. "$SCRIPT_DIR/session.sh"
COMMON_PROGRAMS="dbus-daemon dbus-update-activation-environment at-spi-bus-launcher timeout gdbus setsid grep find flock"
X11_PROGRAMS="Xvfb xauth od $WINDOW_MANAGER xdpyinfo xprop"
WAYLAND_PROGRAMS="$WAYLAND_COMPOSITOR wayland-info"
EXEC_PROGRAMS="timeout gdbus setsid grep flock"
SANDBOX_SETTINGS_KEYS="display size"
DEFAULT_SIZE=1280x800
SBX=$AD_SANDBOX_DIR
RT=
verb=${1:-}
if [ "$#" -gt 0 ]; then shift; fi

valid_name() {
  case $1 in
    ''|.|..|*/*) return 1 ;;
    *) return 0 ;;
  esac
}

fallback_runtime_base() {
  printf '/tmp/ad-%s\n' "$(id -u)"
}

require_sandbox_environment() {
  if [ -z "$AD_SANDBOX_DIR" ]; then
    emit_fail INVALID_ARGS "agent-desktop did not pass the sandbox directory this script needs." "Run an agent-desktop sandbox command instead of calling the provider directly." unchanged
    exit 1
  fi
}

runtime_dir_is_ours() {
  case $1 in
    "$SBX/rt") return 0 ;;
    "$(fallback_runtime_base)"/rt.[A-Za-z0-9]*) ;;
    *) return 1 ;;
  esac
  case ${1#/tmp/} in
    */*/*|*..*) return 1 ;;
  esac
}

load_runtime_dir() {
  RT=$(cat "$SBX/runtime_dir" 2>/dev/null || true)
  if [ -n "$RT" ] && ! runtime_dir_is_ours "$RT"; then RT=; fi
}

program_missing() {
  case $1 in
    at-spi-bus-launcher) ! find_a11y_launcher >/dev/null 2>&1 ;;
    grep) ! command -v grep >/dev/null 2>&1 || ! printf 'A=1\0B=2\0' | grep -qzxF 'B=2' 2>/dev/null ;;
    *) ! command -v "$1" >/dev/null 2>&1 ;;
  esac
}

# missing_programs <program list>
missing_programs() {
  missing=
  for program in $1; do
    if program_missing "$program"; then missing="$missing${missing:+ }$program"; fi
  done
  printf '%s\n' "$missing"
}

# host_ready <x11|wayland>: answers unavailable or missing and returns 1, or returns 0 when this host can run that display.
host_ready() {
  if [ "$(uname -s 2>/dev/null || true)" != Linux ]; then
    emit_ok unavailable "The Linux sandbox provider needs a Linux host."
    return 1
  fi
  case $1 in
    wayland) required="$COMMON_PROGRAMS $WAYLAND_PROGRAMS" ;;
    *) required="$COMMON_PROGRAMS $X11_PROGRAMS" ;;
  esac
  absent=$(missing_programs "$required" | sed 's/\bgrep\b/grep (GNU grep with -z)/')
  if [ -n "$absent" ]; then
    emit_ok missing "The Linux sandbox provider needs these programs, which are not installed: $absent." "Install them with your system package manager, then run agent-desktop sandbox install linux."
    return 1
  fi
}

do_check() {
  if [ -n "${AD_SET_DISPLAY:-}" ]; then
    if host_ready "$AD_SET_DISPLAY"; then emit_ok ready "The Linux sandbox provider is ready for display $AD_SET_DISPLAY."; fi
    return 0
  fi
  host_ready x11 || return 0
  absent_wayland=$(missing_programs "$COMMON_PROGRAMS $WAYLAND_PROGRAMS")
  if [ -z "$absent_wayland" ]; then
    emit_ok ready "The Linux sandbox provider is ready for display x11 and display wayland."
  else
    emit_ok ready "The Linux sandbox provider is ready for display x11. Display wayland needs: $absent_wayland."
  fi
}

# Starts the window manager once on a throwaway display, as a sandbox start does, and stops both again. Prints
# nothing and returns 0 when the window manager became ready; otherwise prints why and returns 1.
probe_window_manager() {
  probe_dir=$(mktemp -d "${TMPDIR:-/tmp}/ad-probe.XXXXXX") || { printf 'no scratch directory could be made\n'; return 1; }
  chmod 700 "$probe_dir"
  : > "$probe_dir/displayfd"
  Xvfb -displayfd 3 -screen 0 640x480x24 -nolisten tcp 3> "$probe_dir/displayfd" > "$probe_dir/xvfb.log" 2>&1 &
  probe_xvfb=$!
  probe_display=
  probe_ticks=50
  while [ -z "$probe_display" ] && [ "$probe_ticks" -gt 0 ] && kill -0 "$probe_xvfb" 2>/dev/null; do
    { read -r probe_display < "$probe_dir/displayfd"; } 2>/dev/null || probe_display=
    [ -n "$probe_display" ] || sleep 0.1
    probe_ticks=$((probe_ticks - 1))
  done
  probe_failure=
  if [ -z "$probe_display" ]; then
    probe_failure="Xvfb did not report a display: $(head -n 1 "$probe_dir/xvfb.log" 2>/dev/null)"
  else
    (
      unset WAYLAND_DISPLAY XAUTHORITY DBUS_SESSION_BUS_ADDRESS
      export DISPLAY=":$probe_display" HOME="$probe_dir" XDG_RUNTIME_DIR="$probe_dir"
      exec "$WINDOW_MANAGER"
    ) > "$probe_dir/wm.log" 2>&1 &
    probe_wm=$!
    probe_ticks=50
    probe_failure="$WINDOW_MANAGER did not become ready within 5 seconds"
    while [ "$probe_ticks" -gt 0 ]; do
      if ! kill -0 "$probe_wm" 2>/dev/null; then
        probe_failure="$WINDOW_MANAGER stopped while starting: $(head -n 2 "$probe_dir/wm.log" 2>/dev/null | tr '\n' ' ')"
        break
      fi
      if DISPLAY=":$probe_display" timeout -k 1 2 xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q 'window id'; then
        probe_failure=
        break
      fi
      sleep 0.1
      probe_ticks=$((probe_ticks - 1))
    done
    kill "$probe_wm" 2>/dev/null || true
    wait "$probe_wm" 2>/dev/null || true
  fi
  kill "$probe_xvfb" 2>/dev/null || true
  wait "$probe_xvfb" 2>/dev/null || true
  rm -rf "$probe_dir"
  [ -z "$probe_failure" ] || { printf '%s\n' "$probe_failure"; return 1; }
}

do_install() {
  host_ready x11 || return 0
  if ! probe_result=$(probe_window_manager); then
    emit_ok missing "The window manager $WINDOW_MANAGER is on PATH but cannot start in a test display: $probe_result." "Fix $WINDOW_MANAGER (its libraries and default configuration), then run agent-desktop sandbox install linux."
    return 0
  fi
  emit_ok ready "The Linux sandbox provider is ready."
}

reject_unknown_settings() {
  for setting_name in $(env | sed -n 's/^AD_SET_\([A-Z0-9_]*\)=.*/\1/p' | tr '[:upper:]' '[:lower:]'); do
    case " $1 " in
      *" $setting_name "*) ;;
      *)
        emit_fail INVALID_ARGS "Unknown setting $setting_name." "Pass --set with one of these keys: $1." unchanged
        return 1
        ;;
    esac
  done
}

valid_size() {
  case $1 in
    *x*)
      size_width=${1%x*}
      size_height=${1#*x}
      case $size_width$size_height in ''|*[!0-9]*) return 1 ;; esac
      [ "$size_width" -ge 200 ] && [ "$size_width" -le 8192 ] && [ "$size_height" -ge 200 ] && [ "$size_height" -le 8192 ]
      ;;
    *) return 1 ;;
  esac
}

# Prints the runtime directory for a sandbox: inside its own directory when that path is short enough for the bus
# socket limits (probes P12-20, P12-21), otherwise a short private directory under /tmp.
choose_runtime_dir() {
  preferred=$SBX/rt
  if [ "$(byte_length "$preferred")" -le "$RUNTIME_PATH_LIMIT" ]; then
    printf '%s\n' "$preferred"
    return 0
  fi
  fallback_base=$(fallback_runtime_base)
  mkdir -m 700 "$fallback_base" 2>/dev/null || true
  [ ! -L "$fallback_base" ] && [ -d "$fallback_base" ] && [ "$(stat -c %u "$fallback_base")" = "$(id -u)" ] || return 1
  chmod 700 "$fallback_base" || return 1
  [ "$(stat -c %a "$fallback_base")" = 700 ] || return 1
  mktemp -d "$fallback_base/rt.XXXXXX"
}

do_create() {
  name=$1
  reject_unknown_settings "$SANDBOX_SETTINGS_KEYS" || return 1
  display=${AD_SET_DISPLAY-x11}
  size=${AD_SET_SIZE-$DEFAULT_SIZE}
  case $display in
    x11|wayland) ;;
    *)
      emit_fail INVALID_ARGS "The display setting is x11 or wayland; \"$display\" is not a display this provider knows." "Run agent-desktop sandbox create $name --provider linux --set display=x11." unchanged
      return 1
      ;;
  esac
  if ! valid_size "$size"; then
    emit_fail INVALID_ARGS "The size setting is WIDTHxHEIGHT with both between 200 and 8192; \"$size\" is not." "Run agent-desktop sandbox create $name --provider linux --set size=1280x800." unchanged
    return 1
  fi
  if [ -e "$SBX/settings" ]; then
    emit_fail ACTION_FAILED "Sandbox $name already has provider data." "Run agent-desktop sandbox status $name." unchanged
    return 1
  fi
  host_ready "$display" || return 0
  if ! runtime=$(choose_runtime_dir); then
    emit_fail ACTION_FAILED "A private runtime directory for sandbox $name could not be made." "Make /tmp writable for this user and make $(fallback_runtime_base) a directory that this user owns, or remove it, then run agent-desktop sandbox create $name again." unchanged
    return 1
  fi
  if ! printf '%s\n' "$runtime" > "$SBX/runtime_dir" || ! printf 'display=%s\nsize=%s\n' "$display" "$size" > "$SBX/settings"; then
    rm -f "$SBX/runtime_dir" "$SBX/settings"
    if [ "$runtime" != "$SBX/rt" ]; then rmdir "$runtime" 2>/dev/null || true; fi
    emit_fail ACTION_FAILED "The settings of sandbox $name could not be saved." "Run agent-desktop sandbox rm $name, then create it again."
    return 1
  fi
  emit_ok stopped "Sandbox $name is created with display $display at size $size." "agent-desktop sandbox start $name" \
    "{\"display\":\"$(json_str "$display")\",\"size\":\"$(json_str "$size")\"}"
}

prepare_runtime_dir() {
  umask 077
  mkdir -p "$RT" || return 1
  chmod 700 "$RT" || return 1
  [ "$(stat -c %u "$RT")" = "$(id -u)" ] && [ "$(stat -c %a "$RT")" = 700 ] || return 1
  clear_runtime_dir || return 1
  mkdir -p "$SBX/logs" "$SBX/agent-desktop-home" && chmod 700 "$SBX/agent-desktop-home"
}

wait_for_leader_record() {
  record_ticks=50
  while [ "$record_ticks" -gt 0 ]; do
    leader_alive && return 0
    sleep 0.1
    record_ticks=$((record_ticks - 1))
  done
  return 1
}

report_phase() {
  case $PHASE in
    running) emit_ok running "Sandbox $1 is running." ;;
    working) emit_ok working "Sandbox $1 is not ready yet: $REASON." "agent-desktop sandbox status $1" ;;
    broken) emit_ok broken "Sandbox $1 is broken: $REASON. The logs are in $SBX/logs." "agent-desktop sandbox stop $1" "{\"logs\":\"$(json_str "$SBX/logs")\"}" ;;
    *) emit_ok stopped "Sandbox $1 is stopped." "agent-desktop sandbox start $1" ;;
  esac
}

do_start() {
  name=$1
  reject_unknown_settings "window" || return 1
  case ${AD_SET_WINDOW-off} in
    off|on) ;;
    *)
      emit_fail INVALID_ARGS "The window setting is on or off." "Run agent-desktop sandbox start $name." unchanged
      return 1
      ;;
  esac
  if [ ! -f "$SBX/settings" ] || [ -z "$RT" ]; then
    emit_fail ACTION_FAILED "Sandbox $name has no Linux session settings." "Run agent-desktop sandbox rm $name, then create it again." unchanged
    return 1
  fi
  host_ready "$(read_setting display)" || return 0
  if [ "${AD_SET_WINDOW-off}" = on ]; then
    if [ "$(read_setting display)" != wayland ]; then
      emit_fail INVALID_ARGS "A window for sandbox $name needs a nested compositor, and the sandbox has display $(read_setting display)." "Create the sandbox with --set display=wayland, or start it without --window." unchanged
      return 1
    fi
    if [ -z "${AD_HOST_WAYLAND_DISPLAY:-}${AD_HOST_DISPLAY:-}" ]; then
      emit_fail INVALID_ARGS "A window for sandbox $name needs a host display to nest in, and the caller has neither WAYLAND_DISPLAY nor DISPLAY." "Run agent-desktop sandbox start $name from a desktop session, or without --window." unchanged
      return 1
    fi
  fi
  compute_phase
  case $PHASE in
    running|working) report_phase "$name"; return 0 ;;
    broken)
      emit_fail ACTION_FAILED "Sandbox $name is broken: $REASON. The logs are in $SBX/logs." "Run agent-desktop sandbox stop $name, then start it again." unchanged
      return 1
      ;;
  esac
  if ! prepare_runtime_dir; then
    emit_fail ACTION_FAILED "The private runtime directory $RT could not be prepared." "Run agent-desktop sandbox stop $name, then start it again."
    return 1
  fi
  rm -f "$SBX/failure" "$SBX/unhealthy_since" "$SBX/launched"
  XDG_RUNTIME_DIR=$RT setsid sh "$SCRIPT_PATH" __leader >> "$SBX/logs/leader.log" 2>&1 < /dev/null 9>&- &
  if ! wait_for_leader_record; then
    sweep_session || true
    emit_fail ACTION_FAILED "The session leader for sandbox $name did not start; see $SBX/logs/leader.log." "Run agent-desktop sandbox stop $name."
    return 1
  fi
  emit_ok working "Sandbox $name is starting." "agent-desktop sandbox status $name"
}

do_status() {
  name=$1
  if [ ! -f "$SBX/settings" ]; then
    emit_fail ACTION_FAILED "Sandbox $name has no Linux session settings." "Run agent-desktop sandbox rm $name, then create it again."
    return 1
  fi
  if [ -f "$SBX/leader" ] && ! host_ready "$(read_setting display)"; then return 0; fi
  compute_phase
  report_phase "$name"
}

finish_stop() {
  remove_display_leftovers
  clear_runtime_dir || return 1
  forget_session_files
}

do_stop() {
  name=$1
  compute_phase
  if [ "$PHASE" = stopped ]; then
    emit_ok stopped "Sandbox $name is already stopped."
    return 0
  fi
  if ! sweep_session; then
    emit_fail TIMEOUT "A process of sandbox $name survived the stop." "Run agent-desktop sandbox status $name."
    return 1
  fi
  if ! finish_stop; then
    emit_fail ACTION_FAILED "The runtime directory of sandbox $name could not be cleared." "Run agent-desktop sandbox stop $name again."
    return 1
  fi
  emit_ok stopped "Sandbox $name is stopped."
}

do_rm() {
  name=$1
  compute_phase
  case $PHASE in
    running|working)
      emit_fail INVALID_ARGS "Sandbox $name is $PHASE, so it was not removed." "Run agent-desktop sandbox stop $name first." unchanged
      return 1
      ;;
  esac
  if ! sweep_session; then
    emit_fail TIMEOUT "A process of sandbox $name survived and the sandbox was not removed." "Run agent-desktop sandbox status $name."
    return 1
  fi
  remove_display_leftovers
  clear_runtime_dir || true
  forget_session_files
  if [ -n "$RT" ]; then rm -rf "$RT"; fi
  rm -rf "${SBX:?}/logs" "${SBX:?}/agent-desktop-home" "${SBX:?}/home"
  rm -f "$SBX/settings" "$SBX/runtime_dir"
  emit_ok stopped "The session files of sandbox $name were removed."
}

exec_failure() {
  emit_fail ACTION_FAILED "$1" "$2"
  exit 125
}

do_exec() {
  name=$1
  shift
  if [ "${1:-}" != -- ]; then
    exec_failure "The exec verb needs an argument separator." "Run agent-desktop sandbox exec $name -- <args>."
  fi
  shift
  if [ ! -f "$SBX/settings" ]; then
    exec_failure "Sandbox $name has no Linux session settings." "Run agent-desktop sandbox status $name."
  fi
  if [ ! -f "$AD_BINARY" ] || [ ! -x "$AD_BINARY" ]; then
    exec_failure "The host agent-desktop binary is missing." "Rebuild agent-desktop, then run sandbox exec $name again."
  fi
  exec_needs=$EXEC_PROGRAMS
  [ "$(read_setting display)" = wayland ] || exec_needs="$exec_needs xdpyinfo"
  absent=$(missing_programs "$exec_needs")
  if [ -n "$absent" ]; then
    exec_failure "The exec verb needs these programs, which are not on PATH: $absent." "Put them on PATH, then run sandbox exec $name again."
  fi
  if ! acquire_sandbox_lock; then
    exec_failure "Another command is changing sandbox $name." "Run agent-desktop sandbox status $name, then try again."
  fi
  compute_phase
  if [ "$PHASE" != running ]; then
    exec_failure "Sandbox $name is $PHASE, not running." "Run agent-desktop sandbox status $name."
  fi
  if ! grep -q '^XDG_RUNTIME_DIR=' "$SBX/guest.env"; then
    exec_failure "The recorded guest environment of sandbox $name has no XDG_RUNTIME_DIR." "Run agent-desktop sandbox stop $name, then start it again."
  fi
  sid_file=$SBX/.exec-sid.$$
  set -- "$AD_BINARY" "$@"
  set -- "AGENT_DESKTOP_HOME=$SBX/agent-desktop-home" "AGENT_DESKTOP_SANDBOX_GUEST=1" "$@"
  while read -r guest_line; do
    set -- "$guest_line" "$@"
  done < "$SBX/guest.env"
  exec_status=0
  exec_child=
  trap exec_interrupt TERM INT HUP
  exec 3<&0
  # shellcheck disable=SC2016
  setsid -w sh -c 'printf "%s\n" "$$" > "$1"; shift; exec "$@"' sh "$sid_file" env -i "$@" <&3 3<&- 9>&- &
  exec_child=$!
  wait_for_exec_session
  record_launched "$(cat "$sid_file" 2>/dev/null || true)"
  release_sandbox_lock
  wait "$exec_child" || exec_status=$?
  trap - TERM INT HUP
  finish_exec_session
  exit "$exec_status"
}

wait_for_exec_session() {
  session_ticks=50
  while [ ! -s "$sid_file" ] && [ "$session_ticks" -gt 0 ]; do
    sleep 0.1
    session_ticks=$((session_ticks - 1))
  done
}

record_if_session_exists() {
  if [ -f "$SBX/leader" ]; then record_launched "$1"; fi
}

finish_exec_session() {
  acquire_sandbox_lock || true
  record_if_session_exists "$(cat "$sid_file" 2>/dev/null || true)"
  rm -f "$sid_file"
}

exec_interrupt() {
  trap '' TERM INT HUP
  [ -z "$exec_child" ] || kill -TERM "$exec_child" 2>/dev/null || true
  exec_sid=$(cat "$sid_file" 2>/dev/null || true)
  acquire_sandbox_lock || true
  record_if_session_exists "$exec_sid"
  signal_targets TERM "$(sid_members "$exec_sid")"
  interrupt_ticks=20
  while [ "$interrupt_ticks" -gt 0 ] && [ -n "$(sid_members "$exec_sid")" ]; do
    sleep 0.1
    interrupt_ticks=$((interrupt_ticks - 1))
  done
  signal_targets KILL "$(sid_members "$exec_sid")"
  rm -f "$sid_file"
  exit 143
}

run_leader_verb() {
  require_sandbox_environment
  load_runtime_dir
  [ -n "$RT" ] || exit 1
  run_leader
}

case $verb in
  check) do_check ;;
  install) do_install ;;
  __leader) run_leader_verb ;;
  create|start|stop|status|rm|exec)
    require_sandbox_environment
    load_runtime_dir
    if ! valid_name "${1:-}"; then
      emit_fail INVALID_ARGS "The $verb verb needs a valid sandbox name." "Run agent-desktop sandbox $verb <name>." unchanged
      [ "$verb" != exec ] || exit 125
      exit 1
    fi
    case $verb in
      start|stop|rm)
        if program_missing flock; then
          emit_fail ACTION_FAILED "The $verb verb needs flock to hold the sandbox lock, and flock is not on PATH." "Install flock (util-linux), then run agent-desktop sandbox $verb $1 again." unchanged
          exit 1
        fi
        if ! acquire_sandbox_lock; then
          emit_fail ACTION_FAILED "Another command is changing sandbox $1." "Run agent-desktop sandbox status $1, then try again." unchanged
          exit 1
        fi
        ;;
    esac
    "do_$verb" "$@" || exit $?
    ;;
  *)
    emit_fail INVALID_ARGS "The verb is not part of the Linux sandbox provider contract." "Run an agent-desktop sandbox command." unchanged
    exit 1
    ;;
esac
