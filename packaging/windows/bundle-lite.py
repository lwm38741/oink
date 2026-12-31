"""Pack the x64 desktop client with upstream notices and an offline quick start."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct
from zipfile import ZipFile, ZIP_DEFLATED

root = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("exe", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
data = args.exe.read_bytes()
if data[:2] != b'MZ':
    parser.error('Expected a Windows executable')
offset, = struct.unpack_from('<I', data, 60)
signature, arch = struct.unpack_from('<4sH', data, offset)
magic, = struct.unpack_from('<H', data, offset+24)
subsystem, = struct.unpack_from('<H', data, offset+24+68)
if (signature, arch, magic, subsystem) != (b'PE\0\0', 0x8664, 0x20b, 2):
    parser.error('Expected a Windows x64 GUI executable')
if b'requireAdministrator' not in data:
    parser.error('Missing Windows administrator manifest')
inventory = json.loads((root / 'third-party-licenses.json').read_text(encoding='utf-8'))
for item in inventory['components']:
    for ref in item.get('licenseFiles', []):
        path = root / ref['path']
        if not path.resolve().is_relative_to(root / 'licenses') or sha256(path.read_bytes()).hexdigest() != ref['sha256']:
            parser.error(f'Invalid license file {path.name}')
args.output.mkdir(exist_ok=True, parents=True)
bundle = args.output / 'KVM-Lite-Windows-x64.zip'
prefix = 'KVM-Lite/'
digest = sha256(data).hexdigest()
with ZipFile(bundle, 'x', compression=ZIP_DEFLATED, compresslevel=9) as z:
    z.writestr(prefix + 'KVM-Lite.exe', data)
    z.writestr(prefix + 'SHA256.txt', digest + '  KVM-Lite.exe\r\n')
    readme = Path(__file__).with_name('QUICKSTART.txt').read_text(encoding='utf-8')
    z.writestr(prefix + 'QUICKSTART.txt', readme.replace('\n', '\r\n').encode('utf-8-sig'))
    for name in ['NOTICE', 'LICENSE', 'LICENSE-ADDITIONAL-TERMS.md', 'THIRD_PARTY_LICENSES.md',
                 'third-party-licenses.json', 'PRIVACY.md']:
        z.write(root / name, prefix + name)
    for path in sorted((root / 'licenses').rglob('*')):
        if path.is_file() and not path.is_symlink() and path.name != '.DS_Store':
            z.write(path, prefix + path.relative_to(root).as_posix())
with ZipFile(bundle) as z:
    if z.testzip() or sha256(z.read(prefix + 'KVM-Lite.exe')).hexdigest() != digest:
        raise RuntimeError('Archive readback failed')
print('EXE', len(data), digest)
print('ZIP', bundle.stat().st_size, sha256(bundle.read_bytes()).hexdigest())
