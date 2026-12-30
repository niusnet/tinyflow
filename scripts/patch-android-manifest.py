#!/usr/bin/env python3
"""Injects required Android permissions into Tauri's generated AndroidManifest.xml."""
from pathlib import Path
import sys

manifest_path = Path(
    sys.argv[1]
    if len(sys.argv) > 1
    else "src-tauri/gen/android/app/src/main/AndroidManifest.xml"
)
text = manifest_path.read_text(encoding="utf-8")

permissions = [
    "android.permission.RECORD_AUDIO",
    "android.permission.INTERNET",
    "android.permission.VIBRATE",
]

lines = []
for perm in permissions:
    if perm not in text:
        lines.append(f'    <uses-permission android:name="{perm}" />')

if lines:
    block = "\n".join(lines) + "\n\n    <application"
    text = text.replace("<application", block, 1)
    manifest_path.write_text(text, encoding="utf-8")
    print(f"Added {len(lines)} permission(s) to {manifest_path}")
else:
    print(f"All permissions already present in {manifest_path}")
