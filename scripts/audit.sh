#!/usr/bin/env bash
# Run from the repository root with cargo-audit installed.
set -euo pipefail

# bevy_egui enables ruzstd transitively. In bevy_image 0.18.1 the only use
# (src/ktx2.rs) is compiled out if zstd_c is enabled. Reassess on upgrades.
# Only allow this advisory when that is the sole dependency on both targets.
exception=()
if grep -qx 'name = "ruzstd"' Cargo.lock; then
    for platform in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc; do
        tree=$(cargo tree --locked --target "$platform" --prefix none --depth 1 -i ruzstd --format '{p} [{f}]')
        echo "$tree"
        if [[ $(wc -l <<< "$tree") != 2 ]] ||
           ! grep -Eq '^bevy_image v0\.18\.1 \[([^,]+,)*zstd_c(,|\])' <<< "$tree"; then
            echo 'Unexpected ruzstd dependency. Review RUSTSEC-2026-0344.' >&2
            exit 1
        fi
    done
    echo 'RUSTSEC-2026-0344 applies to the disabled decoder. See scripts/audit.sh.'
    exception=(--ignore RUSTSEC-2026-0344)
fi
cargo audit "${exception[@]}" "$@"
