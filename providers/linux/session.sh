#!/bin/sh
# Sourced by provider.sh. Everything that touches processes, the private runtime directory and health lives here.
#
# A sandbox is one private desktop session: a 0700 runtime directory, a session bus, the accessibility bus, an Xvfb
# display and a window manager, all started by one leader process. A process belongs to the sandbox when its
# environment names the sandbox runtime directory AND its start time matches the one recorded or just read. The pid
# alone is never trusted, because a pid can be reused (probe P12-18).
#
# With display=wayland the Xvfb display and the window manager are replaced by one headless wlroots compositor. It is
# healthy only after a bounded registry and sync answer (probes P12-26 to P12-28); its socket file proves nothing.
#
# Files under $SBX:  settings  runtime_dir  leader  guest.env  a11y.addr  display_number  wayland_display  launched
#                    failure  unhealthy_since  logs/  agent-desktop-home/
# Files under $RT:   Xauthority (the X11 display's cookie; a client without it is refused)

WINDOW_MANAGER=${WINDOW_MANAGER:-openbox}
WAYLAND_COMPOSITOR=${WAYLAND_COMPOSITOR:-sway}
# shellcheck disable=SC2034
RUNTIME_PATH_LIMIT=80
BUILD_BOUND_SECONDS=60
UNHEALTHY_BOUND_SECONDS=20
X_HEALTH_SECONDS=2
WAYLAND_HEALTH_SECONDS=2
REGISTRY_HEALTH_SECONDS=3
REGISTRY_FIRST_CALL_SECONDS=10
A11Y_LAUNCHER_CANDIDATES="at-spi-bus-launcher /usr/libexec/at-spi-bus-launcher /usr/lib/at-spi2-core/at-spi-bus-launcher /usr/lib/at-spi2/at-spi-bus-launcher /usr/lib/at-spi-bus-launcher"

byte_length() {
  printf '%s' "$1" | wc -c | tr -d ' '
}

boot_id() {
  cat /proc/sys/kernel/random/boot_id 2>/dev/null || printf 'unknown\n'
}

# Prints the start time of a live, non-zombie process. Fails when the process is gone.
proc_start() {
  proc_pid=$1
  { read -r proc_line < "/proc/$proc_pid/stat"; } 2>/dev/null || return 1
  proc_rest=${proc_line##*) }
  # shellcheck disable=SC2086
  set -- $proc_rest
  case $1 in Z|X) return 1 ;; esac
  [ -n "${20:-}" ] || return 1
  printf '%s\n' "${20}"
}

signal_process() {
  signal_pid=$1
  signal_start=$2
  signal_name=$3
  current_start=$(proc_start "$signal_pid") || return 0
  [ "$current_start" = "$signal_start" ] || return 0
  kill "-$signal_name" "$signal_pid" 2>/dev/null || true
}

LOCK_WAIT_SECONDS=${LOCK_WAIT_SECONDS:-60}

LOCK_HELD=

release_sandbox_lock() {
  [ -n "$LOCK_HELD" ] || return 0
  LOCK_HELD=
  exec 9>&-
}

# One state-changing verb per sandbox at a time, held with flock: the kernel frees the lock when its holder dies.
# A host without flock gets no lock, and the caller refuses the verb.
acquire_sandbox_lock() {
  [ -d "$SBX" ] || return 1
  [ -z "${LOCK_HELD:-}" ] || return 0
  command -v flock >/dev/null 2>&1 || return 1
  exec 9> "$SBX/.lock"
  flock -w "$LOCK_WAIT_SECONDS" 9 || return 1
  LOCK_HELD=1
}

read_setting() {
  sed -n "s/^$1=//p" "$SBX/settings" 2>/dev/null | head -n 1
}

leader_alive() {
  [ -f "$SBX/leader" ] || return 1
  read -r leader_pid leader_start leader_boot _ < "$SBX/leader" || return 1
  [ "$leader_boot" = "$(boot_id)" ] || return 1
  [ "$(proc_start "$leader_pid" 2>/dev/null || true)" = "$leader_start" ]
}

# One "pid starttime" line per process whose environment holds this runtime directory. A Zombie has no readable
# environment and is not counted.
environment_members() {
  for member_environ in $(grep -lzxF -- "XDG_RUNTIME_DIR=$RT" /proc/[0-9]*/environ 2>/dev/null || true); do
    member_pid=${member_environ#/proc/}
    member_pid=${member_pid%/environ}
    [ "$member_pid" != "$$" ] || continue
    member_start=$(proc_start "$member_pid") || continue
    printf '%s %s\n' "$member_pid" "$member_start"
  done
}

# Recorded pid + starttime lines that still name the same live process: the leader and every launched process.
recorded_members() {
  if [ -f "$SBX/leader" ] && read -r recorded_pid recorded_start recorded_boot _ < "$SBX/leader" &&
    [ "$recorded_boot" = "$(boot_id)" ] && [ "$recorded_pid" != "$$" ] &&
    [ "$(proc_start "$recorded_pid" 2>/dev/null || true)" = "$recorded_start" ]; then
    printf '%s %s\n' "$recorded_pid" "$recorded_start"
  fi
  [ -f "$SBX/launched" ] || return 0
  while read -r recorded_pid recorded_start; do
    if [ -z "$recorded_start" ] || [ "$recorded_pid" = "$$" ]; then continue; fi
    [ "$(proc_start "$recorded_pid" 2>/dev/null || true)" = "$recorded_start" ] || continue
    printf '%s %s\n' "$recorded_pid" "$recorded_start"
  done < "$SBX/launched"
}

collect_targets() {
  {
    [ -z "$RT" ] || environment_members
    recorded_members
  } | sort -u
}

signal_targets() {
  signal_name=$1
  printf '%s\n' "$2" | while read -r target_pid target_start; do
    [ -n "$target_start" ] || continue
    signal_process "$target_pid" "$target_start" "$signal_name"
  done
}

wait_until_no_targets() {
  wait_ticks=$1
  while [ "$wait_ticks" -gt 0 ]; do
    [ -z "$(collect_targets)" ] && return 0
    sleep 0.1
    wait_ticks=$((wait_ticks - 1))
  done
  [ -z "$(collect_targets)" ]
}

# TERM every verified member, wait, then KILL what is left. Fails when a member survives KILL.
sweep_session() {
  sweep_targets=$(collect_targets)
  [ -n "$sweep_targets" ] || return 0
  signal_targets TERM "$sweep_targets"
  wait_until_no_targets 30 && return 0
  signal_targets KILL "$(collect_targets)"
  wait_until_no_targets 20
}

unmount_runtime_mounts() {
  for mount_point in "$RT/doc" "$RT/gvfs"; do
    fusermount -u "$mount_point" 2>/dev/null || fusermount3 -u "$mount_point" 2>/dev/null || true
  done
}

clear_runtime_dir() {
  [ -d "$RT" ] || return 0
  unmount_runtime_mounts
  find "$RT" -xdev -mindepth 1 -delete 2>/dev/null || return 1
}

remove_display_leftovers() {
  [ -f "$SBX/display_number" ] || return 0
  read -r leftover_display < "$SBX/display_number" || return 0
  case $leftover_display in ''|*[!0-9]*) return 0 ;; esac
  leftover_pid=
  [ ! -f "/tmp/.X$leftover_display-lock" ] || read -r leftover_pid < "/tmp/.X$leftover_display-lock" || true
  leftover_pid=$(printf '%s' "$leftover_pid" | tr -d ' ')
  if [ -n "$leftover_pid" ] && [ -d "/proc/$leftover_pid" ]; then return 0; fi
  rm -f "/tmp/.X11-unix/X$leftover_display" "/tmp/.X$leftover_display-lock"
}

forget_session_files() {
  rm -f "$SBX/leader" "$SBX/guest.env" "$SBX/a11y.addr" "$SBX/display_number" "$SBX/wayland_display" "$SBX/launched" \
    "$SBX/failure" "$SBX/unhealthy_since"
}

xdpyinfo_answers() {
  XAUTHORITY="$RT/Xauthority" DISPLAY=":$1" timeout -k 1 "$X_HEALTH_SECONDS" xdpyinfo >/dev/null 2>&1
}

wayland_answers() {
  WAYLAND_DISPLAY=$1 XDG_RUNTIME_DIR=$RT timeout -k 1 "$WAYLAND_HEALTH_SECONDS" wayland-info 2>/dev/null |
    grep -q "interface: 'wl_output'"
}

registry_answers() {
  timeout -k 1 "$2" gdbus call -a "$1" -d org.a11y.atspi.Registry -o /org/a11y/atspi/accessible/root \
    -m org.freedesktop.DBus.Properties.Get org.a11y.atspi.Accessible Name >/dev/null 2>&1
}

a11y_address_is_private() {
  case $1 in
    "unix:path=$RT/"*) return 0 ;;
    *) return 1 ;;
  esac
}

# Sets HEALTH_REASON on failure. Both answers are bounded protocol exchanges; a socket file or a bus name proves
# nothing (probes P12-2, P12-3).
health_check() {
  HEALTH_REASON=
  health_address=$(cat "$SBX/a11y.addr" 2>/dev/null || true)
  if [ "$(read_setting display)" = wayland ]; then
    health_display=$(cat "$SBX/wayland_display" 2>/dev/null || true)
  else
    health_display=$(cat "$SBX/display_number" 2>/dev/null || true)
  fi
  if [ -z "$health_display" ] || [ -z "$health_address" ]; then
    HEALTH_REASON="the session record is incomplete"
    return 1
  fi
  if [ "$(read_setting display)" = wayland ]; then
    if ! wayland_answers "$health_display"; then
      HEALTH_REASON="the compositor on $health_display did not answer a registry round trip within $WAYLAND_HEALTH_SECONDS seconds"
      return 1
    fi
  elif ! xdpyinfo_answers "$health_display"; then
    HEALTH_REASON="the X server on display :$health_display did not answer a handshake within $X_HEALTH_SECONDS seconds"
    return 1
  fi
  if ! a11y_address_is_private "$health_address"; then
    HEALTH_REASON="the accessibility bus is outside the private runtime directory"
    return 1
  fi
  if ! registry_answers "$health_address" "$1"; then
    HEALTH_REASON="the accessibility registry did not answer within $1 seconds"
    return 1
  fi
}

# Sets PHASE (stopped, working, running, broken) and REASON.
compute_phase() {
  # shellcheck disable=SC2034
  PHASE=stopped
  REASON=
  if [ ! -f "$SBX/leader" ]; then
    if [ -n "$(collect_targets)" ]; then
      PHASE=broken
      REASON="processes of an earlier start are still running and no leader record names them"
    fi
    return 0
  fi
  if ! leader_alive; then
    PHASE=broken
    REASON="the session leader is gone"
    if [ -s "$SBX/failure" ]; then REASON="$REASON: $(head -n 1 "$SBX/failure")"; fi
    return 0
  fi
  phase_now=$(date +%s)
  read -r _ _ _ phase_started < "$SBX/leader" || phase_started=$phase_now
  if [ ! -f "$SBX/guest.env" ]; then
    if [ $((phase_now - phase_started)) -gt "$BUILD_BOUND_SECONDS" ]; then
      PHASE=broken
      REASON="the session did not finish starting within $BUILD_BOUND_SECONDS seconds"
    else
      PHASE=working
      REASON="the session is still starting"
    fi
    return 0
  fi
  if health_check "$REGISTRY_HEALTH_SECONDS"; then
    rm -f "$SBX/unhealthy_since"
    PHASE=running
    return 0
  fi
  [ -f "$SBX/unhealthy_since" ] || printf '%s\n' "$phase_now" > "$SBX/unhealthy_since"
  read -r phase_since < "$SBX/unhealthy_since" || phase_since=$phase_now
  case $phase_since in ''|*[!0-9]*) phase_since=$phase_now ;; esac
  REASON=$HEALTH_REASON
  # shellcheck disable=SC2034
  if [ $((phase_now - phase_since)) -ge "$UNHEALTHY_BOUND_SECONDS" ]; then PHASE=broken; else PHASE=working; fi
}

# One "pid starttime" line per live process in the given session id.
sid_members() {
  wanted_sid=$1
  case $wanted_sid in ''|*[!0-9]*) return 0 ;; esac
  for stat_file in /proc/[0-9]*/stat; do
    { read -r stat_line < "$stat_file"; } 2>/dev/null || continue
    stat_rest=${stat_line##*) }
    # shellcheck disable=SC2086
    set -- $stat_rest
    if [ "${4:-}" != "$wanted_sid" ] || [ "$1" = Z ] || [ -z "${20:-}" ]; then continue; fi
    stat_pid=${stat_file#/proc/}
    stat_pid=${stat_pid%/stat}
    [ "$stat_pid" != "$$" ] || continue
    printf '%s %s\n' "$stat_pid" "${20}"
  done
}

# Records every process left in the session id of an exec, so an app that dropped XDG_RUNTIME_DIR from its own
# environment is still swept (probe P12-13). Entries that no longer name a live process are dropped.
record_launched() {
  launched_sid=$1
  case $launched_sid in ''|*[!0-9]*) return 0 ;; esac
  launched_tmp=$SBX/.launched.$$
  : > "$launched_tmp"
  if [ -f "$SBX/launched" ]; then
    while read -r kept_pid kept_start; do
      [ -n "$kept_start" ] || continue
      if [ "$(proc_start "$kept_pid" 2>/dev/null || true)" = "$kept_start" ]; then
        printf '%s %s\n' "$kept_pid" "$kept_start" >> "$launched_tmp"
      fi
    done < "$SBX/launched"
  fi
  sid_members "$launched_sid" >> "$launched_tmp"
  sort -u "$launched_tmp" > "$SBX/launched" 2>/dev/null || true
  rm -f "$launched_tmp"
}

find_a11y_launcher() {
  for launcher_candidate in $A11Y_LAUNCHER_CANDIDATES; do
    case $launcher_candidate in
      /*) [ -x "$launcher_candidate" ] && { printf '%s\n' "$launcher_candidate"; return 0; } ;;
      *) command -v "$launcher_candidate" 2>/dev/null && return 0 ;;
    esac
  done
  return 1
}

leader_fail() {
  printf '%s\n' "$1" > "$SBX/failure"
  signal_targets TERM "$(collect_targets)"
  exit 1
}

leader_exit() {
  trap '' TERM INT HUP
  signal_targets TERM "$(collect_targets)"
  exit 0
}

wait_for_socket() {
  socket_ticks=100
  while [ "$socket_ticks" -gt 0 ]; do
    [ -S "$1" ] && return 0
    sleep 0.1
    socket_ticks=$((socket_ticks - 1))
  done
  return 1
}

write_leader_record() {
  leader_start_now=$(proc_start "$$") || leader_fail "the leader could not read its own start time"
  printf '%s %s %s %s\n' "$$" "$leader_start_now" "$(boot_id)" "$(date +%s)" > "$SBX/.leader.tmp" &&
    mv "$SBX/.leader.tmp" "$SBX/leader"
}

start_a11y_bus() {
  launcher=$(find_a11y_launcher) || leader_fail "at-spi-bus-launcher was not found"
  "$launcher" --launch-immediately >> "$SBX/logs/a11y.log" 2>&1 &
  a11y_ticks=100
  while [ "$a11y_ticks" -gt 0 ]; do
    a11y_reply=$(timeout -k 1 3 gdbus call --session -d org.a11y.Bus -o /org/a11y/bus \
      -m org.a11y.Bus.GetAddress 2>/dev/null) && break
    a11y_reply=
    sleep 0.1
    a11y_ticks=$((a11y_ticks - 1))
  done
  [ -n "$a11y_reply" ] || leader_fail "the accessibility bus did not start"
  A11Y_ADDRESS=$(printf '%s\n' "$a11y_reply" | sed -e "s/^('//" -e "s/',)\$//")
  a11y_address_is_private "$A11Y_ADDRESS" ||
    leader_fail "the accessibility bus address $A11Y_ADDRESS is outside the runtime directory $RT, which is too long or not private"
}

# A fresh 16-byte cookie in a wildcard record, which matches whatever display number Xvfb picks. An X server that
# loads a record admits only clients that present it; with none it admits every local client of every user.
write_display_cookie() {
  display_cookie=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
  [ "${#display_cookie}" = 32 ] || return 1
  : > "$RT/Xauthority" || return 1
  printf 'ffff 0000  0000  0012 4d49542d4d414749432d434f4f4b49452d31 0010 %s\n' "$display_cookie" |
    xauth -q -f "$RT/Xauthority" nmerge - 2>> "$SBX/logs/xvfb.log"
}

start_display() {
  : > "$RT/displayfd"
  write_display_cookie || leader_fail "the display cookie could not be written"
  Xvfb -displayfd 3 -auth "$RT/Xauthority" -screen 0 "$1x24" -nolisten tcp 3> "$RT/displayfd" >> "$SBX/logs/xvfb.log" 2>&1 &
  xvfb_pid=$!
  display_ticks=100
  DISPLAY_NUMBER=
  while [ "$display_ticks" -gt 0 ]; do
    kill -0 "$xvfb_pid" 2>/dev/null || leader_fail "Xvfb stopped while starting; see $SBX/logs/xvfb.log"
    { read -r DISPLAY_NUMBER < "$RT/displayfd"; } 2>/dev/null || DISPLAY_NUMBER=
    [ -z "$DISPLAY_NUMBER" ] || break
    sleep 0.1
    display_ticks=$((display_ticks - 1))
  done
  case $DISPLAY_NUMBER in ''|*[!0-9]*) leader_fail "Xvfb did not report a display number" ;; esac
  xdpyinfo_answers "$DISPLAY_NUMBER" || leader_fail "the X server on display :$DISPLAY_NUMBER did not answer a handshake"
}

launch_compositor() {
  env WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman LIBGL_ALWAYS_SOFTWARE=1 "$@" \
    "$WAYLAND_COMPOSITOR" -c "$RT/compositor.conf" >> "$SBX/logs/compositor.log" 2>&1 &
}

start_compositor() {
  case $NESTED_KIND in
    wayland) output_name='*' ;;
    x11) output_name='*' ;;
    *) output_name=HEADLESS-1 ;;
  esac
  printf 'output %s resolution %s\nxwayland disable\n' "$output_name" "$1" > "$RT/compositor.conf" ||
    leader_fail "the compositor configuration could not be written"
  case $NESTED_KIND in
    wayland) launch_compositor WLR_BACKENDS=wayland "WAYLAND_DISPLAY=$NESTED_TARGET" ;;
    x11) launch_compositor WLR_BACKENDS=x11 "DISPLAY=$NESTED_TARGET" "XAUTHORITY=$NESTED_XAUTHORITY" ;;
    *) launch_compositor WLR_BACKENDS=headless ;;
  esac
  compositor_pid=$!
  compositor_ticks=100
  WAYLAND_SOCKET_NAME=
  while [ "$compositor_ticks" -gt 0 ]; do
    kill -0 "$compositor_pid" 2>/dev/null || leader_fail "$WAYLAND_COMPOSITOR stopped while starting; see $SBX/logs/compositor.log"
    for socket_path in "$RT"/wayland-[0-9]*; do
      [ -S "$socket_path" ] || continue
      WAYLAND_SOCKET_NAME=${socket_path##*/}
      break
    done
    [ -z "$WAYLAND_SOCKET_NAME" ] || break
    sleep 0.1
    compositor_ticks=$((compositor_ticks - 1))
  done
  [ -n "$WAYLAND_SOCKET_NAME" ] || leader_fail "$WAYLAND_COMPOSITOR did not create a socket"
  wayland_answers "$WAYLAND_SOCKET_NAME" ||
    leader_fail "$WAYLAND_COMPOSITOR holds $WAYLAND_SOCKET_NAME but did not answer a registry round trip within $WAYLAND_HEALTH_SECONDS seconds"
}

start_window_manager() {
  "$WINDOW_MANAGER" >> "$SBX/logs/wm.log" 2>&1 &
  wm_pid=$!
  wm_ticks=100
  while [ "$wm_ticks" -gt 0 ]; do
    kill -0 "$wm_pid" 2>/dev/null || leader_fail "$WINDOW_MANAGER stopped while starting; see $SBX/logs/wm.log"
    if timeout -k 1 2 xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q 'window id'; then return 0; fi
    sleep 0.1
    wm_ticks=$((wm_ticks - 1))
  done
  leader_fail "$WINDOW_MANAGER did not become ready"
}

write_guest_env() {
  guest_tmp=$SBX/.guest.env.tmp
  {
    if [ "$1" = wayland ]; then
      printf 'WAYLAND_DISPLAY=%s\nXDG_SESSION_TYPE=wayland\n' "$WAYLAND_SOCKET_NAME"
    else
      printf 'DISPLAY=:%s\n' "$DISPLAY_NUMBER"
      printf 'XAUTHORITY=%s\n' "$RT/Xauthority"
    fi
    printf 'XDG_RUNTIME_DIR=%s\n' "$RT"
    printf 'XDG_CONFIG_HOME=%s\n' "$RT/cfg"
    printf 'XDG_DATA_HOME=%s\n' "$RT/data"
    printf 'XDG_CACHE_HOME=%s\n' "$RT/cache"
    printf 'TMPDIR=%s\n' "$RT/tmp"
    printf 'DBUS_SESSION_BUS_ADDRESS=unix:path=%s\n' "$RT/bus"
    printf 'GSETTINGS_BACKEND=keyfile\n'
    printf 'XDG_CURRENT_DESKTOP=GNOME\n'
    printf 'AGENT_DESKTOP_PRIVATE_SESSION=%s\n' "$RT"
    printf 'PATH=%s\n' "$PATH"
    printf 'HOME=%s\n' "$SBX/home"
    [ -z "${LANG:-}" ] || printf 'LANG=%s\n' "$LANG"
  } > "$guest_tmp" && mv "$guest_tmp" "$SBX/guest.env"
}

# choose_nested_backend: with `start --window` the compositor nests in the host display the runner forwarded as AD_HOST_*.
# The host endpoint reaches the compositor process alone: it is never exported, never written to guest.env.
choose_nested_backend() {
  NESTED_KIND=
  NESTED_TARGET=
  [ "${AD_SET_WINDOW-off}" = on ] || return 0
  case ${AD_HOST_WAYLAND_DISPLAY:-} in
    '') ;;
    /*) NESTED_KIND=wayland NESTED_TARGET=$AD_HOST_WAYLAND_DISPLAY; return 0 ;;
    *) NESTED_KIND=wayland NESTED_TARGET=${AD_HOST_XDG_RUNTIME_DIR:-}/$AD_HOST_WAYLAND_DISPLAY; return 0 ;;
  esac
  if [ -n "${AD_HOST_DISPLAY:-}" ]; then NESTED_KIND=x11 NESTED_TARGET=$AD_HOST_DISPLAY; fi
}

# The session leader. It is started by `provider.sh __leader` in its own session, with XDG_RUNTIME_DIR already in
# its environment so that it and everything it starts are members.
run_leader() {
  set +e
  umask 077
  write_leader_record || exit 1
  trap leader_exit TERM INT HUP
  size=$(read_setting size)
  display_kind=$(read_setting display)
  choose_nested_backend
  NESTED_XAUTHORITY=${AD_HOST_XAUTHORITY:-}
  unset AD_HOST_WAYLAND_DISPLAY AD_HOST_XDG_RUNTIME_DIR AD_HOST_DISPLAY AD_HOST_XAUTHORITY
  unset DISPLAY WAYLAND_DISPLAY XAUTHORITY DBUS_SESSION_BUS_ADDRESS AT_SPI_BUS_ADDRESS NO_AT_BRIDGE GTK_A11Y
  export XDG_RUNTIME_DIR="$RT" XDG_CONFIG_HOME="$RT/cfg" XDG_DATA_HOME="$RT/data" XDG_CACHE_HOME="$RT/cache" TMPDIR="$RT/tmp"
  export GSETTINGS_BACKEND=keyfile XDG_CURRENT_DESKTOP=GNOME AGENT_DESKTOP_PRIVATE_SESSION="$RT"
  mkdir -p "$SBX/home" || leader_fail "the guest home directory could not be created"
  export HOME="$SBX/home"
  mkdir -p "$RT/cfg/glib-2.0/settings" "$RT/data" "$RT/cache" "$RT/tmp" "$SBX/logs" ||
    leader_fail "the runtime directory subfolders could not be created"
  printf '[org/gnome/desktop/interface]\ntoolkit-accessibility=true\nenable-animations=false\n' \
    > "$RT/cfg/glib-2.0/settings/keyfile" || leader_fail "the accessibility settings could not be written"
  dbus-daemon --session --nofork --address="unix:path=$RT/bus" >> "$SBX/logs/dbus.log" 2>&1 &
  wait_for_socket "$RT/bus" || leader_fail "the session bus did not start; see $SBX/logs/dbus.log"
  export DBUS_SESSION_BUS_ADDRESS="unix:path=$RT/bus"
  start_a11y_bus
  if [ "$display_kind" = wayland ]; then
    start_compositor "$size"
    export WAYLAND_DISPLAY="$WAYLAND_SOCKET_NAME" XDG_SESSION_TYPE=wayland
    session_display_variables=WAYLAND_DISPLAY
  else
    export XAUTHORITY="$RT/Xauthority"
    start_display "$size"
    export DISPLAY=":$DISPLAY_NUMBER"
    session_display_variables="DISPLAY XAUTHORITY"
  fi
  # shellcheck disable=SC2086
  dbus-update-activation-environment $session_display_variables XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME TMPDIR \
    GSETTINGS_BACKEND XDG_CURRENT_DESKTOP AGENT_DESKTOP_PRIVATE_SESSION >> "$SBX/logs/dbus.log" 2>&1 ||
    leader_fail "the session bus refused the activation environment"
  [ "$display_kind" = wayland ] || start_window_manager
  registry_answers "$A11Y_ADDRESS" "$REGISTRY_FIRST_CALL_SECONDS" ||
    leader_fail "the accessibility registry did not answer its first call within $REGISTRY_FIRST_CALL_SECONDS seconds"
  if [ "$display_kind" = wayland ]; then
    printf '%s\n' "$WAYLAND_SOCKET_NAME" > "$SBX/wayland_display" || leader_fail "the Wayland socket name could not be recorded"
  else
    printf '%s\n' "$DISPLAY_NUMBER" > "$SBX/display_number" || leader_fail "the display number could not be recorded"
  fi
  printf '%s\n' "$A11Y_ADDRESS" > "$SBX/a11y.addr" || leader_fail "the accessibility address could not be recorded"
  write_guest_env "$display_kind" || leader_fail "the guest environment could not be recorded"
  while :; do
    sleep 2 &
    wait "$!" || true
  done
}
