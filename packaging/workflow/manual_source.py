"""Verify the independently published source and sign the compatible desktop payloads."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import time
from urllib.error import HTTPError
from urllib.parse import quote
from urllib.request import Request, urlopen
import zipfile

from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat, load_pem_private_key

from checkpoints import atomic_json, digest
import release as r
from private_build import private_source, public_source_bytes


SOURCE_NAME = "ML Studio Source.zip"
DESKTOP = {
    "windows-x64": ("updates/windows-x64", "ML Studio.exe"),
    "linux-x64": ("updates/ml-linux-x64", "ml-studio"),
}


def source_paths(version, mac_only):
    prefixes = ("updates/windows-x64",) if mac_only else tuple(entry[0] for entry in DESKTOP.values())
    return [f"{prefix}/{version}/{SOURCE_NAME}" for prefix in prefixes]


def validate_archive(path):
    archive = zipfile.ZipFile(path)
    with archive:
        members = archive.namelist()
        if len(set(members)) != len(members) or any(
            not name.startswith("Source/") or ".." in name.split("/") or "\\" in name
            or private_source(name.removeprefix("Source/").rstrip("/"))
            for name in members
        ):
            raise RuntimeError("Unexpected or private path in manually uploaded source")
        expected = subprocess.check_output(["git", "ls-files", "-z"], cwd=r.ROOT).decode().split("\0")
        for name in expected:
            file = r.ROOT / name
            if name and file.is_file() and not private_source(name) and file.suffix not in {".pem", ".key", ".enc"} and file.name != ".env":
                if archive.read("Source/" + name).replace(b"\r\n", b"\n") != public_source_bytes(name, file.read_bytes()).replace(b"\r\n", b"\n"):
                    raise RuntimeError("Public source differs from the release revision at " + name)
        worker = archive.read("Source/packaging/visualizer/AudioVisualizer-worker-source.zip")
        config = json.loads((r.ROOT/'packaging/visualizer/video-tools.json').read_text())
        if hashlib.sha256(worker).hexdigest() != config['renderer_source_sha256']:
            raise RuntimeError("Visualizer worker source does not match the binary")
        archive.getinfo("Source/plugins/lemon-master-assistant/JUCE/modules/juce_core/juce_core.h")


def require_manual_source(out, mac_only):
    paths = source_paths(r.version(), mac_only)
    urls = [r.BASE + quote(path) for path in paths]
    receipt = {'version': r.version(), 'commit': r.git('rev-parse', 'HEAD'), 'urls': urls}
    atomic_json(out/"MANUAL-SOURCE-REQUIRED.json", receipt)
    expected = None
    with tempfile.TemporaryDirectory(prefix="verify-manual-source-", dir=out) as folder:
        source_file = Path(folder)/SOURCE_NAME
        for url in urls:
            sha = hashlib.sha256()
            length = 0
            request = Request(url + '?check=' + str(time.time_ns()), headers={'Cache-Control': 'no-cache'})
            try:
                with urlopen(request, timeout=120) as response:
                    with source_file.open("wb") as file:
                        while block := response.read(1024 * 1024):
                            length += len(block)
                            if length > 512 * 1024 * 1024:
                                raise RuntimeError("Manual source exceeds the installed updater's file size limit")
                            sha.update(block)
                            if expected is None:
                                file.write(block)
            except HTTPError as error:
                if error.code == 404:
                    raise RuntimeError(f"Build {r.version()} is staged. Upload its corresponding source manually before publishing: {url}") from error
                raise
            actual = dict(name=SOURCE_NAME, size=length, sha256=sha.hexdigest())
            if expected is None:
                validate_archive(source_file)
                expected = actual
            elif actual != expected:
                raise RuntimeError("Windows and Linux must serve the identical manually uploaded source archive")
    verified = out/"MANUAL-SOURCE-VERIFIED.json"
    atomic_json(verified, dict(receipt, file=expected))
    return expected, [verified]


def sign_desktop_feeds(plan, out, source, notes):
    plan = Path(plan)
    data = json.loads(plan.read_text())
    version = data['version']
    key = load_pem_private_key((r.PRIVATE/'update-signing-key.pem').read_bytes(), None)
    if key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex() != (
        r.ROOT/'crates/os-app/src/update-public-key.hex'
    ).read_text().strip():
        raise RuntimeError("Desktop signing key does not match the application")
    files_by_path = {entry['path']: entry for entry in data['files']}
    if any(entry['path'].endswith("/" + SOURCE_NAME) for entry in data['files']):
        raise RuntimeError("Source uploads must be kept out of the binary publication plan")
    for platform, (prefix, executable) in DESKTOP.items():
        files = []
        for name in (executable, "THIRD-PARTY-NOTICES.txt", "LICENSE"):
            entry = files_by_path[f"{prefix}/{version}/{name}"]
            payload_file = plan.parent / entry['local']
            files.append(dict(name=name, sha256=entry['sha256'], size=payload_file.stat().st_size))
        files.insert(1, source)
        summary = (notes['title'] + " — " + " ".join(notes['changes'][:2]))[:3000]
        manifest = dict(product='ml-studio-michael-lane-'+platform, version=version,
                        label=r.display_version(), notes=summary, files=files)
        payload = json.dumps(manifest, separators=(',', ':'), ensure_ascii=True)
        signature = key.sign(payload.encode())
        key.public_key().verify(signature, payload.encode())
        for rel in (f"{prefix}/{version}/signed.json", f"{prefix}/stable.json"):
            file = out/rel
            file.parent.mkdir(parents=True, exist_ok=True)
            atomic_json(file, dict(payload=payload, signature=signature.hex()))
            data['files'].append(dict(path=rel, local=file.relative_to(plan.parent).as_posix(), sha256=digest(file)))
    finished = plan.with_name("desktop-signed-plan.json")
    atomic_json(finished, data)
    return finished
