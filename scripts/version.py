"""Sync release metadata, or verify it against the requested Git tag."""
import argparse
import json
import re
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('version', nargs='?', help='New version (X.Y.Z)')
parser.add_argument('--check', metavar='TAG', help='Validate without changing files')
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
config = root / 'src-tauri/tauri.conf.json'
text = config.read_text()
current = json.loads(text)['version']
version = args.version or current
if not re.fullmatch(r'(0|[1-9]\d?)\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})', version):
    parser.error('Expected X.Y.Z with X < 100 and Y, Z < 1000 for Android versionCode')
if args.check is not None and (args.version or args.check != f'v{current}'):
    parser.error(f'Expected tag v{current}')

updates = {}
if current != version:
    updated = re.sub(r'(^  "version": ")[^"]+"', rf'\g<1>{version}"', text, flags=re.M)
    if json.loads(updated)['version'] != version:
        parser.error('Cannot update Tauri version')
    updates[config] = updated
for name in ['package.json', 'package-lock.json']:
    path = root / name
    data = json.loads(path.read_text())
    if data['version'] != version or (name == 'package-lock.json' and data['packages']['']['version'] != version):
        data['version'] = version
        if name == 'package-lock.json':
            data['packages']['']['version'] = version
        updates[path] = json.dumps(data, indent=2, ensure_ascii=False) + '\n'

for directory, crate in [('src-tauri', 'higuaca'), ('wear/native', 'higuaca-wear')]:
    for filename in ['Cargo.toml', 'Cargo.lock']:
        path = root / directory / filename
        text = path.read_text()
        updated, count = re.subn(rf'(^name = "{crate}"\nversion = ")[^"]+"',
                                 rf'\g<1>{version}"', text, flags=re.M)
        if count != 1:
            parser.error(f'Expected one {crate} package in {path}')
        if updated != text:
            updates[path] = updated

if args.check is not None and updates:
    parser.error('Version mismatch: ' + ', '.join(str(p.relative_to(root)) for p in updates))
for path, text in updates.items():
    path.write_text(text)
print(f'Higuaca v{version}')
