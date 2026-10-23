#!/usr/bin/env bash
# Builds Farol.app over Tessela.app (tessela's packaging/macos): the core in
# Contents/Helpers, the project (tessela.toml, src, adwaita-shell's kit) in
# Contents/Resources/project, and no runner of its own.
#
#   packaging/macos/farol-app.sh [--out DIR]   (default: ../tessela/target/macos)
#
# Expects the sibling checkouts ../tessela and ../adwaita-shell, and
# Tessela.app built in --out (tessela/packaging/macos/tessela-app.sh).
# CODESIGN_IDENTITY: as for tessela's scripts (the same identity for both).
# The Phosphor-Fill font is not bundled: install it as for a checkout.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
tessela="$(cd "$root/../tessela" && pwd)"
kit="$(cd "$root/../adwaita-shell/kit" && pwd)"
out="$tessela/target/macos"
[[ "${1:-}" == "--out" ]] && out="$2"

cargo build --release --manifest-path "$root/core/Cargo.toml"

build="$out/Farol.build"
stage="$build/project"
rm -rf "$build"
mkdir -p "$stage"
cp -R "$root/tessela.toml" "$root/src" "$stage/"
cp -R "$kit" "$stage/kit"
# The service is the bundle's helper, the kit the copy above.
sed -i '' \
    -e 's|^command = \["core/target/release/farol"\]$|command = ["../../Helpers/farol"]|' \
    -e 's|^themes = \["../adwaita-shell/kit/theme.toml"\]$|themes = ["kit/theme.toml"]|' \
    -e 's|^kit = "../adwaita-shell/kit"$|kit = "kit"|' \
    "$stage/tessela.toml"
grep -q '^command = \["../../Helpers/farol"\]$' "$stage/tessela.toml"
if grep -q '\.\./adwaita-shell' "$stage/tessela.toml"; then
    echo "farol-app.sh: tessela.toml still points at ../adwaita-shell" >&2
    exit 1
fi

# The icon, from the Flatpak's svg; without Quick Look, no icon.
icon=()
iconset="$build/Farol.iconset"
rm -rf "$iconset" && mkdir -p "$iconset"
if qlmanage -t -s 1024 -o "$iconset" "$root/packaging/flatpak/io.github.fuleco.Farol.svg" >/dev/null 2>&1; then
    png="$iconset/io.github.fuleco.Farol.svg.png"
    for s in 16 32 128 256 512; do
        sips -z $s $s "$png" --out "$iconset/icon_${s}x${s}.png" >/dev/null
        sips -z $((s * 2)) $((s * 2)) "$png" --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
    done
    rm "$png"
    iconutil -c icns -o "$build/Farol.icns" "$iconset"
    icon=(--icon "$build/Farol.icns")
fi

"$tessela/packaging/macos/app.sh" --name Farol --id io.github.fuleco.Farol --agent \
    --project "$stage" --helper "$root/core/target/release/farol" ${icon[@]+"${icon[@]}"} --out "$out"
