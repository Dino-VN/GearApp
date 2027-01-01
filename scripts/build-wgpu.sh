#!/bin/sh
# wgpu-native as in install-linux-deps.sh, but one that reserves graphics memory in small blocks: the one GitHub has for
# download takes some 190 MB at once, of which GearApp uses a small part. It has no setting for that; versions after
# v29.0.1.1 will (WGPUDeviceExtras.memoryHints), and then this file can go once Blood's ui asks for it.
#   sh scripts/build-wgpu.sh <where to put libwgpu_native.so>     needs git, clang and cargo; takes a few minutes
set -eu
out=${1:?where to put libwgpu_native.so}
tag=v29.0.1.1
commit=6aed50955d934ac36049ba8d002034841633ae02
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
git -c advice.detachedHead=false clone -q --depth 1 -b "$tag" --recurse-submodules --shallow-submodules https://github.com/gfx-rs/wgpu-native "$dir/src"
[ "$(git -C "$dir/src" rev-parse HEAD)" = "$commit" ] || { echo "$tag is another commit than before" >&2; exit 1; }
[ "$(grep -c 'memory_hints: Default::default(),' "$dir/src/src/conv.rs")" = 1 ] || { echo "the place to change is gone" >&2; exit 1; }
sed -i 's/memory_hints: Default::default(),/memory_hints: wgt::MemoryHints::MemoryUsage,/' "$dir/src/src/conv.rs"
(cd "$dir/src" && WGPU_NATIVE_VERSION="$tag" CARGO_TARGET_DIR="$dir/target" cargo build --release --locked)
mkdir -p "$(dirname "$out")"
strip -s -o "$out" "$dir/target/release/libwgpu_native.so"
