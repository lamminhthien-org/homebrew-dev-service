#!/bin/sh
set -eu

usage() {
    cat <<'EOF'
Usage: sh scripts/build-app.sh [--arch arm64|x86_64|universal] [--sign "Developer ID Application: Name (TEAMID)"] [--notarize-profile PROFILE]

Build a universal macOS 13+ app and DMG in a new directory under dist/.
--arch selects arm64, x86_64, or universal; the default is universal.
Without --sign the app and DMG are not Developer ID signed or notarized.
--sign uses the specified Developer ID Application identity and hardened runtime.
--notarize-profile explicitly submits the signed DMG using an existing
notarytool keychain profile, waits for acceptance, and staples the ticket.
The profile must already be configured; credentials are never copied.
Set DEVELOPER_DIR to select a full Xcode installation if necessary.
EOF
}

identity=
profile=
arch=universal
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h) usage; exit 0 ;;
        --arch)
            [ "$#" -ge 2 ] && [ -n "$2" ] && [ -z "${arch_seen:-}" ] || { usage >&2; exit 2; }
            arch=$2
            arch_seen=1
            shift 2 ;;
        --sign)
            [ "$#" -ge 2 ] && [ -n "$2" ] && [ -z "$identity" ] || { usage >&2; exit 2; }
            identity=$2
            shift 2 ;;
        --notarize-profile)
            [ "$#" -ge 2 ] && [ -n "$2" ] && [ -z "$profile" ] || { usage >&2; exit 2; }
            profile=$2
            shift 2 ;;
        *) usage >&2; exit 2 ;;
    esac
done
case "$arch" in
    arm64|x86_64|universal) ;;
    *) usage >&2; exit 2 ;;
esac
case "$identity" in
    ""|"Developer ID Application: "*) ;;
    *) echo "Error: --sign requires a Developer ID Application identity." >&2; exit 2 ;;
esac
if [ -n "$profile" ] && [ -z "$identity" ]; then
    echo "Error: --notarize-profile requires --sign." >&2
    exit 2
fi

cd "$(dirname "$0")/.."
root=$(pwd -P)
if [ -z "${DEVELOPER_DIR:-}" ]; then
    selected=$(xcode-select -p)
    if [ ! -x "$selected/usr/bin/xcodebuild" ] && [ -x /Applications/Xcode.app/Contents/Developer/usr/bin/xcodebuild ]; then
        DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
        export DEVELOPER_DIR
    fi
fi
if ! xcodebuild -version; then
    echo "Error: select a full Xcode installation with DEVELOPER_DIR or xcode-select." >&2
    exit 1
fi
sdk=$(xcrun --sdk macosx --show-sdk-path)
swift=$(xcrun --sdk macosx --find swift)
lipo=$(xcrun --sdk macosx --find lipo)

if [ -L dist ] || { [ -e dist ] && [ ! -d dist ]; }; then
    echo "Error: dist must be a real directory, not a symlink or file." >&2
    exit 1
fi
mkdir -p dist
run="dist/package-$(date -u +%Y%m%dT%H%M%SZ)-$$"
if ! mkdir "$run"; then
    echo "Error: unable to create unique packaging directory $run; nothing was overwritten." >&2
    exit 1
fi
run="$root/$run"
mkdir "$run/tmp" "$run/cache" "$run/config" "$run/security" "$run/staging"
export TMPDIR="$run/tmp/"
export CLANG_MODULE_CACHE_PATH="$run/cache/clang"
export SWIFTPM_MODULECACHE_OVERRIDE="$run/cache/swift"
export MACOSX_DEPLOYMENT_TARGET=13.0
echo "Packaging directory: $run"
echo "Using SDK: $sdk"

case "$arch" in
    universal) build_arches="arm64 x86_64" ;;
    *) build_arches="$arch" ;;
esac

for build_arch in $build_arches; do
    triple="$build_arch-apple-macosx13.0"
    scratch="$run/build-$build_arch"
    "$swift" build -c release --product HomebrewServiceManager \
        --triple "$triple" --sdk "$sdk" --scratch-path "$scratch" \
        --cache-path "$run/cache" --config-path "$run/config" --security-path "$run/security"
    bin_dir=$("$swift" build -c release --show-bin-path \
        --triple "$triple" --sdk "$sdk" --scratch-path "$scratch" \
        --cache-path "$run/cache" --config-path "$run/config" --security-path "$run/security")
    [ -x "$bin_dir/HomebrewServiceManager" ] || { echo "Error: missing $build_arch executable." >&2; exit 1; }
    if [ "$build_arch" = arm64 ]; then arm_bin="$bin_dir/HomebrewServiceManager"; else intel_bin="$bin_dir/HomebrewServiceManager"; fi
done

app="$run/Homebrew Dev Service Manager.app"
executable="$app/Contents/MacOS/HomebrewServiceManager"
mkdir -p "$app/Contents/MacOS"
cp Resources/Info.plist "$app/Contents/Info.plist"
if [ "$arch" = universal ]; then
    "$lipo" -create "$arm_bin" "$intel_bin" -output "$executable"
    "$lipo" "$executable" -verify_arch arm64
    "$lipo" "$executable" -verify_arch x86_64
elif [ "$arch" = arm64 ]; then
    cp "$arm_bin" "$executable"
    "$lipo" "$executable" -verify_arch arm64
else
    cp "$intel_bin" "$executable"
    "$lipo" "$executable" -verify_arch x86_64
fi
"$lipo" -info "$executable"

if [ -n "$identity" ]; then
    codesign --force --sign "$identity" --timestamp --options runtime \
        --entitlements "$root/scripts/automation.entitlements" "$app"
else
    codesign --force --sign - --entitlements "$root/scripts/automation.entitlements" "$app"
fi
codesign --verify --strict --verbose=2 "$app"

ditto "$app" "$run/staging/Homebrew Dev Service Manager.app"
ln -s /Applications "$run/staging/Applications"
suffix=
[ "$arch" = universal ] || suffix="-$arch"
dmg="$run/Homebrew Dev Service Manager$suffix.dmg"
hdiutil create -volname "Homebrew Dev Service Manager" -srcfolder "$run/staging" -format UDZO "$dmg"
if [ -n "$identity" ]; then
    codesign --sign "$identity" --timestamp "$dmg"
    codesign --verify --verbose=2 "$dmg"
fi
if [ -n "$profile" ]; then
    xcrun notarytool submit "$dmg" --keychain-profile "$profile" --wait
    xcrun stapler staple "$dmg"
    xcrun stapler validate "$dmg"
fi
hdiutil verify "$dmg"
echo "App: $app"
echo "DMG: $dmg"
if [ -n "$profile" ]; then
    echo "Status: Developer ID signed, notarized and stapled."
elif [ -n "$identity" ]; then
    echo "Status: Developer ID signed; not notarized."
else
    echo "Status: not Developer ID signed or notarized; Gatekeeper may block the app on other Macs."
fi
