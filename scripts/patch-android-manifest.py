#!/usr/bin/env python3
"""Patches Tauri's generated AndroidManifest.xml (permissions) and MainActivity.kt (Android 15+ safe insets)."""
from pathlib import Path
import re
import sys

manifest_path = Path(
    sys.argv[1]
    if len(sys.argv) > 1
    else "src-tauri/gen/android/app/src/main/AndroidManifest.xml"
)
text = manifest_path.read_text(encoding="utf-8")

permissions = [
    "android.permission.RECORD_AUDIO",
    "android.permission.MODIFY_AUDIO_SETTINGS",
    "android.permission.INTERNET",
    "android.permission.VIBRATE",
    "android.permission.SYSTEM_ALERT_WINDOW",
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_MICROPHONE",
    "android.permission.POST_NOTIFICATIONS",
]

lines = []
for perm in permissions:
    if f'"{perm}"' not in text:
        lines.append(f'    <uses-permission android:name="{perm}" />')

if "android.hardware.microphone" not in text:
    lines.append('    <uses-feature android:name="android.hardware.microphone" android:required="false" />')

if lines:
    block = "\n".join(lines) + "\n\n    <application"
    text = text.replace("<application", block, 1)
    manifest_path.write_text(text, encoding="utf-8")
    print(f"Added {len(lines)} permission/feature entry(ies) to {manifest_path}")
else:
    print(f"All permissions already present in {manifest_path}")

if 'android:name=".GlobalPillService"' not in text:
    text = text.replace('</application>', '''    <service android:name=".GlobalPillService"
            android:exported="false" android:stopWithTask="true"
            android:foregroundServiceType="microphone" />
    </application>''', 1)
    manifest_path.write_text(text, encoding="utf-8")

native = Path(__file__).resolve().parent.parent / 'android-ime'
if 'android:name=".DictationInsertion"' not in text:
    text = text.replace('</application>', '''    <service android:name=".DictationInsertion"
            android:label="TinyFlow · Insertar dictado" android:exported="true"
            android:permission="android.permission.BIND_ACCESSIBILITY_SERVICE">
            <intent-filter>
                <action android:name="android.accessibilityservice.AccessibilityService" />
            </intent-filter>
            <meta-data android:name="android.accessibilityservice" android:resource="@xml/dictation_insertion" />
        </service>
    </application>''', 1)
    manifest_path.write_text(text, encoding="utf-8")

res = manifest_path.parent / 'res'
(res / 'xml').mkdir(parents=True, exist_ok=True)
(res / 'values').mkdir(parents=True, exist_ok=True)
(res / 'xml/dictation_insertion.xml').write_bytes((native / 'dictation_insertion.xml').read_bytes())
(res / 'values/dictation_insertion.xml').write_text('''<resources>
    <string name="dictation_insertion_description">Comprueba el campo activo al iniciar y terminar el dictado para pegar el texto en el cursor. No envía mensajes ni guarda el contenido del campo.</string>
</resources>''', encoding='utf-8')

# Patch generated MainActivity.kt so Android 15+ (SDK 35) edge-to-edge never overlaps
# the top status bar, display cutout, IME keyboard, or bottom 3-button/gesture navigation bar.
java_root = manifest_path.parent / "java"
main_activities = list(java_root.rglob("MainActivity.kt")) if java_root.exists() else []

for activity_path in main_activities:
    src = activity_path.read_text(encoding="utf-8")
    pkg_match = re.search(r"^\s*package\s+([\w.]+)", src, re.MULTILINE)
    pkg = pkg_match.group(1) if pkg_match else "app.tinyflow.dictation"

    patched = f"""package {pkg}

import android.graphics.Color
import android.os.Bundle
import android.view.View
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {{
  @androidx.annotation.Keep
  fun globalPill(action: String): String = controlPill(action)

  override fun onCreate(savedInstanceState: Bundle?) {{
    super.onCreate(savedInstanceState)

    // Match TinyFlow's dark theme behind system bars & keep status/nav icons crisp light
    val bgTop = Color.parseColor("#0D0E11")
    val bgBottom = Color.parseColor("#101115")
    window.decorView.setBackgroundColor(bgTop)
    @Suppress("DEPRECATION")
    window.statusBarColor = bgTop
    @Suppress("DEPRECATION")
    window.navigationBarColor = bgBottom

    val controller = WindowCompat.getInsetsController(window, window.decorView)
    controller.isAppearanceLightStatusBars = false
    controller.isAppearanceLightNavigationBars = false

    // Apply native Android WindowInsets (status bar, notch/cutout, keyboard, bottom nav bar)
    // so the WebView never renders underneath Android system controls on Android 10-16.
    val contentView = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(contentView) {{ view, windowInsets ->
      val bars = windowInsets.getInsets(
        WindowInsetsCompat.Type.systemBars()
          or WindowInsetsCompat.Type.displayCutout()
          or WindowInsetsCompat.Type.ime()
      )
      view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }}
    ViewCompat.requestApplyInsets(contentView)
  }}
}}
"""
    activity_path.write_text(patched, encoding="utf-8")
    for name in ('GlobalPillService.kt', 'DictationInsertion.kt'):
        activity_path.with_name(name).write_bytes((native / name).read_bytes())
    print(f"Patched safe system-bar WindowInsets in {activity_path}")
