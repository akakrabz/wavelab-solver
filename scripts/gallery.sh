#!/usr/bin/env bash
# Make the still pictures of docs/gallery.md:  scripts/gallery.sh [NAME ...]
# Each comes from examples/gallery/NAME.txt and lands in docs/img/gallery; without a NAME, all are made.
# WAVELAB names the program (default: the release build). pngquant, if there, makes the files smaller.
set -euo pipefail

root=$(realpath "$(dirname "$0")/..")
app=$(realpath -m -- "${WAVELAB:-$root/target/release/wavelab-solver}")
[ -x "$app" ] || { echo "There is no program $app. Build it, or name one: WAVELAB=FILE $0" >&2; exit 1; }
[ $# -gt 0 ] || { files=("$root"/examples/gallery/*.txt); set -- "${files[@]}"; }

cd "$root/docs/img/gallery" # the command files write their picture into the folder they are run in
for file; do
  name=$(basename "$file" .txt)
  "$app" --run "$root/examples/gallery/$name.txt" >/dev/null
  if command -v pngquant >/dev/null; then
    pngquant --speed 1 --force --skip-if-larger --ext .png "$name.png" || true # 98: it would not get smaller
  fi
  echo "$name.png, $(($(stat -c %s "$name.png") / 1000)) kB"
done
