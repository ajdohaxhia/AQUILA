"""PC to Mac release handoff over the existing SSH connection. No mounted share."""
from pathlib import Path, PurePosixPath
import json
import hashlib
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

import release as r
import storage
from checkpoints import atomic_json, digest, plan_files

SCOPES = {'windows-linux', 'linux', 'mac-arm64', 'mac-x86_64', 'website', 'helper'}
PROOFS = {'FILES-VERIFIED.json', 'PUBLISHED.json'}


def root():
    return (storage.app_root() / 'Lemon Studio Public Download' / str(r.version())
            / 'Pipeline' / 'Transfer' / r.git('rev-parse', 'HEAD')[:12])


def ssh(cfg, command):
    return ['ssh', '-T', '-o', 'BatchMode=yes', cfg['publish_via_ssh'], command]


def align(cfg):
    """Send only missing commits. A dirty or divergent Mac must never be replaced."""
    repo = shlex.quote(cfg['mac_repo'])
    current = r.git('rev-parse', 'HEAD')
    prefix = f'set -e; cd {repo}; test -z "$(git status --porcelain)"; '
    prior = subprocess.check_output(ssh(cfg, prefix + 'git rev-parse HEAD'), text=True).strip()
    if not re.fullmatch('[a-f0-9]{40}', prior):
        raise RuntimeError('Invalid Mac revision')
    if prior == current:
        return
    if subprocess.run(['git', 'merge-base', '--is-ancestor', prior, current], cwd=r.ROOT, stderr=subprocess.PIPE).returncode:
        raise RuntimeError('Mac has separate changes. Reconcile both histories before publishing.')
    command = (prefix + f'test "$(git rev-parse HEAD)" = {prior}; '
               'bundle=$(mktemp); trap \'rm -f "$bundle"\' EXIT; cat > "$bundle"; '
               'git bundle verify "$bundle"; git fetch --no-tags "$bundle" HEAD; '
               f'test "$(git rev-parse FETCH_HEAD)" = {current}; '
               f'test "$(git rev-parse HEAD)" = {prior}; test -z "$(git status --porcelain)"; '
               f'git merge --ff-only {current}; test "$(git rev-parse HEAD)" = {current}')
    with subprocess.Popen(['git', 'bundle', 'create', '-', 'HEAD', '^'+prior],
                          cwd=r.ROOT, stdout=subprocess.PIPE) as bundle:
        subprocess.run(ssh(cfg, command), stdin=bundle.stdout, check=True)
        if bundle.wait():
            raise RuntimeError('Source transfer failed')


def validate(plan, scope, version, revision):
    if (scope not in SCOPES or plan['version'] != version or plan['commit'] != revision
            or plan['scope'] != scope or not plan['files']):
        raise RuntimeError('Release revision, version or scope mismatch')
    seen = set()
    for entry in plan['files']:
        name, h = entry['local'], entry['sha256']
        parts = PurePosixPath(name).parts
        if (not re.fullmatch('[a-f0-9]{64}', h) or len(parts) != 3
                or parts[:2] != ('objects', h) or parts[2] == '..'
                or name != '/'.join(parts) or any(c in name for c in '\\:\x00')
                or entry['path'] in seen or not r.permitted(entry['path'],scope,version)):
            raise RuntimeError('Invalid release object or destination')
        seen.add(entry['path'])


def send(folder, stream):
    path = folder / 'publish-plan.json'
    plan_files(path)
    plan = json.loads(path.read_text(encoding='utf-8'))
    validate(plan, folder.name, r.version(), r.git('rev-parse', 'HEAD'))
    stream.write(json.dumps(plan, separators=(',', ':')).encode()+b'\n')
    for name in dict.fromkeys(e['local'] for e in plan['files']):
        with (folder/name).open('rb') as src:
            stream.write(os.fstat(src.fileno()).st_size.to_bytes(8, 'big'))
            shutil.copyfileobj(src, stream, 1024*1024)
    stream.flush()


def receive(folder, stream):
    plan = json.loads(stream.readline(16*1024*1024))
    validate(plan, folder.name, r.version(), r.git('rev-parse', 'HEAD'))
    storage.free_space(folder)
    folder.mkdir(parents=True,exist_ok=True)
    path = folder / 'publish-plan.json'
    if path.exists() and json.loads(path.read_text()) != plan:
        raise RuntimeError('Different plan already staged for this revision')
    for name in dict.fromkeys(e['local'] for e in plan['files']):
        target = folder / name
        if not target.resolve().is_relative_to(folder.resolve()):
            raise RuntimeError('Object outside staging area')
        header = stream.read(8)
        if len(header)!=8:
            raise RuntimeError('Missing object length')
        size = int.from_bytes(header, 'big')
        if shutil.disk_usage(folder).free < size + 20*1024**3:
            raise RuntimeError('Insufficient staging space')
        target.parent.mkdir(parents=True,exist_ok=True)
        with tempfile.NamedTemporaryFile(dir=target.parent,delete=False) as tmp:
            pending = Path(tmp.name)
        try:
            with pending.open('wb') as out:
                while size:
                    chunk=stream.read(min(size,1024*1024))
                    if not chunk:
                        raise RuntimeError('Interrupted transfer')
                    out.write(chunk)
                    size-=len(chunk)
            if digest(pending)!=target.parent.name:
                raise RuntimeError('Transferred object hash mismatch')
            os.replace(pending,target)
        finally:
            pending.unlink(missing_ok=True)
    if stream.read(1):
        raise RuntimeError('Trailing transfer data')
    atomic_json(path,plan)


def request(cfg, action, scope):
    if scope not in SCOPES:
        raise ValueError('Unknown platform')
    return ssh(cfg, shlex.join([cfg['mac_python'],cfg['mac_repo']+'/packaging/workflow/direct_transfer.py',
                                action,scope,r.git('rev-parse','HEAD')]))


def plan_id(path):
    # Identical plans on Windows and macOS may use different line endings.
    payload = json.loads(path.read_text(encoding='utf-8'))
    return hashlib.sha256(json.dumps(payload, sort_keys=True).encode()).hexdigest()


def upload(cfg, scope):
    folder = root()/scope
    local = folder/'publish-plan.json'
    if subprocess.check_output(request(cfg,'ready',scope)).strip().decode()==plan_id(local):
        return
    with subprocess.Popen(request(cfg,'receive',scope),stdin=subprocess.PIPE) as process:
        with process.stdin as target:
            send(folder,target)
        if process.wait():
            raise RuntimeError('Mac transfer failed for '+scope)


def download(cfg, scope):
    with subprocess.Popen(request(cfg,'send',scope),stdout=subprocess.PIPE) as process:
        receive(root()/scope,process.stdout)
        if process.wait():
            raise RuntimeError('Mac worker transfer failed for '+scope)


def receipt(cfg, scope, name):
    if name not in PROOFS:
        raise ValueError('Unknown receipt')
    folder=root()/scope
    proof=json.loads(subprocess.check_output(request(cfg,name,scope)))
    plan=json.loads((folder/'publish-plan.json').read_text())
    if any(proof[k]!=plan[k] for k in ('scope','version','commit')):
        raise RuntimeError('Stale publication proof')
    expected=plan['files']
    if name=='FILES-VERIFIED.json':
        expected=[e for e in expected if not (e['path'].startswith('platforms/')
                  or e['path'].endswith('/stable.json') or e['path']=='index.html')]
    if proof['files']!=expected:
        raise RuntimeError('Receipt does not match verified payloads')
    atomic_json(folder/name,proof)


def main(action,scope,revision):
    if scope not in SCOPES or revision!=r.git('rev-parse','HEAD') or r.git('status','--porcelain'):
        raise RuntimeError('Mac source or scope mismatch')
    folder=root()/scope
    path=folder/'publish-plan.json'
    if action=='receive':
        receive(folder,sys.stdin.buffer)
    elif action=='send':
        send(folder,sys.stdout.buffer)
    elif action=='ready':
        if path.is_file():
            plan_files(path)
            print(plan_id(path))
    elif action=='publish':
        r.publish(path)
    elif action in PROOFS:
        sys.stdout.buffer.write((folder/action).read_bytes())
    else:
        raise ValueError('Unknown handoff action')


if __name__=='__main__':
    main(*sys.argv[1:])
