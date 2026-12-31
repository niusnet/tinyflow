#!/usr/bin/env bash
set -euo pipefail

echo "=== TinyFlow — Preparando proyecto Android (Tauri v2 + TinyASR ARM) ==="

rustup target add aarch64-linux-android armv7-linux-androideabi

if [ ! -d "src-tauri/gen/android" ]; then
  npm run tauri -- android init
fi

python3 scripts/patch-android-manifest.py
echo ""
echo "Proyecto Android inicializado en src-tauri/gen/android."
echo "Siguientes pasos:"
echo "  1. Si regeneras el proyecto, ejecuta python3 scripts/patch-android-manifest.py."
echo "  2. (Opcional) Copia android-ime/TinyFlowImeService.kt y method.xml para activar el Teclado de Voz de sistema."
echo "  3. Ejecuta: npm run tauri -- android dev  (o: npm run tauri -- android build --apk)"
