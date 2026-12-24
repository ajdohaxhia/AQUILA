# Copyright (C) 2026 Michael Lane
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Build redistributable Studio sound packs from a verified Library Handoff."""
import hashlib
import json
import re
import shutil
import sys
import zipfile
from collections import defaultdict
from pathlib import Path

root, out = map(Path, sys.argv[1:3])
out.mkdir(parents=True, exist_ok=True)
repo = Path(__file__).resolve().parents[2]
catalog = json.loads((root / 'Patch catalog.json').read_bytes())
sources = {s['id']: s for s in json.loads((root / 'Source catalog.json').read_bytes())}
core = set('muldjord virt swirly stargate emily meta-steel-ogg meta-nylon-ogg yr-picked fashionbass smolken stk meta-piano sullivan'.split())
legacy = {'naked': ('ml-arranger:naked-drums-v1','407732a548606ac715ad8f3fbac63d9f4df77c0d'),
          'black-blue': ('ml-arranger:black-bass-v1','6e7d674cdb41be7a54dbccb15472401ad01099b9'),
          'salamander': ('ml-arranger:salamander-v1','3382bf9496bba2486f5ab0de55a264d1dfc38404')}
def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()
def slug(name):
    return re.sub(r'[^a-z0-9]+','-',name.lower()).strip('-')
groups = defaultdict(list)
for p in catalog:
    groups[p['source_id']].append(p)
manifest = []
for sid, patches in groups.items():
    src = sources[sid]
    original = root / src['archive']
    if digest(original) != src['sha256']:
        raise ValueError(f'Original archive changed: {sid}')
    # Keep old folder and entry points resolvable on already-installed machines.
    members = {}
    entries = {}
    for p in patches:
        entry = Path(p['sfz'])
        if digest(root / p['preview']) != p['sha256']:
            raise ValueError(f"Reference preview changed: {entry}")
        tree = Path(*entry.parts[:3])
        if sid in legacy:
            tree = tree / entry.parts[3]
        entries[p['name']] = entry.relative_to(tree).as_posix() if sid in legacy else entry.as_posix()
        for f in (root / tree).rglob('*'):
            if f.is_file() and '.git' not in f.parts and '__MACOSX' not in f.parts:
                members[f.relative_to(root / tree if sid in legacy else root).as_posix()] = f
    for f in (root / 'Licenses').glob('*'):
        members['Licenses/' + f.name] = f
    for key in src['license_files']:
        f = root / key
        if f.is_file():
            members[key] = f
    if sid in ('mda','seagull','stk'):
        members['Source/' + original.name] = original
    if sid == 'mda':
        members['Source/make_tine_stage.py'] = root / 'Tools/make_tine_stage.py'
    filename = sid + '-v1.zip'
    target = out / filename
    with zipfile.ZipFile(target.with_suffix('.tmp'), 'w', allowZip64=True) as z:
        for name, f in sorted(members.items()):
            z.write(f,'library/' + name, compress_type=zipfile.ZIP_STORED if f.suffix.lower() in ('.flac','.ogg','.xz','.zip') else zipfile.ZIP_DEFLATED,compresslevel=1)
        z.writestr('library/SOURCE.json', json.dumps(src, indent=2))
    target.with_suffix('.tmp').replace(target)
    sha = digest(target)
    pin = legacy[sid][1] if sid in legacy else sid + '-v1'
    for p in patches:
        old = sid in legacy and p is patches[0]
        patch_id = legacy[sid][0] if old else 'ml-arranger:studio-' + slug(p['name']) + '-v1'
        manifest.append(dict(id=patch_id,name=p['name'],role=p['role'],size=target.stat().st_size,
            core=sid in core, pin=pin, file=filename, sha=sha, entry=entries[p['name']]))
    print(filename, target.stat().st_size, flush=True)
dest = repo / 'plugins/ml-pure-player/arranger/studio-library.json'
dest.write_text(json.dumps(manifest,indent=2)+'\n',encoding='utf8')
