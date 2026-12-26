#!/usr/bin/env bash
# Is the graphics card worth using for field solving?
#
#   scripts/gpu-bench.sh           about a minute, up to about 2 GB on the card
#   scripts/gpu-bench.sh --quick   a few seconds, to see that it works
#   scripts/gpu-bench.sh --full    up to about a million unknowns, 8 GB card or larger
#   scripts/gpu-bench.sh --help    all options
#
# Needs cargo, curl and an NVIDIA driver from version 580. The first run downloads cuDSS and cuBLAS
# from PyPI (620 MB, 0.9 GB unpacked) into ~/.cache/wavelab-solver. It installs nothing else and
# needs no root. NVIDIA's own licence applies to those files and is saved beside them.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
version=cuda13-cudss1.0.0
libs=${WAVELAB_CUDA_LIBS:-$here/.nvidia/$version} # a copy inside the project wins
[ -n "${WAVELAB_CUDA_LIBS:-}" ] || [ -e "$libs/complete" ] || libs=${XDG_CACHE_HOME:-$HOME/.cache}/wavelab-solver/$version
die() { printf 'gpu-bench: %s\n' "$1" >&2; exit 1; }

for arg in "$@"; do
  case $arg in
    -h|--help|--cpu-only) card=no ;;
    --libs|--libs=*) die "set WAVELAB_CUDA_LIBS=/folder instead of --libs" ;;
  esac
done

command -v cargo >/dev/null || die "cargo is missing. Install Rust from https://rustup.rs"
if [ "${card:-yes}" = yes ] && [ -z "${WAVELAB_CUDA_LIBS:-}" ] && [ ! -e "$libs/complete" ]; then
  "$here/scripts/gpu-libs.sh" || die "no libraries for the card. --cpu-only times the processor alone."
fi

cargo build --release --quiet --locked --manifest-path "$here/Cargo.toml" -p gpu-bench
bin=${CARGO_TARGET_DIR:-$here/target}/release/gpu-bench
[ "${card:-yes}" = yes ] || exec "$bin" "$@"

mkdir -p "$here/results"
out=$here/results/gpu-bench-$(date +%Y%m%d-%H%M%S)
status=0
"$bin" --libs "$libs" --json "$out.json" "$@" | tee "$out.txt" || status=$?
echo
echo "Saved $out.txt and .json"
exit "$status"
