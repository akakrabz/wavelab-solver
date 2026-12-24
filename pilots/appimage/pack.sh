#!/usr/bin/env bash
# Pack a Rust + egui program as one AppImage. Tried with Wavelab, which uses the toolkit planned here.
# Usage: pack.sh /path/to/wavelab-checkout      (makes build/Wavelab-x86_64.AppImage)
# Needs cargo and curl. Downloads appimagetool and the AppImage runtime from github.com/AppImage.
set -euo pipefail
src=$(realpath "${1:?give the path of a wavelab checkout}")
here=$(dirname "$(realpath "$0")"); out="$here/build"; app="$out/App"
mkdir -p "$app/usr/bin"
cargo build --release --manifest-path "$src/Cargo.toml" -p wavelab
install -m 755 "${CARGO_TARGET_DIR:-$src/target}/release/wavelab" "$app/usr/bin/wavelab"
strip "$app/usr/bin/wavelab"
ln -sf usr/bin/wavelab "$app/AppRun"
cat > "$app/wavelab.desktop" <<'D'
[Desktop Entry]
Type=Application
Name=Wavelab
Exec=wavelab
Icon=wavelab
Categories=Science;Education;
Terminal=false
D
cat > "$app/wavelab.svg" <<'S'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="12" fill="#17324d"/><path d="M8 32c6-20 12-20 16 0s10 20 16 0 10-20 16 0" fill="none" stroke="#7fd1ff" stroke-width="5" stroke-linecap="round"/></svg>
S
gh=https://github.com/AppImage
[ -s "$out/appimagetool" ] || curl -fL -o "$out/appimagetool" "$gh/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
[ -s "$out/runtime" ] || curl -fL -o "$out/runtime" "$gh/type2-runtime/releases/download/continuous/runtime-x86_64"
chmod +x "$out/appimagetool"
# --appimage-extract-and-run: works without FUSE, for example in a container
ARCH=x86_64 "$out/appimagetool" --appimage-extract-and-run --runtime-file "$out/runtime" "$app" "$out/Wavelab-x86_64.AppImage"
echo "Made $out/Wavelab-x86_64.AppImage"
objdump -T "$app/usr/bin/wavelab" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1 | sed 's/^/Oldest C library it runs on: /'
