#!/bin/sh
# Contract test for providers/linux/provider.sh. It runs the real script and the real Xvfb, dbus and at-spi stack.
# Run it under dash: dash providers/linux/test-provider.sh
set -eu

here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d /tmp/adt.XXXXXX)
bystanders=
sandboxes=
WAYLAND_COMPOSITOR_NAME=sway
WINDOW_MANAGER_NAME=openbox

cleanup() {
  status_at_exit=$?
  trap '' 0
  for sandbox in $sandboxes; do
    AD_SANDBOX_DIR=$tmp/sb/$sandbox AD_BINARY=$tmp/agent-desktop sh "$here/provider.sh" stop "$sandbox" >/dev/null 2>&1 || true
    AD_SANDBOX_DIR=$tmp/sb/$sandbox AD_BINARY=$tmp/agent-desktop sh "$here/provider.sh" rm "$sandbox" >/dev/null 2>&1 || true
  done
  for pid in $bystanders; do kill -9 "$pid" 2>/dev/null || true; done
  rm -rf "$tmp"
  exit "$status_at_exit"
}
trap cleanup 0
trap 'exit 1' 1 2 3 15

mkdir -p "$tmp/sb"
AD_BINARY=$tmp/agent-desktop
cat > "$AD_BINARY" <<'FAKE'
#!/bin/sh
for argument do printf '[%s]\n' "$argument"; done
printf 'HOME_DIR=%s\n' "${AGENT_DESKTOP_HOME:-}"
printf 'GUEST=%s\n' "${AGENT_DESKTOP_SANDBOX_GUEST:-}"
printf 'DISPLAY=%s\n' "${DISPLAY:-}"
printf 'GUEST_HOME=%s\n' "${HOME:-}"
printf 'RUNTIME=%s\n' "${XDG_RUNTIME_DIR:-}"
printf 'XAUTHORITY=%s\n' "${XAUTHORITY:-}"
case ${1:-} in
  exit-*) exit "${1#exit-}" ;;
  hold) printf '%s\n' "$$" > "$2"; exec sleep 300 ;;
esac
FAKE
chmod 0755 "$AD_BINARY"
export AD_BINARY

fail() {
  printf 'FAIL: %s\n%s\n%s\n' "$1" "$(cat "$tmp/out" 2>/dev/null)" "$(cat "$tmp/err" 2>/dev/null)" >&2
  for log in "$tmp"/sb/*/logs/*.log; do
    [ -f "$log" ] || continue
    printf '%s:\n%s\n' "$log" "$(tail -n 8 "$log")" >&2
  done
  exit 1
}

# provider <sandbox> [NAME=VALUE...] <verb> [args]: runs one verb and keeps its exit status, stdout and stderr.
provider() {
  AD_SANDBOX_DIR=$tmp/sb/$1
  export AD_SANDBOX_DIR
  mkdir -p "$AD_SANDBOX_DIR"
  case " $sandboxes " in *" $1 "*) ;; *) sandboxes="$sandboxes $1" ;; esac
  shift
  inserted=
  for arg do
    shift
    if [ -z "$inserted" ]; then
      case $arg in *=*) ;; *) set -- "$@" sh "$here/provider.sh"; inserted=1 ;; esac
    fi
    set -- "$@" "$arg"
  done
  status=0
  env "$@" > "$tmp/out" 2> "$tmp/err" || status=$?
}

field() {
  sed -n '$p' "$tmp/out" | sed -n "s/.*\"$1\":\"\([^\"]*\)\".*/\1/p"
}

# expect <label> <exit status> <field> <value>
expect() {
  [ "$status" = "$2" ] || fail "$1: exit $status, expected $2"
  [ "$(field "$3")" = "$4" ] || fail "$1: $3 is [$(field "$3")], expected [$4]"
}

wait_for_state() {
  waited=0
  while [ "$waited" -lt 90 ]; do
    provider "$1" status "$1"
    [ "$(field state)" != "$2" ] || return 0
    [ "$(field state)" != broken ] || fail "$1 became broken while waiting for $2"
    sleep 1
    waited=$((waited + 1))
  done
  fail "$1 did not reach $2 within 90 seconds"
}

start_time_of() {
  sed 's/.*) //' "/proc/$1/stat" | cut -d ' ' -f 20
}

members_of() {
  grep -lzxF -- "XDG_RUNTIME_DIR=$1" /proc/[0-9]*/environ 2>/dev/null | grep -v "^/proc/$$/" || true
}

stage_reached() {
  stage_rt=$1
  stage_sb=$2
  case $3 in
    runtime) [ -d "$stage_rt/cfg" ] ;;
    bus) [ -S "$stage_rt/bus" ] ;;
    a11y) [ -n "$(ls -A "$stage_rt/at-spi" 2>/dev/null)" ] ;;
    display) [ -s "$stage_rt/displayfd" ] || [ -n "$(ls "$stage_rt"/wayland-[0-9]* 2>/dev/null | grep -v '\.lock$')" ] ;;
    windowmanager) for stage_member in $(members_of "$stage_rt"); do
        stage_pid=${stage_member#/proc/}
        [ "$(cat "/proc/${stage_pid%/environ}/comm" 2>/dev/null || true)" != "$WINDOW_MANAGER_NAME" ] || return 0
      done
      return 1 ;;
    recorded) [ -f "$stage_sb/display_number" ] || [ -f "$stage_sb/wayland_display" ] ;;
  esac
}

# kill_creator_at <display> <stage>: kills the session leader once the stage is reached and checks broken, then rm.
kill_creator_at() {
  killed_name=k-$1-$2
  provider "$killed_name" AD_SET_DISPLAY=$1 create "$killed_name"
  expect "create for the $1 $2 kill" 0 state stopped
  provider "$killed_name" start "$killed_name"
  killed_rt=$(cat "$tmp/sb/$killed_name/runtime_dir")
  killed_waited=0
  until stage_reached "$killed_rt" "$tmp/sb/$killed_name" "$2"; do
    killed_waited=$((killed_waited + 1))
    [ "$killed_waited" -lt 600 ] || fail "$1 start never reached stage $2"
    sleep 0.05
  done
  read -r killed_leader _ < "$tmp/sb/$killed_name/leader"
  kill -9 "$killed_leader"
  provider "$killed_name" status "$killed_name"
  expect "status after the $1 creator died at $2" 0 state broken
  provider "$killed_name" rm "$killed_name"
  expect "rm after the $1 creator died at $2" 0 state stopped
  [ -z "$(members_of "$killed_rt")" ] || fail "a process survived rm after the $1 creator died at $2"
}

provider none check
expect 'check on a lab host' 0 state ready
provider none install
expect 'install on a lab host' 0 state ready

mkdir -p "$tmp/bin"
printf '#!/bin/sh\necho "boom: libfake.so is missing" >&2\nexit 1\n' > "$tmp/bin/broken-wm"
chmod 0755 "$tmp/bin/broken-wm"
provider none WINDOW_MANAGER="$tmp/bin/broken-wm" install
expect 'install with a window manager that cannot start' 0 state missing
grep -q 'boom: libfake.so is missing' "$tmp/out" || fail 'install did not say why the window manager stopped'

provider demo AD_SET_DISPLAY=bogus create demo
expect 'create with an unknown display' 1 code INVALID_ARGS
[ -z "$(ls -A "$tmp/sb/demo")" ] || fail 'a refused create left files in the sandbox directory'
[ ! -d "/tmp/ad-$(id -u)" ] || [ -z "$(ls -A "/tmp/ad-$(id -u)" 2>/dev/null)" ] || fail 'a refused create left a runtime directory'
provider none AD_SET_DISPLAY=wayland WAYLAND_COMPOSITOR=no-such-compositor check
expect 'check for wayland without a compositor' 0 state missing
grep -q 'no-such-compositor' "$tmp/out" || fail 'check did not name the missing compositor'
provider demo AD_SET_DISPLAY=wayland WAYLAND_COMPOSITOR=no-such-compositor create demo
expect 'create with display wayland and no compositor' 0 state missing
[ -z "$(ls -A "$tmp/sb/demo")" ] || fail 'a create without a compositor left files in the sandbox directory'
provider demo AD_SET_SIZE=10x10 create demo
expect 'create with a tiny size' 1 code INVALID_ARGS
provider demo AD_SET_COLOR=red create demo
expect 'create with an unknown key' 1 code INVALID_ARGS
[ -z "$(ls -A "$tmp/sb/demo")" ] || fail 'a refused create left files in the sandbox directory'

provider demo AD_SET_SIZE=1024x768 create demo
expect 'create with good settings' 0 state stopped
expect 'create reports its display' 0 display x11
expect 'create reports its size' 0 size 1024x768
before=$(cksum "$tmp/sb/demo/settings")
provider demo AD_SET_SIZE=640x480 create demo
expect 'create twice with one name' 1 code ACTION_FAILED
[ "$(cksum "$tmp/sb/demo/settings")" = "$before" ] || fail 'the second create changed the first record'

provider demo status demo
expect 'status of a created sandbox' 0 state stopped
provider demo exec demo -- version
expect 'exec while stopped' 125 code ACTION_FAILED
provider demo stop demo
expect 'stop while stopped' 0 state stopped

provider demo start demo
expect 'start' 0 state working
provider demo rm demo
expect 'rm while the sandbox is working' 1 code INVALID_ARGS
wait_for_state demo running
expect 'status once the session answers' 0 state running
provider demo rm demo
expect 'rm while running' 1 code INVALID_ARGS
[ -f "$tmp/sb/demo/settings" ] || fail 'a refused rm deleted the settings'

provider demo exec demo -- snapshot --app x
[ "$status" = 0 ] || fail "exec exit $status"
grep -qxF '[snapshot]' "$tmp/out" || fail 'exec did not pass the arguments'
grep -qxF "HOME_DIR=$tmp/sb/demo/agent-desktop-home" "$tmp/out" || fail 'exec did not set the sandbox state home'
grep -qxF 'GUEST=1' "$tmp/out" || fail 'exec did not mark the guest'
runtime=$(cat "$tmp/sb/demo/runtime_dir")
grep -qxF "RUNTIME=$runtime" "$tmp/out" || fail 'exec ran outside the sandbox runtime directory'
grep -q '^DISPLAY=:[0-9][0-9]*$' "$tmp/out" || fail 'exec had no display'
grep -qxF "GUEST_HOME=$tmp/sb/demo/home" "$tmp/out" || fail 'exec gave the guest the host home directory'
[ -d "$tmp/sb/demo/home" ] || fail 'the guest home directory does not exist'
provider demo WINDOW_MANAGER=no-such-window-manager exec demo -- version
[ "$status" = 0 ] || fail "exec needed the window manager on PATH: exit $status"
grep -qxF '[version]' "$tmp/out" || fail 'exec without the window manager on PATH did not run the command'
mkdir -p "$tmp/no-gdbus"
for tool in /usr/bin/*; do
  [ "${tool##*/}" = gdbus ] || ln -sf "$tool" "$tmp/no-gdbus/${tool##*/}"
done
provider demo PATH="$tmp/no-gdbus" exec demo -- version
expect 'exec without gdbus on PATH' 125 code ACTION_FAILED
grep -q 'not on PATH: gdbus' "$tmp/out" || fail 'exec did not name the missing program'
provider demo exec demo -- exit-7
[ "$status" = 7 ] || fail "exec lost the exit status of the command: $status"

cookie=$runtime/Xauthority
grep -qxF "XAUTHORITY=$cookie" "$tmp/out" || fail 'exec did not give the guest the display cookie'
[ "$(stat -c %a "$cookie")" = 600 ] || fail "the display cookie is mode $(stat -c %a "$cookie"), not 600"
demo_display=:$(cat "$tmp/sb/demo/display_number")
DISPLAY=$demo_display XAUTHORITY=$cookie timeout 5 xdpyinfo >/dev/null 2>&1 || fail 'a client with the cookie was refused'
if DISPLAY=$demo_display XAUTHORITY=/dev/null HOME=$tmp timeout 5 xdpyinfo > "$tmp/out" 2> "$tmp/err"; then
  fail 'a client without the cookie reached the sandbox display'
fi
grep -q 'Authorization required' "$tmp/err" || fail 'a client without the cookie failed for a reason other than authorization'

provider demo stop demo
expect 'stop while running' 0 state stopped
provider demo status demo
expect 'status after stop' 0 state stopped
[ -z "$(members_of "$runtime")" ] || fail 'a process of the sandbox survived stop'
[ ! -f "$tmp/sb/demo/leader" ] || fail 'stop left the leader record'
provider demo rm demo
expect 'rm while stopped' 0 state stopped
[ ! -f "$tmp/sb/demo/settings" ] || fail 'rm left the settings'

provider killed create killed
expect 'create for the SIGKILL case' 0 state stopped
provider killed start killed
wait_for_state killed running
killed_runtime=$(cat "$tmp/sb/killed/runtime_dir")
read -r leader_pid _ < "$tmp/sb/killed/leader"
kill -9 "$leader_pid"
provider killed status killed
expect 'status after the leader was killed' 0 state broken
expect 'a broken status names the log directory' 0 logs "$tmp/sb/killed/logs"
provider killed status killed
expect 'second status after the leader was killed' 0 state broken
for kept in settings leader guest.env runtime_dir; do
  [ -f "$tmp/sb/killed/$kept" ] || fail "status deleted $kept of a broken sandbox"
done
[ -d "$killed_runtime" ] || fail 'status deleted the runtime directory of a broken sandbox'
provider killed start killed
expect 'start of a broken sandbox' 1 code ACTION_FAILED
provider killed stop killed
expect 'stop of a broken sandbox' 0 state stopped
[ -z "$(members_of "$killed_runtime")" ] || fail 'a process of the broken sandbox survived stop'
provider killed rm killed
expect 'rm after a broken sandbox was stopped' 0 state stopped

provider stale create stale
expect 'create for the stale pid case' 0 state stopped
sleep 300 &
wrong_pid=$!
sleep 300 &
right_pid=$!
bystanders="$bystanders $wrong_pid $right_pid"
wrong_start=$(start_time_of "$wrong_pid")
right_start=$(start_time_of "$right_pid")
boot=$(cat /proc/sys/kernel/random/boot_id)
printf '%s %s %s %s\n' "$wrong_pid" "$((wrong_start + 1))" "$boot" "$(date +%s)" > "$tmp/sb/stale/leader"
printf '%s %s\n%s %s\n' "$wrong_pid" "$((wrong_start + 1))" "$right_pid" "$right_start" > "$tmp/sb/stale/launched"
provider stale status stale
expect 'status with a recorded pid of another start time' 0 state broken
provider stale stop stale
expect 'stop with a recorded pid of another start time' 0 state stopped
kill -0 "$wrong_pid" 2>/dev/null || fail 'stop signalled a process whose start time differs from the record'
waited=0
while kill -0 "$right_pid" 2>/dev/null && [ "$(start_time_of "$right_pid" 2>/dev/null || true)" = "$right_start" ] && [ "$waited" -lt 30 ]; do
  sleep 0.2
  waited=$((waited + 1))
done
[ "$(start_time_of "$right_pid" 2>/dev/null || true)" != "$right_start" ] || fail 'stop did not signal a recorded process with a matching start time'
provider stale rm stale
expect 'rm of the stale sandbox' 0 state stopped

provider bare create bare
expect 'create for the missing runtime_dir case' 0 state stopped
rm -f "$tmp/sb/bare/runtime_dir"
XDG_RUNTIME_DIR='' sleep 300 &
unrelated_pid=$!
bystanders="$bystanders $unrelated_pid"
sleep 0.3
provider bare rm bare
kill -0 "$unrelated_pid" 2>/dev/null || fail 'rm of a sandbox without a runtime_dir killed a process with an empty XDG_RUNTIME_DIR'
provider bare stop bare
kill -0 "$unrelated_pid" 2>/dev/null || fail 'stop of a sandbox without a runtime_dir killed a process with an empty XDG_RUNTIME_DIR'

provider race create race
expect 'create for the concurrent start case' 0 state stopped
race_runtime=$(cat "$tmp/sb/race/runtime_dir")
race_env="AD_SANDBOX_DIR=$tmp/sb/race"
env "$race_env" sh "$here/provider.sh" start race > "$tmp/race1.out" 2>&1 &
first_start=$!
env "$race_env" sh "$here/provider.sh" start race > "$tmp/race2.out" 2>&1 &
second_start=$!
wait "$first_start" || fail 'the first concurrent start failed'
wait "$second_start" || fail 'the second concurrent start failed'
leaders=0
for environ in $(members_of "$race_runtime"); do
  if tr '\0' ' ' < "${environ%/environ}/cmdline" 2>/dev/null | grep -q '__leader'; then leaders=$((leaders + 1)); fi
done
[ "$leaders" = 1 ] || fail "two concurrent starts left $leaders leaders"
wait_for_state race running
provider race stop race
expect 'stop after the concurrent starts' 0 state stopped
[ -z "$(members_of "$race_runtime")" ] || fail 'a process of the raced sandbox survived stop'
provider race rm race
expect 'rm after the concurrent starts' 0 state stopped

provider hang create hang
expect 'create for the interrupted exec case' 0 state stopped
provider hang start hang
wait_for_state hang running
AD_SANDBOX_DIR=$tmp/sb/hang env sh "$here/provider.sh" exec hang -- hold "$tmp/hold.pid" > "$tmp/hold.out" 2>&1 &
exec_pid=$!
waited=0
while [ ! -s "$tmp/hold.pid" ] && [ "$waited" -lt 50 ]; do sleep 0.2; waited=$((waited + 1)); done
[ -s "$tmp/hold.pid" ] || fail 'the guest command never started'
held_pid=$(cat "$tmp/hold.pid")
kill -0 "$held_pid" 2>/dev/null || fail 'the guest command is not running before the interrupt'
kill -TERM "$exec_pid"
exec_status=0
wait "$exec_pid" || exec_status=$?
[ "$exec_status" != 0 ] || fail 'an interrupted exec exited 0'
waited=0
while kill -0 "$held_pid" 2>/dev/null && [ "$waited" -lt 50 ]; do sleep 0.2; waited=$((waited + 1)); done
! kill -0 "$held_pid" 2>/dev/null || fail 'the guest command survived an interrupted exec'
[ -f "$tmp/sb/hang/launched" ] || fail 'an interrupted exec left no launched record'
provider hang stop hang
provider hang rm hang

provider lonely create lonely
expect 'create for the launched-only case' 0 state stopped
sleep 300 &
orphan_pid=$!
bystanders="$bystanders $orphan_pid"
orphan_start=$(start_time_of "$orphan_pid")
printf '%s %s\n' "$orphan_pid" "$orphan_start" > "$tmp/sb/lonely/launched"
[ ! -e "$(cat "$tmp/sb/lonely/runtime_dir")" ] || fail 'the lonely runtime directory exists before any start'
provider lonely status lonely
expect 'status with a live launched app and no runtime directory' 0 state broken
provider lonely start lonely
expect 'start with a live launched app and no runtime directory' 1 code ACTION_FAILED
provider lonely stop lonely
expect 'stop with a live launched app and no runtime directory' 0 state stopped
waited=0
while [ "$(start_time_of "$orphan_pid" 2>/dev/null || true)" = "$orphan_start" ] && [ "$waited" -lt 30 ]; do sleep 0.2; waited=$((waited + 1)); done
[ "$(start_time_of "$orphan_pid" 2>/dev/null || true)" != "$orphan_start" ] || fail 'stop left a launched app with no runtime directory alive'
provider lonely rm lonely

provider overlap create overlap
expect 'create for the exec during stop case' 0 state stopped
provider overlap start overlap
wait_for_state overlap running
AD_SANDBOX_DIR=$tmp/sb/overlap env sh "$here/provider.sh" exec overlap -- hold "$tmp/overlap.pid" > "$tmp/overlap.out" 2>&1 &
overlap_exec=$!
waited=0
while [ ! -s "$tmp/overlap.pid" ] && [ "$waited" -lt 50 ]; do sleep 0.2; waited=$((waited + 1)); done
[ -s "$tmp/overlap.pid" ] || fail 'the overlapping guest command never started'
provider overlap stop overlap
expect 'stop while an exec runs' 0 state stopped
wait "$overlap_exec" || true
[ ! -e "$tmp/sb/overlap/launched" ] || fail 'an exec that outlived stop wrote a launched record after the session was forgotten'
provider overlap rm overlap

fallback_base=/tmp/ad-$(id -u)
before_runtimes=$(find "$fallback_base" -mindepth 1 2>/dev/null | wc -l)
long_dir=$tmp/sb/$(printf 'r%.0s' $(seq 90))
mkdir -p "$long_dir"
chmod 0500 "$long_dir"
AD_SANDBOX_DIR=$long_dir env sh "$here/provider.sh" create roomy > "$tmp/out" 2> "$tmp/err" || true
chmod 0700 "$long_dir"
after_runtimes=$(find "$fallback_base" -mindepth 1 2>/dev/null | wc -l)
[ "$after_runtimes" = "$before_runtimes" ] || fail 'a create whose settings write failed leaked its fallback runtime directory'

provider guard create guard
expect 'create for the unsafe runtime path case' 0 state stopped
unsafe_base=/tmp/ad-$(id -u)
mkdir -p "$unsafe_base/rt.guard" "$unsafe_base/victim"
chmod 700 "$unsafe_base"
printf 'keep\n' > "$unsafe_base/victim/keep"
printf '%s\n' "$unsafe_base/rt.guard/../victim" > "$tmp/sb/guard/runtime_dir"
provider guard rm guard
[ -f "$unsafe_base/victim/keep" ] || fail 'rm followed a runtime path with .. and deleted another directory'
rm -rf "$unsafe_base/rt.guard" "$unsafe_base/victim"
rmdir "$unsafe_base" 2>/dev/null || true

provider foreign create foreign
expect 'create for the runtime path of another user case' 0 state stopped
foreign_base=/tmp/ad-$(($(id -u) + 1))
[ ! -e "$foreign_base" ] || fail "the test needs $foreign_base to be absent"
mkdir -p "$foreign_base/rt.victim"
printf 'keep\n' > "$foreign_base/rt.victim/keep"
printf '%s\n' "$foreign_base/rt.victim" > "$tmp/sb/foreign/runtime_dir"
provider foreign rm foreign
[ -f "$foreign_base/rt.victim/keep" ] || fail 'rm accepted a runtime path under the fallback base of another user'
rm -rf "$foreign_base"

[ ! -e "$unsafe_base" ] || fail "the test needs $unsafe_base to be absent"
base_target=$tmp/base-target
mkdir -m 755 "$base_target"
ln -s "$base_target" "$unsafe_base"
symlinked_name=$(printf 'symlinked-base-%050d' 0)
provider "$symlinked_name" create "$symlinked_name"
expect 'create with a symlinked fallback runtime base' 1 code ACTION_FAILED
[ "$(stat -c %a "$base_target")" = 755 ] || fail 'create changed the mode of the directory that a symlinked fallback runtime base names'
rm -f "$unsafe_base"

printf '#!/bin/sh\ncase "$*" in *z*) exit 2 ;; esac\nexec /bin/grep "$@"\n' > "$tmp/bin/grep"
chmod 0755 "$tmp/bin/grep"
provider none PATH="$tmp/bin:$PATH" check
expect 'check with a grep that lacks -z' 0 state missing

no_flock=$tmp/no-flock
mkdir "$no_flock"
for program in /usr/local/sbin/* /usr/local/bin/* /usr/sbin/* /usr/bin/* /sbin/* /bin/*; do
  program_name=${program##*/}
  [ "$program_name" != flock ] && [ -x "$program" ] && [ ! -e "$no_flock/$program_name" ] || continue
  ln -s "$program" "$no_flock/$program_name"
done
provider none PATH="$no_flock" check
expect 'check on a host without flock' 0 state missing
grep -q 'flock' "$tmp/out" || fail 'check on a host without flock did not name flock'
provider lockless create lockless
expect 'create for the host without flock case' 0 state stopped
provider lockless PATH="$no_flock" start lockless
expect 'start on a host without flock' 1 code ACTION_FAILED
grep -q 'flock' "$tmp/out" || fail 'start on a host without flock did not name flock'
[ ! -f "$tmp/sb/lockless/leader" ] || fail 'start on a host without flock started a session'
provider lockless rm lockless

long_name=$(printf 'long-sandbox-name-%050d' 0)
provider "$long_name" create "$long_name"
expect 'create with a long sandbox directory' 0 state stopped
long_runtime=$(cat "$tmp/sb/$long_name/runtime_dir")
[ "$(printf '%s' "$long_runtime" | wc -c)" -le 80 ] || fail "the runtime path is over 80 bytes: $long_runtime"
[ "$long_runtime" != "$tmp/sb/$long_name/rt" ] || fail 'a long sandbox path kept the runtime directory inside it'
[ "$(printf '%s' "$tmp/sb/$long_name/rt" | wc -c)" -gt 80 ] || fail 'the long sandbox path is not long enough for this test'
provider "$long_name" start "$long_name"
wait_for_state "$long_name" running
provider "$long_name" stop "$long_name"
expect 'stop of the long sandbox' 0 state stopped
provider "$long_name" rm "$long_name"
expect 'rm of the long sandbox' 0 state stopped
[ ! -e "$long_runtime" ] || fail 'rm left the fallback runtime directory'

if command -v sway >/dev/null 2>&1 && command -v wayland-info >/dev/null 2>&1; then
  provider wl AD_SET_DISPLAY=wayland AD_SET_SIZE=1024x768 create wl
  expect 'create with display wayland' 0 display wayland
  provider wl start wl
  expect 'start of a wayland sandbox' 0 state working
  wait_for_state wl running
  wl_runtime=$(cat "$tmp/sb/wl/runtime_dir")
  wl_socket=$(cat "$tmp/sb/wl/wayland_display")
  grep -qxF "WAYLAND_DISPLAY=$wl_socket" "$tmp/sb/wl/guest.env" || fail 'the guest environment has no private Wayland socket'
  grep -q '^DISPLAY=' "$tmp/sb/wl/guest.env" && fail 'a wayland guest environment holds an X display'
  case $wl_socket in */*) fail "the guest Wayland socket is a path: $wl_socket" ;; esac
  provider wl exec wl -- snapshot
  [ "$status" = 0 ] || fail "wayland exec exit $status"
  grep -qxF "RUNTIME=$wl_runtime" "$tmp/out" || fail 'wayland exec ran outside the sandbox runtime directory'
  grep -qxF 'DISPLAY=' "$tmp/out" || fail 'wayland exec had an X display'
  provider wl WAYLAND_DISPLAY=host-wayland-0 DISPLAY=:77 exec wl -- snapshot
  grep -qxF 'DISPLAY=' "$tmp/out" || fail 'wayland exec let a host X display through'
  compositor_pid=
  for member in $(members_of "$wl_runtime"); do
    member_pid=${member#/proc/}
    member_pid=${member_pid%/environ}
    [ "$(cat "/proc/$member_pid/comm" 2>/dev/null || true)" != "$WAYLAND_COMPOSITOR_NAME" ] || compositor_pid=$member_pid
  done
  [ -n "$compositor_pid" ] || fail 'no compositor process is a member of the wayland sandbox'
  kill -STOP "$compositor_pid"
  provider wl status wl
  [ "$(field state)" != running ] || fail 'a stalled compositor still reported running'
  [ "$(field state)" = working ] || fail "a stalled compositor reported $(field state), expected working"
  kill -CONT "$compositor_pid"
  wait_for_state wl running
  kill -STOP "$compositor_pid"
  provider wl stop wl
  expect 'stop of a wayland sandbox with a stalled compositor' 0 state stopped
  [ -z "$(members_of "$wl_runtime")" ] || fail 'a process of the wayland sandbox survived stop'
  provider wl rm wl
  expect 'rm of the wayland sandbox' 0 state stopped
  for stage in runtime bus a11y display recorded; do kill_creator_at wayland "$stage"; done

  provider flat AD_SET_DISPLAY=x11 create flat
  provider flat AD_SET_WINDOW=on AD_HOST_WAYLAND_DISPLAY=wayland-0 start flat
  expect 'start of an x11 sandbox with a window' 1 code INVALID_ARGS
  provider flat rm flat
  provider nest AD_SET_DISPLAY=wayland create nest
  provider nest AD_SET_WINDOW=on start nest
  expect 'start with a window and no host display' 1 code INVALID_ARGS
  host_rt=$tmp/host-rt
  mkdir -m 0700 "$host_rt"
  printf 'output * resolution 1280x720\nxwayland disable\n' > "$host_rt/host.conf"
  XDG_RUNTIME_DIR=$host_rt WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
    LIBGL_ALWAYS_SOFTWARE=1 sway -c "$host_rt/host.conf" > "$tmp/host-sway.log" 2>&1 &
  bystanders="$bystanders $!"
  host_waited=0
  host_ipc=
  host_socket=
  until [ -n "$host_ipc" ] && [ -n "$host_socket" ]; do
    for host_ipc in "$host_rt"/sway-ipc.*.sock; do [ -S "$host_ipc" ] || host_ipc=; break; done
    for host_socket in "$host_rt"/wayland-[0-9]*; do [ -S "$host_socket" ] || host_socket=; break; done
    host_waited=$((host_waited + 1))
    [ "$host_waited" -lt 200 ] || fail "the host compositor did not start: $(cat "$tmp/host-sway.log")"
    sleep 0.1
  done
  host_views() {
    swaymsg -s "$host_ipc" -t get_tree | grep -c '"type": "con"' || true
  }
  [ "$(host_views)" = 0 ] || fail 'the host compositor already shows a window before the nested start'
  provider nest AD_SET_WINDOW=on AD_HOST_WAYLAND_DISPLAY=${host_socket##*/} AD_HOST_XDG_RUNTIME_DIR=$host_rt AD_HOST_DISPLAY=:77 start nest
  expect 'start of a nested wayland sandbox' 0 state working
  wait_for_state nest running
  nest_waited=0
  until [ "$(host_views)" = 1 ]; do
    nest_waited=$((nest_waited + 1))
    [ "$nest_waited" -lt 100 ] || fail 'the nested compositor did not appear as a window on the host compositor'
    sleep 0.1
  done
  nest_socket=$(cat "$tmp/sb/nest/wayland_display")
  grep -qxF "WAYLAND_DISPLAY=$nest_socket" "$tmp/sb/nest/guest.env" || fail 'the nested guest has no private Wayland socket'
  grep -q 'host-rt\|:77\|AD_HOST' "$tmp/sb/nest/guest.env" && fail 'the nested guest environment holds a host display endpoint'
  grep -q '^DISPLAY=' "$tmp/sb/nest/guest.env" && fail 'the nested guest environment holds an X display'
  provider nest stop nest
  expect 'stop of the nested sandbox' 0 state stopped
  until [ "$(host_views)" = 0 ]; do
    nest_waited=$((nest_waited + 1))
    [ "$nest_waited" -lt 200 ] || fail 'the nested window stayed on the host after stop'
    sleep 0.1
  done
  provider nest rm nest
  expect 'rm of the nested sandbox' 0 state stopped

  if [ -n "${DISPLAY:-}" ] && command -v xwininfo >/dev/null 2>&1; then
    x_windows() {
      xwininfo -root -children | grep -c '^ *0x' || true
    }
    x_before=$(x_windows)
    provider xnest AD_SET_DISPLAY=wayland create xnest
    provider xnest AD_SET_WINDOW=on AD_HOST_DISPLAY="$DISPLAY" AD_HOST_XAUTHORITY="${XAUTHORITY:-}" start xnest
    expect 'start of a wayland sandbox nested in an X display' 0 state working
    wait_for_state xnest running
    [ "$(x_windows)" -gt "$x_before" ] || fail 'the nested compositor did not appear as a window on the host X display'
    grep -q '^DISPLAY=' "$tmp/sb/xnest/guest.env" && fail 'the guest environment of an X-nested sandbox holds an X display'
    provider xnest stop xnest
    expect 'stop of the X-nested sandbox' 0 state stopped
    provider xnest rm xnest
    expect 'rm of the X-nested sandbox' 0 state stopped
    [ "$(x_windows)" = "$x_before" ] || fail 'the X-nested window stayed on the host display after stop'
  fi

  stall=$tmp/stalling-compositor
  cat > "$stall" <<'STALL'
#!/bin/sh
sway "$@" &
stalled_pid=$!
until [ -S "$XDG_RUNTIME_DIR"/wayland-1 ] || [ -S "$XDG_RUNTIME_DIR"/wayland-0 ]; do sleep 0.05; done
kill -STOP "$stalled_pid"
sleep 600
STALL
  chmod 0755 "$stall"
  provider stalled AD_SET_DISPLAY=wayland create stalled
  expect 'create for the stalled compositor' 0 state stopped
  provider stalled WAYLAND_COMPOSITOR=$stall start stalled
  stalled_waited=0
  while [ "$stalled_waited" -lt 30 ]; do
    provider stalled WAYLAND_COMPOSITOR=$stall status stalled
    [ "$(field state)" = running ] && fail 'a compositor that holds its socket and never answers reached running'
    [ "$(field state)" != broken ] || break
    sleep 1
    stalled_waited=$((stalled_waited + 1))
  done
  expect 'status of a stalled compositor' 0 state broken
  provider stalled stop stalled
  expect 'stop of the stalled compositor sandbox' 0 state stopped
  provider stalled rm stalled
  expect 'rm of the stalled compositor sandbox' 0 state stopped
elif [ -n "${CI:-}" ]; then
  fail 'CI needs sway and wayland-info: the display=wayland half of this contract cannot be skipped'
else
  printf 'skip: display=wayland needs sway and wayland-info on this host\n'
fi

for stage in runtime bus a11y display windowmanager recorded; do kill_creator_at x11 "$stage"; done

provider none bogus
expect 'an unknown verb' 1 code INVALID_ARGS
provider none create ''
expect 'create without a name' 1 code INVALID_ARGS

printf 'ok: linux provider contract\n'
