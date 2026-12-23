# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Prepare a signed update; never uploads or publishes it.
Requires Python cryptography. Keep the private key outside this repository.
Usage: python packaging/windows/prepare-update.py --output ABSOLUTE_STAGING_FOLDER
Build and test the app first. Review output before publishing a new release.
"""
from pathlib import Path
import argparse, hashlib, json, mmap, os, re, shutil, subprocess, zipfile, sys
from cryptography.hazmat.primitives.serialization import load_pem_private_key, Encoding, PublicFormat

root = Path(__file__).resolve().parents[2]
sys.path.insert(0,str(root/"packaging"))
sys.path.insert(0,str(root/"packaging/workflow"))
from private_build import require_public_binary
from maintenance_release import is_maintenance_build
from product_version import display_version
import windows_signing
parser = argparse.ArgumentParser()
parser.add_argument('--binary', type=Path)
parser.add_argument('--output', required=True, type=Path)
parser.add_argument('--key', type=Path, default=Path.home()/'.lemon-studio-release/update-signing-key.pem')
parser.add_argument('--notes')
args = parser.parse_args()
out = args.output.resolve()
if out == root or root in out.parents:
    raise SystemExit('Stage releases outside the source checkout.')
version = int(re.search(r'pub const VERSION: u64 = (\d+);', (root/'crates/os-app/src/updates.rs').read_text()).group(1))
if args.notes is None and is_maintenance_build(root, version):
    args.notes = "Maintenance hotfix."
if args.notes is None:
    history=json.loads((root/'packaging/changelog.json').read_text(encoding='utf-8'))
    section=next((s for s in history['sections'] if str(version) in s['title']),None)
    if section is None:raise SystemExit('Missing release changelog entry')
    args.notes=(section['title']+' — '+' '.join(section['changes'][:2]))[:3000]
exe = args.binary or root/'target/release/ml-studio.exe'
require_public_binary(exe)
signing = windows_signing.read_settings(version)
tools = json.loads((root/'packaging/visualizer/video-tools.json').read_text(encoding='utf-8'))
worker = Path(os.environ.get('LEMON_VISUALIZER_WORKER', ''))
source = Path(os.environ.get('LEMON_VISUALIZER_SOURCE', ''))
if not worker.is_file() or not source.is_file():
    raise SystemExit('Provide LEMON_VISUALIZER_WORKER and LEMON_VISUALIZER_SOURCE to package Windows.')
worker_bytes = worker.read_bytes()
if len(worker_bytes) != tools['renderer_size'] or hashlib.sha256(worker_bytes).hexdigest() != tools['renderer_sha256']:
    raise SystemExit('Visualizer worker failed size or checksum verification.')
with exe.open('rb') as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as image:
    if image.find(worker_bytes) < 0:
        raise SystemExit('The Windows build is missing its Visualizer renderer. Rebuild before packaging.')
if hashlib.sha256(source.read_bytes()).hexdigest() != tools['renderer_source_sha256']:
    raise SystemExit('Visualizer worker source archive failed checksum verification.')
actual = subprocess.check_output([str(exe),'--update-version'],text=True).strip()
if actual != str(version): raise SystemExit('Rebuild the executable after changing its version.')
key = load_pem_private_key(args.key.read_bytes(),None)
public = key.public_key().public_bytes(Encoding.Raw,PublicFormat.Raw).hex()
if public != (root/'crates/os-app/src/update-public-key.hex').read_text().strip():
    raise SystemExit('Signing key does not match the compiled public key.')
# The hosting directory name is private server configuration. Current
# installers and current update clients use the branded public URL and names.
site = out/'lemon-studio'
feed = site/'updates/windows-x64'
release = feed/str(version)
release.mkdir(parents=True,exist_ok=True)
subprocess.run([sys.executable,str(root/'packaging/export-source.py'),str(release/'ML Studio Source.zip'),'--public'],check=True)
for name in ['LICENSE','THIRD-PARTY-NOTICES.txt']: shutil.copy2(root/name,release/name)
shutil.copy2(exe,release/'ML Studio.exe')
windows_signing.sign(signing, release/'ML Studio.exe')
label=display_version()

def sign(directory, file_names, product):
    files=[]
    for name in file_names:
        p=directory/name
        files.append(dict(name=name,sha256=hashlib.sha256(p.read_bytes()).hexdigest(),size=p.stat().st_size))
    payload=json.dumps(dict(product=product,version=version,label=label,notes=args.notes,files=files),separators=(',',':'),ensure_ascii=True)
    signed=json.dumps(dict(payload=payload,signature=key.sign(payload.encode()).hex()),indent=2)
    (directory/'signed.json').write_text(signed,encoding='utf-8')
    (directory.parent/'stable.json').write_text(signed,encoding='utf-8')

shared=['THIRD-PARTY-NOTICES.txt','LICENSE']
sign(release,['ML Studio.exe','ML Studio Source.zip',*shared],'ml-studio-michael-lane-windows-x64')
from legacy_update import prepare
prepare(site, 'windows-x64', release, key)
subprocess.run([str(exe),'--verify-update',str(release/'signed.json')],check=True)
print(f'Prepared and verified the signed ML Studio Windows update for {version}.')
