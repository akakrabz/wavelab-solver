#!/bin/sh
# Makes the pictures of the demos:  scripts/demos.sh [NAME ...]
# Each comes from demos/TAB/NAME.txt and lands in docs/img/demos/TAB-NAME.png.
# NAME is a demo (stub, smith-stub, smith/stub or its file) or a tab for all of its demos; without one, all are made.
# A line `# Picture: 1200x900 light 2` in the demo sets pixels, theme and zoom, in any order; else 1200x800 dark 1.5.
# WAVELAB names the program (default: the release build). pngquant, if there, makes the files smaller.
cd "$(dirname "$0")/.." || exit 1
root=$PWD
app=${WAVELAB:-$root/target/release/wavelab-solver}
if ! [ -x "$app" ]; then
  echo "There is no program at $app. Build it, or name one: WAVELAB=/path/to/wavelab-solver $0" >&2
  exit 1
fi
work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT
trap 'exit 130' INT TERM

files() {
  if [ $# -eq 0 ]; then
    find demos -mindepth 2 -name '*.txt' | sort
    return
  fi
  for name; do
    if [ -d "demos/$name" ]; then
      find "demos/$name" -name '*.txt' | sort
      continue
    fi
    found=
    for f in "$name" demos/*/"$name.txt" "demos/$name.txt" "demos/$(echo "$name" | sed 's/-/\//').txt"; do
      [ -f "$f" ] && found=$f && break
    done
    if [ -n "$found" ]; then echo "$found"; else echo "There is no demo $name." >&2; echo missing; fi
  done
}

bad=0
wrong() { echo "$file: $1" >&2; bad=1; }
mkdir -p docs/img/demos
for file in $(files "$@"); do
  if [ "$file" = missing ]; then bad=1; continue; fi
  name=$(basename "$file" .txt)
  tab=$(basename "$(dirname "$file")")
  out=docs/img/demos/$tab-$name.png

  sed -n 1p "$file" | grep -q '^# [^ ]' || wrong "line 1 must be the title: # Title in at most 7 words"
  sed -n 2p "$file" | grep -q '^# See: [^ ]' || wrong "line 2 must begin with '# See: '"
  sed -n 3p "$file" | grep -q '^# Try: [^ ]' || wrong "line 3 must begin with '# Try: '"
  [ "$(sed -n '1s/^# //p' "$file" | wc -w)" -le 7 ] || wrong "the title has more than 7 words"
  if grep -Eq '^ *(picture|shot) ' "$file"; then
    wrong "it has a line 'picture': take it out, this script adds one"
    continue
  fi
  # the app carries the demos in itself: there is no file beside them, and none may be written
  if grep -En '^ *(load|save|import|export|run|record|log|folder|demo|restore|benchmark|quit)( |$)' "$file" >&2; then
    wrong "this command has no place in a demo"
  fi

  size=1200x800 theme=dark zoom=1.5
  for word in $(sed -n 's/^# Picture: *//p' "$file" | head -n 1); do
    case $word in
      dark | light) theme=$word ;;
      [0-9]*x[0-9]*) size=$word ;;
      [0-9]*) zoom=$word ;;
      *) wrong "'$word' in the line '# Picture:' is no size, theme or zoom" ;;
    esac
  done
  points=$(echo "$size $zoom" | awk '{ split($1, side, "x"); printf "%.4fx%.4f", side[1] / $2, side[2] / $2 }')

  { cat "$file"; printf '\ntheme %s\npicture "%s" %s %s --replace\n' "$theme" "$work/a.png" "$points" "$zoom"; } >"$work/a.txt"
  rm -f "$work/a.png"
  if ! "$app" --run "$work/a.txt" >"$work/said" 2>&1 || ! [ -f "$work/a.png" ]; then
    wrong "the program says:"
    sed 's/^/  /' "$work/said" >&2
    continue
  fi
  if command -v pngquant >/dev/null; then
    pngquant --speed 1 --force --skip-if-larger --ext .png "$work/a.png" || true
  fi
  mv "$work/a.png" "$out"
  echo "$out  $(($(wc -c <"$out") / 1000)) kB"
done
exit $bad
