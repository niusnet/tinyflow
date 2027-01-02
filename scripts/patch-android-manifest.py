#!/usr/bin/env python3
"""Patches Tauri's generated AndroidManifest.xml (permissions) and MainActivity.kt (Android 15+ safe insets)."""
from pathlib import Path
import re
import shutil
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
    "android.permission.WAKE_LOCK",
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

if 'android:name=".SessionRecorderService"' not in text:
    text = text.replace('</application>', '''    <service android:name=".SessionRecorderService"
            android:exported="false" android:stopWithTask="false"
            android:foregroundServiceType="microphone" />
    </application>''', 1)
    manifest_path.write_text(text, encoding="utf-8")

if 'android:name=".TinyFlowImeService"' not in text:
    text = text.replace('</application>', '''    <service android:name=".TinyFlowImeService"
            android:label="Higuaca Voz" android:exported="true"
            android:permission="android.permission.BIND_INPUT_METHOD">
            <intent-filter>
                <action android:name="android.view.InputMethod" />
            </intent-filter>
            <meta-data android:name="android.view.im" android:resource="@xml/method" />
        </service>
    </application>''', 1)
    manifest_path.write_text(text, encoding="utf-8")

if 'android:name=".WatchSyncService"' not in text:
    text = text.replace('</application>', '''    <service android:name=".WatchSyncService"
            android:exported="true">
            <intent-filter>
                <action android:name="com.google.android.gms.wearable.MESSAGE_RECEIVED" />
                <data android:scheme="wear" android:host="*" android:pathPrefix="/higuaca" />
            </intent-filter>
        </service>
    </application>''', 1)
    manifest_path.write_text(text, encoding="utf-8")

# Ensure phone app/build.gradle.kts includes Play Services Wearable for WatchSyncService
app_gradle = manifest_path.parent.parent.parent / "build.gradle.kts"
if app_gradle.exists():
    gradle_src = app_gradle.read_text(encoding="utf-8")
    if "jniLibs.useLegacyPackaging" not in gradle_src:
        if "android {" not in gradle_src:
            sys.exit("Missing Android Gradle configuration")
        # Compress native libraries in the APK; Android extracts them at install time.
        gradle_src = gradle_src.replace("android {", "android {\n    packaging.jniLibs.useLegacyPackaging = true", 1)
        app_gradle.write_text(gradle_src, encoding="utf-8")
    wearable_dep = '    implementation("com.google.android.gms:play-services-wearable:18.2.0")'
    if "play-services-wearable" not in gradle_src and "dependencies {" in gradle_src:
        gradle_src = gradle_src.replace("dependencies {", f"dependencies {{\n{wearable_dep}", 1)
        app_gradle.write_text(gradle_src, encoding="utf-8")
        print(f"Added play-services-wearable dependency to {app_gradle}")

root = Path(__file__).resolve().parent.parent
shutil.copytree(root / 'src-tauri/icons/android', manifest_path.parent / 'res', dirs_exist_ok=True)
native = root / 'android-ime'
xml_dir = manifest_path.parent / 'res/xml'
xml_dir.mkdir(parents=True, exist_ok=True)
(xml_dir / 'method.xml').write_bytes((native / 'method.xml').read_bytes())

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

  @androidx.annotation.Keep
  fun voiceKeyboard(action: String): String = controlKeyboard(action)

  @androidx.annotation.Keep
  fun sessionRecorder(action: String): String = controlSession(action)

  override fun onCreate(savedInstanceState: Bundle?) {{
    super.onCreate(savedInstanceState)

    // Match the app's dark theme behind system bars & keep status/nav icons crisp light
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
    for source in native.glob('*.kt'):
        activity_path.with_name(source.name).write_bytes(source.read_bytes())
    print(f"Patched safe system-bar WindowInsets in {activity_path}")
