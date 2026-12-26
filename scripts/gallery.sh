#!/bin/sh
# Makes the pictures of docs/gallery.md again:  scripts/gallery.sh [NAME ...]
# Each comes from a command file in examples/gallery and lands in docs/img/gallery.
# WAVELAB names the program (default: the release build). pngquant, if there, makes the files smaller.
set -e
cd "$(dirname "$0")/.."
root=$PWD
app=${WAVELAB:-$root/target/release/wavelab-solver}
[ $# -gt 0 ] || set -- $(cd examples/gallery && ls *.txt | sed 's/\.txt$//')
mkdir -p docs/img/gallery
cd docs/img/gallery
for name; do
  "$app" --run "$root/examples/gallery/$name.txt" >/dev/null
  if command -v pngquant >/dev/null; then
    pngquant --speed 1 --force --skip-if-larger --ext .png "$name.png" || true
  fi
  echo "$name.png  $(($(wc -c <"$name.png") / 1000)) kB"
done
