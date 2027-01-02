"""Instala el APK de Higuaca para el teléfono o reloj conectado por Wi-Fi."""
import argparse
import shutil
import subprocess
from ipaddress import IPv4Address
from pathlib import Path
from zipfile import ZipFile, BadZipFile


def endpoint(prompt, optional=False):
    while True:
        value = input(prompt).strip()
        if optional and not value:
            return None
        try:
            host, port = value.split(':')
            if port.isdecimal() and 1 <= int(port) <= 65535:
                return f'{IPv4Address(host)}:{int(port)}'
        except ValueError:
            pass
        print('Usa IP:puerto, por ejemplo 192.168.1.25:37123.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('apk', nargs='?', type=Path, help='APK firmado de Higuaca')
    args = parser.parse_args()
    if not shutil.which('adb'):
        raise SystemExit('Instala Android SDK Platform-Tools y añade adb al PATH: https://developer.android.com/tools/releases/platform-tools')

    print('Activa Depuración inalámbrica y usa la misma Wi-Fi que el ordenador.')
    pair = endpoint('IP:puerto de «Vincular con código» (Enter si ya está vinculado): ', True)
    if pair:
        # adb reads the pairing code directly, without putting it in the command line.
        subprocess.run(['adb', 'pair', pair], check=True)
    target = endpoint('Vuelve a Depuración inalámbrica. IP:puerto de conexión: ')
    while pair and (target == pair or target.split(':')[0] != pair.split(':')[0]):
        target = endpoint('Usa la misma IP y el otro puerto, el de conexión: ')
    subprocess.run(['adb', 'connect', target], check=True)
    device = ['adb', '-s', target]
    if subprocess.check_output(device + ['get-state'], text=True).strip() != 'device':
        raise SystemExit('Dispositivo no disponible. Comprueba el puerto y la autorización.')
    features = subprocess.check_output(device + ['shell', 'pm', 'list', 'features'], text=True).splitlines()
    if not any(line.startswith('feature:') for line in features):
        raise SystemExit('No se pudo identificar el dispositivo.')
    watch = 'feature:android.hardware.type.watch' in features
    variant = 'wear-os' if watch else 'android-arm64'
    apk = args.apk
    if not apk:
        matches = list(Path(__file__).parent.glob(f'Higuaca-*-{variant}.apk'))
        if len(matches) != 1:
            raise SystemExit(f'Coloca un único Higuaca-*-{variant}.apk junto al instalador o indica su ruta.')
        apk = matches[0]
    with ZipFile(apk) as package:
        if 'AndroidManifest.xml' not in package.namelist() or 'lib/arm64-v8a/libhiguaca_lib.so' not in package.namelist():
            raise SystemExit('El archivo no parece un APK de Higuaca.')
        if watch != ('assets/models/en-es-it-pt.tzf' in package.namelist()):
            raise SystemExit(f'APK incorrecto para este dispositivo. Usa Higuaca-*-{variant}.apk.')
    model = subprocess.check_output(device + ['shell', 'getprop', 'ro.product.model'], text=True).strip()
    if input(f'¿Instalar {apk.name} en {model} ({target})? [s/N] ').strip().lower() not in ('s', 'sí', 'si'):
        return
    result = subprocess.run(device + ['install', '-r', str(apk.resolve())], stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, text=True)
    if result.returncode or 'Success' not in result.stdout.splitlines():
        print(result.stdout)
        if 'UPDATE_INCOMPATIBLE' in result.stdout:
            raise SystemExit('Firma incompatible. Usa un APK firmado con la misma clave para conservar tus datos.')
        raise SystemExit('No se pudo instalar Higuaca. Revisa el error de ADB.')
    print('Higuaca instalada. Ya puedes desactivar la depuración inalámbrica.')


if __name__ == '__main__':
    try:
        main()
    except subprocess.CalledProcessError:
        raise SystemExit('ADB falló. Comprueba la red, los dos puertos y la vinculación.')
    except (OSError, BadZipFile) as error:
        raise SystemExit(f'No se pudo abrir el APK o ejecutar ADB: {error}')
    except (EOFError, KeyboardInterrupt):
        raise SystemExit('Instalación cancelada.')
