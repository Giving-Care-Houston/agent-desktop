#!/usr/bin/env bash
set -euo pipefail

VERSION="1.8.0"
SHA256="05d7411488abe0abaa2a9f6c8cbb2a1cfa5003e25775b3b8e4c80999bb32f63e"
URL="https://github.com/tlaplus/tlaplus/releases/download/v${VERSION}/tla2tools.jar"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SPEC_DIR="$ROOT/specs/linux"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/agent-desktop-specs"
JAR="$CACHE/tla2tools-$VERSION.jar"

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

mkdir -p "$CACHE"
if [ ! -f "$JAR" ] || [ "$(sha256_of "$JAR")" != "$SHA256" ]; then
  tmp="$(mktemp "$CACHE/download.XXXXXX")"
  curl -fsSL -o "$tmp" "$URL"
  if [ "$(sha256_of "$tmp")" != "$SHA256" ]; then
    echo "tla2tools.jar $VERSION failed the sha256 check" >&2
    exit 1
  fi
  mv "$tmp" "$JAR"
fi

META="$(mktemp -d)"
trap 'rm -rf "$META"' EXIT
cp "$SPEC_DIR"/*.tla "$SPEC_DIR"/*.cfg "$META/"

module_of() {
  local cfg="$1" best="" mod
  for tla in "$SPEC_DIR"/*.tla; do
    mod="$(basename "$tla" .tla)"
    case "$cfg" in "$mod"*) [ "${#mod}" -gt "${#best}" ] && best="$mod" ;; esac
  done
  echo "$best"
}

run_tlc() {
  (cd "$META" && java -XX:+UseParallelGC -cp "$JAR" tlc2.TLC -workers 2 -config "$1.cfg" -metadir "$META/states-$1" "$2.tla" 2>&1)
}

status=0
for cfg_path in "$SPEC_DIR"/*.cfg; do
  cfg="$(basename "$cfg_path" .cfg)"
  mod="$(module_of "$cfg")"
  expect="$(sed -n 's/^\\\* expect: //p' "$cfg_path" | head -n 1)"
  if [ -z "$mod" ] || [ -z "$expect" ]; then
    echo "FAIL $cfg: no module or no expectation (add a '\\* expect: pass' or '\\* expect: violate <Name>' first line)"
    status=1
    continue
  fi
  out="$(run_tlc "$cfg" "$mod" || true)"
  if [ "$expect" = "pass" ]; then
    if grep -q "Model checking completed. No error has been found." <<<"$out"; then
      echo "ok   $cfg: $(grep -E '^[0-9]+ states generated' <<<"$out" | head -1)"
    else
      echo "FAIL $cfg: expected no error"; echo "$out" | tail -25; status=1
    fi
  else
    name="${expect#violate }"
    if grep -qE "Error: (Invariant|Action property) $name is violated" <<<"$out"; then
      echo "ok   $cfg: violates $name as expected"
    else
      echo "FAIL $cfg: expected $name to be violated"; echo "$out" | tail -25; status=1
    fi
  fi
done
exit "$status"
