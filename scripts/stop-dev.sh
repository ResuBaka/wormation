#!/usr/bin/env bash
# Stop local dev commands, including workers and orphaned Vite instances without a known port.
set -euo pipefail
root=$(pwd -P)
if [[ ! -d /proc/$$ ]] && ! command -v lsof >/dev/null; then
  echo "just dev requires lsof to identify processes in this checkout" >&2
  exit 1
fi

process_dir() {
  if [[ -d /proc/$$ ]]; then
    readlink "/proc/$1/cwd"
  else
    lsof -nP -a -p "$1" -d cwd -Fn | sed -n 's/^n//p'
  fi
}

# Match only the dev entry points, excluding CLI subcommands such as user creation.
dev_dir() {
  case "$1" in
    target/debug/wormation-server|target/debug/wormation-worker|\
    "$root/target/debug/wormation-server"|"$root/target/debug/wormation-worker"|\
    "cargo run -p wormation-server"|"cargo run -p wormation-worker"|\
    *"/cargo run -p wormation-server"|*"/cargo run -p wormation-worker")
      echo "$root" ;;
    node\ */vite/bin/vite.js|*/node\ */vite/bin/vite.js|node\ */.bin/vite|*/node\ */.bin/vite)
      echo "$root/admin-ui" ;;
    *) return 1 ;;
  esac
}

pids=()
while read -r pid command; do
  expected=$(dev_dir "$command") || continue
  [[ $(process_dir "$pid") == "$expected" ]] || continue
  echo "Stopping dev process $pid: $command"
  if kill -TERM "$pid" 2>/dev/null; then
    pids+=("$pid")
  fi
done < <(ps -ww -U "$(id -un)" -o pid=,args= | grep -E 'wormation-(server|worker)|/vite(\.js)?$')

(( ${#pids[@]} )) || exit 0
for attempt in {1..50}; do
  running=false
  for pid in "${pids[@]}"; do
    if kill -0 "$pid" 2>/dev/null; then
      running=true
      break
    fi
  done
  "$running" || exit 0
  sleep 0.1
done

# Recheck identity before forcing a stuck process to exit.
for pid in "${pids[@]}"; do
  command=$(ps -ww -p "$pid" -o args=) || continue
  expected=$(dev_dir "$command") || continue
  [[ $(process_dir "$pid") == "$expected" ]] || continue
  kill -KILL "$pid" 2>/dev/null || true
done
