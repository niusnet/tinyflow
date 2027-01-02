# Higuaca — Dictado por voz local con TinyASR

**Higuaca** es una aplicación de dictado por voz de código abierto, 100% local y privada, inspirada en **Wispr Flow** y **Hex**, impulsada por [**TinyASR**](https://github.com/dkaraush/tinyasr) (los modelos Zipformer INT4 de ~30–38 MB de Telegram para 75 idiomas).

Funciona en **Windows 11**, **macOS**, **Linux** y **Android** con el mismo núcleo en Rust + Tauri v2.

> Higuaca se llamaba **TinyFlow** hasta la v0.4.4. El identificador interno sigue siendo `app.tinyflow.dictation` para que las instalaciones existentes conserven sus datos. En macOS, borra `TinyFlow.app` después de instalar Higuaca.

---

## Características principales

- **Motor TinyASR nativo en Rust (`crates/tinyasr`)**:
  - Streaming en tiempo real + segunda pasada de contexto completo (`beam = 4`) al finalizar.
  - Puntuación, mayúsculas, Silero VAD integrado, párrafos automáticos (**TinyPar**) y detección automática de idioma (**TinyLID**).
  - **Context Biasing nativo**: tus palabras del diccionario personal se envían directamente al decodificador de TinyASR.
- **Atajo global estilo Hex (Windows 11 / macOS / Linux)**:
  - Por defecto en Windows 11: `Ctrl+Shift+Space` (sin conflictos con menús del sistema; personalizable).
  - **Modo Inteligente**: mantén pulsado para hablar y suelta para pegar; doble toque rápido para bloquear manos libres.
  - **Auto-pegado con restauración del portapapeles** o escritura directa de teclas.
- **Pastilla flotante animada (HUD)**:
  - Cápsula flotante transparente sobre cualquier app con onda de audio reactiva en vivo y transcripción parcial.
- **75 idiomas bajo demanda**:
  - Descarga solo los paquetes que necesites (~30–38 MB cada uno) directamente desde HuggingFace (`TelegramMessenger/TinyASR`) con respaldo automático desde GitHub.
- **Pipeline de limpieza configurable (Directo o Híbrido)**:
  - **Directo**: salida puntual de TinyASR sin alterar.
  - **Híbrido**: expansión de **Snippets por voz** (`"mi correo"` → tu correo), diccionario personal, eliminación local de muletillas/repeticiones/autocorrecciones (<1 ms offline) + soporte opcional de **Ollama local** o cualquier **API compatible con OpenAI**.
- **Sesiones, Llamadas y Subida de Audios con Hablantes (v0.2.0)**:
  - **Fuente de audio seleccionable**: elige **Ambos (Micrófono + Audio del sistema)**, **Solo Micrófono** o **Solo Salida** (YouTube, webinars, podcasts) y selecciona exactamente qué **dispositivo de entrada** y qué **dispositivo de salida** (audífonos, altavoces, WASAPI Loopback en Windows 11) quieres escuchar.
  - **Subida de archivos** (`.mp3`, `.wav`, `.m4a`, `.ogg`, `.flac`, `.mp4`) decodificados en Rust puro (`symphonia`, sin FFmpeg).
  - **3 motores de diarización**: 1) Neural Local (`WeSpeaker ResNet34 ONNX` vía `tract-onnx`), 2) Ligero (`0 MB extra`, doble pista + clustering acústico MFCC/F0), 3) API externa opcional (Deepgram o endpoint propio).
  - **Atajo global propio para reuniones** (`Ctrl+Shift+M` en Windows 11), hablantes renombrables y exportación directa en `.md`, `.txt`, `.srt` y `.json`.
- **Copiado automático opcional**: interruptor ON/OFF para copiar automáticamente al portapapeles cada dictado o transcripción al terminar.
- **Historial con búsqueda y estadísticas**:
  - Velocidad media (WPM), tiempo ahorrado, racha diaria y comparativa original vs. texto limpio.
- **Soporte Android**:
  - UI móvil adaptativa con pastilla flotante inferior y streaming PCM en vivo hacia Rust TinyASR (ARM NEON/i8mm), más pastilla global y teclado de voz del sistema (`android-ime/`).

---

## Cómo ejecutar en Windows 11

### Requisitos previos
1. [Node.js 20+](https://nodejs.org/)
2. [Rust (rustup)](https://rustup.rs/) con la toolchain `msvc` (Visual Studio C++ Build Tools)
3. WebView2 (ya viene preinstalado en Windows 11)

### Desarrollo y compilación en Windows 11
```powershell
cd higuaca
npm install
npm run tauri dev
```

Para generar el instalador nativo de Windows 11 (`.exe` NSIS y `.msi`):
```powershell
npm run tauri build
```
Los instaladores quedarán en `src-tauri/target/release/bundle/`.

## Versión común

Desde la raíz, usa `python3 scripts/version.py 0.6.1` (ejemplo) para actualizar Tauri, npm, ambos proyectos Rust y sus archivos de bloqueo. La interfaz y Wear OS leen `src-tauri/tauri.conf.json`. El reloj mantiene un `versionCode` distinto porque comparte el identificador con el teléfono. Antes de publicar, el flujo de GitHub ejecuta `python3 scripts/version.py --check v0.6.1` con la etiqueta correspondiente y se detiene si hay diferencias.

---

## Cómo compilar para Android

### Requisitos previos
1. Android Studio + Android SDK (API 26+) + NDK (`ANDROID_HOME` y `NDK_HOME` configurados)
2. Targets de Rust para Android:
   ```bash
   rustup target add aarch64-linux-android armv7-linux-androideabi
   ```

### Inicializar y ejecutar en Android
```bash
npm run tauri android init
python3 scripts/patch-android-manifest.py
```
Repite el parche al regenerar el proyecto Android. Después ejecuta:
```bash
npm run tauri android dev
# O para compilar APK / AAB de producción:
npm run tauri -- android build --apk --target aarch64
```

En **Ajustes → General → Pastilla global**, permite que Higuaca se muestre sobre otras aplicaciones, concede el micrófono y activa la pastilla. Arrastra la onda para moverla o tócala en reposo para compactar y expandir. Toca **Dictar** y después **Finalizar** (máximo dos minutos). El resultado sustituye el portapapeles aunque la copia automática interna esté desactivada. Usa **Pegar** en el campo de destino. La × cancela la grabación o cierra la pastilla en reposo. Al apagar la pantalla se cierra. Algunas aplicaciones protegidas ocultan las superposiciones.

El **teclado de voz** escribe el dictado directamente en el cursor, sin usar el portapapeles. En **Ajustes → General → Teclado de voz**, activa **Higuaca Voz** en Android y permite el micrófono. Después elígelo con el selector de teclados en cualquier app, toca **Dictar** y **Finalizar** (máximo dos minutos). **ABC** vuelve al teclado anterior. Si cambias de campo antes de que termine la transcripción, el texto espera hasta que toques **Insertar aquí**. No dicta en contraseñas y funciona aunque Higuaca no esté abierto.

## Reloj Wear OS

`wear/` es una app aparte para relojes con Wear OS 3 o posterior. Funciona sin teléfono ni internet: guarda notas dictadas e incluye el teclado de voz **Higuaca Voz**. El modelo (español, inglés, portugués e italiano) va dentro del APK.

Necesita Android SDK 37, los dos targets de Rust anteriores y el proyecto Android ya inicializado, del que usa Gradle:
```bash
wear/build.sh   # APK sin firmar en wear/build/outputs/apk/release
```

## Instalar por Wi-Fi (Android 11+ y Wear OS con depuración inalámbrica)

1. Instala Python 3.8+ y [Platform-Tools](https://developer.android.com/tools/releases/platform-tools). Comprueba que `adb version` funciona en la terminal.
2. Guarda [instalar-wifi.py](scripts/instalar-wifi.py) y los APK firmados de una misma versión en una carpeta. Ejecuta `python3 instalar-wifi.py` desde allí (Windows: `py instalar-wifi.py`). También puedes pasar la ruta al APK como argumento.
3. Usa la misma Wi-Fi en ambos dispositivos. En el teléfono o reloj, activa **Opciones de desarrollador → Depuración inalámbrica**. Abre **Vincular con código**, escribe `IP:puerto` y luego el código cuando ADB lo pida. Si ya vinculaste el ordenador, pulsa Enter para omitir este paso.
4. Vuelve a la pantalla anterior y escribe la **IP y el puerto de conexión**, distinto al de vinculación. El instalador detecta si es un reloj o teléfono, selecciona el APK y pide confirmar el modelo antes de actualizar sin borrar datos.

Si no conecta, revisa si cambió el puerto y comprueba que la red permite comunicación entre dispositivos. Si la firma es incompatible, consigue un APK firmado con la clave anterior. Desinstalar puede borrar las notas. Al terminar, desactiva la depuración inalámbrica.

---

## Arquitectura del proyecto

```text
higuaca/
├── crates/tinyasr/              # Crate nativo TinyASR (Apache-2.0, cero dependencias)
├── src-tauri/
│   ├── Cargo.toml               # Dependencias segmentadas Desktop vs Android
│   ├── tauri.conf.json          # Ventana principal + pastilla flotante HUD
│   ├── tauri.android.conf.json  # Overrides móviles Android
│   └── src/
│       ├── catalog.rs           # Catálogo completo de 38 packs (75 idiomas) + VAD/LID/Par
│       ├── model_manager.rs     # Descarga async con progreso + descompresión .gz
│       ├── audio.rs             # Captura cpal (Desktop) + análisis de onda + soporte Android
│       ├── engine.rs            # Streaming TinyASR + TinyLID + Context Biasing
│       ├── pipeline.rs          # Limpieza Directa / Híbrida + Snippets + Ollama/OpenAI
│       ├── injector.rs          # Auto-pegado Windows/macOS/Linux con restauración de portapapeles
│       ├── hotkey.rs            # Máquina de estados de atajos estilo Hex (Smart/PTT/Toggle)
│       ├── storage.rs           # Persistencia local atómica + estadísticas WPM
│       └── lib.rs               # Comandos Tauri v2, Bandeja del sistema y mobile_entry_point
├── src/                         # Interfaz React + TypeScript + Vanilla CSS (Desktop + Móvil)
├── android-ime/                 # Pastilla global y teclado de voz nativos para Android
└── wear/                        # App autónoma para relojes Wear OS (notas y teclado de voz)
```

---

## Licencia y atribución

- Código de Higuaca bajo licencia **Apache-2.0**.
- Motor y modelos [TinyASR](https://github.com/dkaraush/tinyasr) de Telegram bajo licencia **Apache-2.0** (Silero VAD bajo MIT).
