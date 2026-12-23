#!/bin/bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
audio_dir="${1:-$root/rust/target/debug}"
speech_dir="${2:-$audio_dir}"
identity="${MEETING_COPILOT_HELPER_SIGNING_IDENTITY:--}"
target="$(uname -m)-apple-macosx13.0"
stage="$(mktemp -d "${TMPDIR:-/tmp}/copilot-helpers.XXXXXXXX")"
trap 'rm -rf "$stage"' EXIT

mkdir -p "$audio_dir" "$speech_dir" "$stage/Meeting Copilot Speech.app/Contents/MacOS" "$stage/Meeting Copilot Speech.app/Contents/Resources"
swiftc -parse-as-library -O -target "$target" -module-cache-path "$stage/cache" \
  -o "$stage/audio-capture" "$root/native/audio-capture/main.swift" \
  -framework Foundation -framework ScreenCaptureKit -framework AVFoundation \
  -framework CoreMedia -framework CoreAudio -framework CoreGraphics -framework CoreVideo -framework AudioToolbox \
  -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist -Xlinker "$root/native/audio-capture/Info.plist"

speech="$stage/Meeting Copilot Speech.app"
cp "$root/native/speech-transcribe/Info.plist" "$speech/Contents/Info.plist"
iconset="$stage/AppIcon.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  cp "$root/brand/kite/icons/kite-${size}.png" "$iconset/icon_${size}x${size}.png"
  cp "$root/brand/kite/icons/kite-$((size * 2)).png" "$iconset/icon_${size}x${size}@2x.png"
done
/usr/bin/iconutil -c icns "$iconset" -o "$speech/Contents/Resources/AppIcon.icns"
swiftc -parse-as-library -O -target "$target" -module-cache-path "$stage/cache" \
  -o "$speech/Contents/MacOS/SpeechTranscribe" "$root/native/speech-transcribe/main.swift" \
  -framework AppKit -framework AVFoundation -framework Foundation -framework Speech

codesign --force --sign "$identity" "$stage/audio-capture"
codesign --force --sign "$identity" "$speech"
codesign --verify --strict "$stage/audio-capture"
codesign --verify --strict "$speech"

# Publish only after both helpers compile and verify. These paths also work when
# launching a development binary directly, without the enclosing application bundle.
mv -f "$stage/audio-capture" "$audio_dir/audio-capture"
rm -rf "$speech_dir/Meeting Copilot Speech.app"
mv "$speech" "$speech_dir/Meeting Copilot Speech.app"
