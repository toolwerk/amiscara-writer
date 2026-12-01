#!/usr/bin/env bash
# Baut writer-ffi als XCFramework (Apple Silicon) und erzeugt die Swift-Bindings
# für die Mac-App in apps/AmiscaraWriter/Generated (nicht eingecheckt).
# Aufruf: scripts/build-ffi.sh [debug|release]   (Standard: release)
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "build-ffi.sh läuft nur auf macOS." >&2
    exit 1
fi

PROFILE="${1:-release}"
case "$PROFILE" in
    debug) CARGO_PROFILE_FLAG=() ;;
    release) CARGO_PROFILE_FLAG=(--release) ;;
    *)
        echo "build-ffi.sh: unbekanntes Profil '$PROFILE' (erlaubt: debug, release)." >&2
        exit 1
        ;;
esac

ROOT="$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
export PATH="$HOME/.cargo/bin:$PATH"

TARGET=aarch64-apple-darwin
OUT="$ROOT/apps/AmiscaraWriter/Generated"
WORK="$ROOT/target/ffi"
LIB="$ROOT/target/$TARGET/$PROFILE/libwriter_ffi.a"

# Ohne die Einstellungen eines Xcode-Builds, aber mit dem macOS-SDK als
# SDKROOT: In der Bauphase von Xcode liegt clang der Toolchain direkt im PATH,
# ohne SDKROOT fänden Crates mit C-Anteil keine Header.
MACOS_SDK="$(env -u SDKROOT xcrun --sdk macosx --show-sdk-path)"
cargo_clean_env() { env -u MACOSX_DEPLOYMENT_TARGET SDKROOT="$MACOS_SDK" cargo "$@"; }

cargo_clean_env build -q --locked -p writer-ffi --target "$TARGET" \
    ${CARGO_PROFILE_FLAG[@]+"${CARGO_PROFILE_FLAG[@]}"}

rm -rf "$WORK"
mkdir -p "$WORK/swift" "$WORK/headers"
cargo_clean_env run -q --locked -p uniffi-bindgen -- generate --library "$LIB" \
    --language swift --out-dir "$WORK/swift"

cp "$WORK"/swift/*.h "$WORK/headers/"
cp "$WORK/swift/writer_ffiFFI.modulemap" "$WORK/headers/module.modulemap"

STAMP="$({ shasum "$LIB"; cat "$WORK"/headers/*; } | shasum | cut -d' ' -f1)"
if [[ -f "$OUT/.ffi-stamp" && "$(cat "$OUT/.ffi-stamp")" == "$STAMP" &&
    -d "$OUT/WriterFFI.xcframework" && -f "$OUT/writer_ffi.swift" ]]; then
    echo "unchanged"
else
    mkdir -p "$OUT"
    rm -rf "$OUT/.new"
    trap 'rm -rf "$OUT/.new"' EXIT
    mkdir -p "$OUT/.new"
    xcodebuild -create-xcframework -library "$LIB" -headers "$WORK/headers" \
        -output "$OUT/.new/WriterFFI.xcframework" >/dev/null
    rm -rf "$OUT/WriterFFI.xcframework"
    mv "$OUT/.new/WriterFFI.xcframework" "$OUT/WriterFFI.xcframework"
    rmdir "$OUT/.new"
    cmp -s "$WORK/swift/writer_ffi.swift" "$OUT/writer_ffi.swift" ||
        cp "$WORK/swift/writer_ffi.swift" "$OUT/writer_ffi.swift"
    echo "$STAMP" >"$OUT/.ffi-stamp"
fi

echo "writer-ffi ($PROFILE) -> apps/AmiscaraWriter/Generated"
