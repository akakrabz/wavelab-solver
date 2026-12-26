#!/usr/bin/env bash
# Get NVIDIA's sparse solver (cuDSS, with cuBLAS and nvrtc) for the GPU benchmark.
#
# Downloads 620 MB from PyPI, once, into ~/.cache/wavelab-solver (0.9 GB unpacked). Installs nothing
# else and needs no root, but curl and an NVIDIA driver from version 580. NVIDIA's own licence
# applies to those files and is saved beside them. In the app: `benchmark setup`.
set -euo pipefail

version=cuda13-cudss1.0.0
libs=${XDG_CACHE_HOME:-$HOME/.cache}/wavelab-solver/$version
die() { printf '%s\n' "$1" >&2; exit 1; }

[ "$(uname -sm)" = "Linux x86_64" ] || die "NVIDIA's libraries here are for 64-bit Linux on Intel or AMD."
command -v nvidia-smi >/dev/null || die "nvidia-smi is missing, so there is no NVIDIA driver."
driver=$(nvidia-smi --query-gpu=driver_version --format=csv,noheader | head -n 1) || die "nvidia-smi cannot reach the card: $driver"
[ "${driver%%.*}" -ge 580 ] 2>/dev/null || die "The NVIDIA driver is $driver, but CUDA 13 needs 580 or newer."
if [ -e "$libs/complete" ]; then
  echo "The solver libraries are already in $libs"
  exit 0
fi

# name, size in MB, SHA-256, address
wheels=(
  "cuDSS 161 eabe9dbbc0181b73d2cd36685a0bdfd9f088e8aa11b975519a4553e972240a15 https://files.pythonhosted.org/packages/80/b9/cc0002d9a3ceaece702ecd38c3583282d1280f8fcdc1aa1480ee13fbd542/nvidia_cudss_cu13-1.0.0.35-py3-none-manylinux_2_17_x86_64.whl"
  "cuBLAS 401 f174229685d908a1c98313d1ac6c9acb7e5072d6c8c3830c237deb8ea3789ad8 https://files.pythonhosted.org/packages/04/00/2e4c5fea10635a4c722f5d6e6b854ab6846ece521c0f78c6fe873a84e937/nvidia_cublas-13.11.0.59-py3-none-manylinux1_x86_64.manylinux_2_5_x86_64.whl"
  "nvrtc 59 6aa9dc4ff34175ec50027965859672e10adeab03aecf8b1cf67ca37b2764b313 https://files.pythonhosted.org/packages/8e/1d/dcba3aded6bd4a14f9dea04e701681969a2fdfe59e8e5eeb3c5559dcc294/nvidia_cuda_nvrtc-13.5.79-py3-none-manylinux2010_x86_64.manylinux_2_12_x86_64.whl"
)

unpack() { # wheel, folder: a wheel is a zip file
  if command -v bsdtar >/dev/null; then bsdtar -xf "$1" -C "$2"
  elif command -v unzip >/dev/null; then unzip -q "$1" -d "$2"
  elif command -v python3 >/dev/null; then python3 -m zipfile -e "$1" "$2"
  else die "install unzip to unpack NVIDIA's libraries"; fi
}

command -v curl >/dev/null || die "curl is missing"
echo "Downloading cuDSS, cuBLAS and nvrtc from PyPI (620 MB, once)."
echo "NVIDIA's licence applies to them; you will find it in $libs/licences"
mkdir -p "$libs"
tmp=$(mktemp -d "$libs/download.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
for entry in "${wheels[@]}"; do
  read -r name size sum url <<<"$entry"
  echo "  $name, $size MB"
  curl -fL --retry 3 --progress-bar -o "$tmp/$name.whl" "$url" || die "the download of $name failed"
  echo "$sum  $tmp/$name.whl" | sha256sum --check --status || die "the download of $name is damaged or was changed"
  mkdir "$tmp/$name"
  unpack "$tmp/$name.whl" "$tmp/$name"
  # the communication layers are for clusters
  find "$tmp/$name" -name '*.so*' ! -name '*commlayer*' ! -name 'libnvblas*' ! -name 'libcublasXt*' -exec mv -f -t "$libs" {} +
  mkdir -p "$libs/licences/$name"
  find "$tmp/$name" -ipath '*licen*' -type f -exec cp -f -t "$libs/licences/$name" {} +
  rm -rf "${tmp:?}/$name" "$tmp/$name.whl"
done
touch "$libs/complete"
echo "Saved in $libs"
