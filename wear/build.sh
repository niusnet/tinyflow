#!/usr/bin/env bash
# Builds the unsigned Wear OS APK. Needs ANDROID_HOME, NDK_HOME and the Tauri Android project (for its Gradle).
set -euo pipefail
cd "$(dirname "$0")"

out="$PWD/build/native"
tools=$(echo "$NDK_HOME"/toolchains/llvm/prebuilt/*/bin)
mkdir -p "$out/assets/models"

fetch() {
  local file="$out/assets/models/$1"
  if [ ! -f "$file" ]; then
    curl -fsSL "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/$1.gz" -o "$out/$1.gz"
    echo "$2  $out/$1.gz" | sha256sum -c -
    gunzip -c "$out/$1.gz" > "$file.part"
    mv "$file.part" "$file"
  fi
}
fetch en-es-it-pt.tzf 7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20
fetch silero_vad.onnx 4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13

# Watches run either 32-bit or 64-bit apps, so the APK carries both.
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$tools/aarch64-linux-android30-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$tools/armv7a-linux-androideabi30-clang"
for pair in aarch64-linux-android:arm64-v8a armv7-linux-androideabi:armeabi-v7a; do
  target=${pair%%:*}
  export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
  # The 32-bit kernels of TinyASR are NEON assembly, which this Rust target leaves off.
  if [ "$target" = armv7-linux-androideabi ]; then RUSTFLAGS+=" -C target-feature=+neon"; fi
  cargo build --locked --release --manifest-path native/Cargo.toml --target "$target"
  install -D "native/target/$target/release/libhiguaca_lib.so" "$out/jniLibs/${pair##*:}/libhiguaca_lib.so"
done

../src-tauri/gen/android/gradlew -p . assembleRelease
echo "$PWD/build/outputs/apk/release"
