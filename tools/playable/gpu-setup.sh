#!/usr/bin/env bash
# What `blood-client` starts with on a Linux machine without a graphics card: Vulkan in software, and the `wgpu-native`
# library it draws through. It needs both even as a puppet with nothing shown. Run it once; a second run only checks.
set -euo pipefail
need="mesa-vulkan-drivers libvulkan1 unzip"
as=""; [ "$(id -u)" = 0 ] || as=sudo
# shellcheck disable=SC2086
dpkg -s $need >/dev/null 2>&1 || { $as apt-get -qq update; $as apt-get install -y -qq $need >/dev/null; }
wgpu=~/.cache/wgpu-native
if [ ! -f "$wgpu/lib/libwgpu_native.so" ]; then
  zip=$(mktemp)
  curl -fsSL --retry 6 --retry-all-errors https://github.com/gfx-rs/wgpu-native/releases/download/v29.0.1.1/wgpu-linux-x86_64-release.zip -o "$zip"
  mkdir -p "$wgpu"; unzip -q -o "$zip" -d "$wgpu"; rm "$zip"
fi
echo "be0d8270dd9d78e1039eeb413ee21be8a89776a752e56d6b0f57eefbbc2d749c  $wgpu/lib/libwgpu_native.so" | sha256sum -c --quiet
echo "the client can start here"
