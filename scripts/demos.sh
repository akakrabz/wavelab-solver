#!/usr/bin/env bash
# Make the pictures of the demos:  scripts/demos.sh [NAME ...]
# Each comes from demos/TAB/NAME.txt and lands in docs/img/demos/TAB-NAME.png. NAME is a demo, or a folder in demos/ for
# all of its demos; without one, all are made. Goes on after a demo that fails, and then ends with exit code 1.
# A line `# Picture: 1200x900 light 2` in the demo sets pixels, theme and zoom, in any order; else 1200x800 dark 1.5.
# WAVELAB names the program (default: the release build). pngquant, if there, makes the files smaller.
set -euo pipefail
shopt -s nullglob

root=$(realpath "$(dirname "$0")/..")
app=$(realpath -m -- "${WAVELAB:-$root/target/release/wavelab-solver}")
[ -x "$app" ] || { echo "There is no program $app. Build it, or name one: WAVELAB=FILE $0" >&2; exit 1; }
cd "$root"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

bad=0
files=()
[ $# -gt 0 ] || files=(demos/*/*.txt)
for name; do
  found=(demos/"$name"/*.txt demos/*/"$name".txt)
  [ ${#found[@]} -gt 0 ] || { echo "There is no demo $name." >&2; bad=1; }
  files+=("${found[@]}")
done

mkdir -p docs/img/demos
for file in "${files[@]}"; do
  size=1200x800 theme=dark zoom=1.5
  read -ra words <<<"$(sed -n 's/^# Picture: *//p' "$file")"
  for word in "${words[@]}"; do
    case $word in
      dark | light) theme=$word ;;
      *x*) size=$word ;;
      *) zoom=$word ;;
    esac
  done
  points=$(awk -v w="${size%x*}" -v h="${size#*x}" -v z="$zoom" 'BEGIN { printf "%.4fx%.4f", w / z, h / z }')

  picture=$work/$(basename "$file" .txt).png
  { cat "$file"; printf '\ntheme %s\npicture "%s" %s %s\n' "$theme" "$picture" "$points" "$zoom"; } >"$work/steps.txt"
  if ! "$app" --run "$work/steps.txt" >"$work/said" 2>&1; then
    echo "$file:" >&2
    sed 's/^/  /' "$work/said" >&2
    bad=1
    continue
  fi
  if command -v pngquant >/dev/null; then
    pngquant --speed 1 --force --skip-if-larger --ext .png "$picture" || true # 98: it would not get smaller
  fi
  out=${file#demos/}
  out=docs/img/demos/${out/\//-}
  out=${out%.txt}.png
  mv "$picture" "$out"
  echo "$out, $(($(stat -c %s "$out") / 1000)) kB"
done
exit "$bad"
