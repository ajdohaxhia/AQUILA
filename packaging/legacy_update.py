"""One signed transition for installations on the former public update channels."""
import hashlib
import json
import plistlib
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

BUILD = 2026112902
ROOTS = {
    'windows-x64': 'updates',
    'linux-x64': 'updates/linux-x64',
    'mac-arm64': 'mac/updates/arm64',
    'mac-x86_64': 'mac/updates/x86_64',
}


def names(platform):
    if platform.startswith('mac-'):
        return ('Contents/MacOS/lemonstudio', 'Contents/Info.plist', 'Contents/PkgInfo',
                'Contents/Resources/Assets.car', 'Contents/Resources/lemonstudio.icns',
                'Contents/_CodeSignature/CodeResources')
    exe = 'lemonstudio.exe' if platform == 'windows-x64' else 'lemonstudio'
    return (exe, 'Lemon Studio Source.zip', 'THIRD-PARTY-NOTICES.txt', 'LICENSE')


def permitted(path, scope, version):
    if version != BUILD:
        return False
    for platform, prefix in ROOTS.items():
        owner = platform if platform.startswith('mac-') else 'windows-linux'
        if scope == owner and path.startswith(prefix + '/'):
            relative = path[len(prefix) + 1:]
            if relative == 'stable.json' or relative in {f'{BUILD}/{n}' for n in (*names(platform), 'signed.json')}:
                return True
    return False


def mac_layout(source, app):
    """A 2502 Mac client can install exactly six files and verifies the bundle signature."""
    shutil.copytree(source, app)
    contents = app / 'Contents'
    (contents/'MacOS/ml-studio').rename(contents/'MacOS/lemonstudio')
    (contents/'Resources/ml-studio.icns').rename(contents/'Resources/lemonstudio.icns')
    plist = contents/'Info.plist'
    info = plistlib.loads(plist.read_bytes())
    info.update(CFBundleExecutable='lemonstudio', CFBundleIconFile='lemonstudio')
    plist.write_bytes(plistlib.dumps(info))
    sys.path.insert(0, str(Path(__file__).parent/'mac'))
    from distribution_signing import signing_config, sign_app
    signing = signing_config()
    if signing:
        sign_app(app, signing[0])
    else:
        subprocess.run(['codesign','--force','--sign','-','--preserve-metadata=entitlements,flags',app], check=True)
    subprocess.run(['codesign','--verify','--strict','--deep',app], check=True)


def prepare(site, platform, current, key, mac_app=None):
    envelope = json.loads((current/'signed.json').read_bytes())
    key.public_key().verify(bytes.fromhex(envelope['signature']), envelope['payload'].encode())
    manifest = json.loads(envelope['payload'])
    if manifest['version'] != BUILD:
        return
    if manifest['product'] != 'ml-studio-michael-lane-' + platform:
        raise ValueError('Source update manifest has the wrong platform')
    folder = site/ROOTS[platform]/str(BUILD)
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=site.parent) as tmp:
        files = []
        if mac_app:
            app = Path(tmp)/'ML Studio.app'
            mac_layout(mac_app, app)
            sources = [app/name for name in names(platform)]
        else:
            exe = 'ML Studio.exe' if platform == 'windows-x64' else 'ml-studio'
            sources = [current/name for name in (exe,'ML Studio Source.zip','THIRD-PARTY-NOTICES.txt','LICENSE')]
        for name, src in zip(names(platform), sources, strict=True):
            dest = folder/name
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dest)
            with dest.open('rb') as f:
                digest = hashlib.file_digest(f,'sha256').hexdigest()
            files.append(dict(name=name, sha256=digest, size=dest.stat().st_size))
    manifest.update(product='lemon-studio-michael-lane-'+platform, files=files)
    payload = json.dumps(manifest, separators=(',',':'), ensure_ascii=True)
    signed = json.dumps(dict(payload=payload, signature=key.sign(payload.encode()).hex()), indent=2).encode()
    (folder/'signed.json').write_bytes(signed)
    (folder.parent/'stable.json').write_bytes(signed)
