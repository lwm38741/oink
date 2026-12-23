"""Assemble the macOS KVM Lite GUI. No installer or registration steps."""
from pathlib import Path
import argparse
import plistlib
import shutil
from localizations import DECLARATIONS, STRINGS, write_localizations, verify_localizations

root = Path(__file__).resolve().parents[2]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binaries", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
app = args.output / 'KVM Lite.app'
if app.exists():
    parser.error("Use a new output directory")
identifier = 'io.github.lwm38741.kvmlite'
for ui in [False, True]:
    bundle = app / 'Contents/Helpers/Oink.app' if ui else app
    binary = 'oink' if ui else 'oink-backend'
    contents = bundle / 'Contents'
    resources = contents / 'Resources'
    resources.mkdir(parents=True)
    (contents / 'MacOS').mkdir()
    shutil.copy2(root / 'apps/oink/src-tauri/icons/icon.icns', resources)
    shutil.copy2(args.binaries / binary, contents / 'MacOS' / binary)
    info = dict(CFBundleExecutable=binary, CFBundleIdentifier=identifier + ('.ui' if ui else ''),
                CFBundlePackageType='APPL', CFBundleShortVersionString='0.3.7', CFBundleVersion='1',
                CFBundleIconFile='icon.icns', LSMinimumSystemVersion='14.2', LSUIElement=True,
                NSHighResolutionCapable=True, **DECLARATIONS, **STRINGS['en'])
    if not ui:
        info['NSBonjourServices'] = ['_oink._udp']
        info['NSHumanReadableCopyright'] = 'Modified from Oink (GPL-3.0-only). Independent build.'
        shutil.copytree(root / 'licenses', resources / 'licenses')
        for filename in ['third-party-licenses.json', 'NOTICE', 'LICENSE', 'LICENSE-ADDITIONAL-TERMS.md', 'THIRD_PARTY_LICENSES.md']:
            shutil.copy2(root / filename, resources)
    (contents / 'Info.plist').write_bytes(plistlib.dumps(info))
    write_localizations(bundle, permissions=True)
    verify_localizations(bundle, info, permissions=True)
