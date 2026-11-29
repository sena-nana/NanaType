#!/bin/sh
# Fail when NanaType links editor, Steam, P2P, VRChat, or video studio crates
# or features, or when workspace manifests mention them.
#   scripts/check-product-split.sh
set -eu
cd "$(dirname "$0")/.."

fail=0
deps() { cargo tree --locked -q -p "$@" -e normal --prefix none -f '{p}' | sed 's/ .*//' | sort -u; }
features() { cargo tree --locked -q -p "$1" -e features -i "$2" --prefix none 2>/dev/null || true; }
forbid() { # product, what, list
    if [ -n "$3" ]; then
        echo "$1 must not link $2:" >&2
        echo "$3" | sed 's/^/  /' >&2
        fail=1
    fi
}

app=$(deps nanatype)

forbid nanatype "the editor" "$(echo "$app" | grep -x 'nanatype-editor' || true)"
forbid nanatype "package authoring (nanatype-theme/editor)" \
    "$(features nanatype nanatype-theme | grep -F 'feature "editor"' || true)"
forbid nanatype "the editor's strings (nanatype-i18n/editor)" \
    "$(features nanatype nanatype-i18n | grep -F 'feature "editor"' || true)"
forbid nanatype "Steam, P2P or VRChat crates" \
    "$(echo "$app" | grep -xE 'steamworks(-sys)?|nanatype-steam|nanatype-p2p|nanatype-vrchat' || true)"
forbid nanatype "the video studio DLC" \
    "$(echo "$app" | grep -xE 'nanatype-(studio|subtitle|video)' || true)"

forbid workspace "editor, Steam, P2P, VRChat or studio crates in Cargo.toml" \
    "$(grep -nE 'nanatype-(steam|p2p|vrchat|editor|studio|subtitle|video)|steamworks' Cargo.toml app/Cargo.toml || true)"

if [ "$fail" = 0 ]; then
    echo "Product split holds: NanaType $(echo "$app" | wc -l | tr -d ' ') crates."
fi
exit "$fail"
