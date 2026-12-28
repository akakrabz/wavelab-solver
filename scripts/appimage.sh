#!/usr/bin/env bash
# Build Wavelab Solver and pack it as build/Wavelab_Solver-x86_64.AppImage and as a plain .tar.gz.
# Usage: scripts/appimage.sh [--glibc 2.28 | --binary FILE]
# Needs cargo, curl and binutils. Works without FUSE, for example in a container.
#
# A program needs the C library of the system that built it, or a newer one. --glibc builds for
# an older one: 2.28 is that of RHEL 8, and what the releases use. It needs two more tools:
#   cargo install cargo-zigbuild && pip install ziglang
# --binary packs a program that is there already.
#
# The program links only the C library. egui opens the rest when it starts, and
# every desktop has these; they must match the graphics driver and the display,
# so they are never packed. If one is missing the app names its package
# (crates/app/src/libraries.rs; keep both lists the same):
#   Wayland  libwayland-client libwayland-egl libxkbcommon libEGL
#   X11      libX11 libX11-xcb libXcursor libXi libxkbcommon libxkbcommon-x11 libGL (or libEGL)
# To mount itself the AppImage needs fusermount3 from the package fuse3, which
# desktops have for xdg-desktop-portal. Without it: --appimage-extract-and-run
set -euo pipefail

linked_ok=" libc.so.6 libm.so.6 libdl.so.2 libpthread.so.0 librt.so.1 libgcc_s.so.1 ld-linux-x86-64.so.2 "

# To update: take a newer release of each and put in the sha256sum of its file.
github=https://github.com/AppImage
tool_version=1.9.1
tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
runtime_version=20251108
runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

fail() { echo "appimage.sh: $*" >&2; exit 1; }

binary=
old=
while [ $# -gt 0 ]; do
  case $1 in
    --binary) [ $# -ge 2 ] || fail "--binary needs a file"; binary=$(realpath -- "$2"); shift 2 ;;
    --glibc) [ $# -ge 2 ] || fail "--glibc needs a version, such as 2.28"; old=$2; shift 2 ;;
    -h|--help) sed -n '2,10s/^# \{0,1\}//p' "$0"; exit ;;
    *) fail "unknown option $1; try --help" ;;
  esac
done
cd "$(dirname "$(realpath "$0")")/.."
for need in curl readelf sha256sum; do
  command -v "$need" >/dev/null || fail "$need is not installed"
done

if [ -z "$binary" ] && [ -n "$old" ]; then
  target=x86_64-unknown-linux-gnu
  command -v cargo-zigbuild >/dev/null || fail "--glibc needs: cargo install cargo-zigbuild && pip install ziglang"
  cargo zigbuild --release --locked -p wavelab-solver --target "$target.$old"
  binary=${CARGO_TARGET_DIR:-target}/$target/release/wavelab-solver
elif [ -z "$binary" ]; then
  cargo build --release --locked -p wavelab-solver
  binary=${CARGO_TARGET_DIR:-target}/release/wavelab-solver
fi
[ -f "$binary" ] || fail "there is no file $binary"

header=$(readelf -h "$binary" 2>/dev/null) || fail "$binary is not a Linux program"
grep -q 'Machine:.*X86-64' <<<"$header" || fail "$binary is not built for x86-64"
extra=
for lib in $(readelf -d "$binary" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
  [[ $linked_ok == *" $lib "* ]] || extra+=" $lib"
done
[ -z "$extra" ] || fail "$binary links$extra, which may be missing on other systems.
Open it at run time instead, or link it statically."
# weak ones do not count: Rust looks for newer functions and goes on without
glibc=$(readelf -V "$binary" | sed -n 's/.*Name: \(GLIBC_[0-9.]*\) *Flags: none.*/\1/p' | sort -V | tail -1)
newest=$(printf '%s\n' "${glibc#GLIBC_}" "$old" | sort -V | tail -1)
[ -z "$old" ] || [ "$newest" = "$old" ] || fail "$binary needs $glibc, newer than $old"

# the folder that becomes the image
out=build
app=$out/AppDir
image=$out/Wavelab_Solver-x86_64.AppImage
rm -rf "$app" "$image"
name=wavelab-solver
id=$(sed -n 's:.*<id>\(.*\)</id>.*:\1:p' packaging/$name.metainfo.xml)
install -Dm755 "$binary" "$app/usr/bin/$name"
install -Dm644 packaging/$name.desktop "$app/usr/share/applications/$name.desktop"
install -Dm644 packaging/$name.svg "$app/usr/share/icons/hicolor/scalable/apps/$name.svg"
install -Dm644 packaging/$name.png "$app/usr/share/icons/hicolor/256x256/apps/$name.png"
install -Dm644 packaging/$name-mime.xml "$app/usr/share/mime/packages/$name.xml"
install -Dm644 packaging/$name.metainfo.xml "$app/usr/share/metainfo/$id.metainfo.xml"
ln -s usr/bin/$name "$app/AppRun"
ln -s usr/share/applications/$name.desktop "$app/$name.desktop"
ln -s usr/share/icons/hicolor/scalable/apps/$name.svg "$app/$name.svg"
ln -s usr/share/icons/hicolor/256x256/apps/$name.png "$app/.DirIcon"

fetch() { # file, address, checksum
  if [ ! -s "$1" ]; then
    mkdir -p "$(dirname "$1")"
    curl -fL --retry 3 -sS -o "$1.part" "$2" || fail "could not download $2"
    mv "$1.part" "$1"
  fi
  if ! echo "$3  $1" | sha256sum --check --quiet >/dev/null 2>&1; then
    rm -f "$1"
    fail "$2 is not the file this script expects; it was deleted. Run again, or see the top of the script."
  fi
}
tool=$out/tools/appimagetool-$tool_version
runtime=$out/tools/runtime-$runtime_version
fetch "$tool" "$github/appimagetool/releases/download/$tool_version/appimagetool-x86_64.AppImage" "$tool_sha"
fetch "$runtime" "$github/type2-runtime/releases/download/$runtime_version/runtime-x86_64" "$runtime_sha"
chmod +x "$tool"
# the metainfo file is checked in CI; appimagetool looks for its older name
ARCH=x86_64 "$tool" --appimage-extract-and-run --no-appstream --runtime-file "$runtime" "$app" "$image" >"$out/appimagetool.log" 2>&1 ||
  { cat "$out/appimagetool.log" >&2; fail "appimagetool failed"; }

# the bare program, for places where an AppImage cannot mount itself
plain=$out/wavelab-solver-x86_64.tar.gz
stage=$out/plain/wavelab-solver
rm -rf "$out/plain" "$plain"
install -Dm755 "$binary" "$stage/wavelab-solver"
install -Dm644 LICENSE "$stage/LICENSE"
tar -C "$out/plain" --sort=name --owner=0 --group=0 --numeric-owner --mtime=@"$(git log -1 --format=%ct 2>/dev/null || date +%s)" \
  -c wavelab-solver | gzip -9n >"$plain"
rm -rf "$out/plain"

echo "Made $image, $(du -h --apparent-size "$image" | cut -f1)"
echo "Made $plain, $(du -h --apparent-size "$plain" | cut -f1)"
echo "Oldest C library it runs on: ${glibc:-any}"
