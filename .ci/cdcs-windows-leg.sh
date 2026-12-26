#!/usr/bin/env bash
# The Windows leg of the cdcs release (.ci/release.toml): the executable of the draft, run in our offline Windows clone.
# A job of the label `windows` runs on Linux and owns that clone; `vm-win` (in its PATH) puts files on the clone's share
# (VM_WIN_SHARE) and runs a script there. No model is loaded. Nothing is built and nothing added to the release.
set -euo pipefail
: "${CIDR_RELEASE_IN:?run by cidr release leg run}" "${CIDR_RELEASE_VERSION:?}"
: "${VM_WIN_SHARE:?the job of the label windows has it; the release tool must hand it through to the leg}"
command -v vm-win >/dev/null || { echo "vm-win is not in PATH: not a job of the label windows" >&2; exit 2; }
exe=$CIDR_RELEASE_IN/cdcs-v${CIDR_RELEASE_VERSION}-x86_64-pc-windows-gnullvm.exe
[ -f "$exe" ] || { echo "the draft holds no ${exe##*/}" >&2; exit 1; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -- "$exe" "$work/cdcs.exe"
printf '%s' "$CIDR_RELEASE_VERSION" > "$work/cdcs-version.txt"
vm-win put "$work/cdcs.exe" "$work/cdcs-version.txt"
vm-win run "$(dirname -- "$0")/cdcs-windows-check.ps1"
