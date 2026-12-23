"""Authenticode for Windows release artifacts. Update-feed signing is separate."""

import json
from pathlib import Path
import re
import subprocess
from urllib.parse import urlsplit


def settings(config, build=None):
    entry = config.get('windows_signing', {})
    if not isinstance(entry, dict):
        raise RuntimeError('windows_signing must be an object in pipeline.json')
    # This machine may use feed-only signing for a specifically authorized release.
    if isinstance(build, int) and entry == {'feed_only_build': build}:
        return None
    tool = Path(entry.get('signtool', ''))
    timestamp = entry.get('timestamp_url', '')
    thumbprint = entry.get('thumbprint', '')
    library = Path(entry.get('artifact_signing_dlib', ''))
    metadata = Path(entry.get('artifact_signing_metadata', ''))
    if not tool.is_file() or urlsplit(timestamp).scheme not in ('http', 'https') or not urlsplit(timestamp).hostname:
        raise RuntimeError('Configure windows_signing.signtool and windows_signing.timestamp_url in pipeline.json')
    if thumbprint:
        if not re.fullmatch(r'[0-9a-fA-F]{40}', thumbprint) or entry.get('artifact_signing_dlib') or entry.get('artifact_signing_metadata'):
            raise RuntimeError('Provide only a 40-character Windows code-signing certificate thumbprint')
        identity = ['/sha1', thumbprint]
        if entry.get('local_machine', False):
            identity.append('/sm')
    elif library.is_file() and metadata.is_file():
        identity = ['/dlib', str(library), '/dmdf', str(metadata)]
    else:
        raise RuntimeError('Configure a Windows code-signing certificate or an Artifact Signing profile in pipeline.json')
    return tool, timestamp, identity


def read_settings(build):
    config = Path.home() / '.lemon-studio-release' / 'pipeline.json'
    return settings(json.loads(config.read_text(encoding='utf-8-sig')), build)


def verify(tool, path):
    subprocess.run([str(tool), 'verify', '/pa', '/all', '/tw', str(path)], check=True)


def sign(signing, path):
    if signing is None:
        print(f'Windows publisher signature omitted for this build: {Path(path).name}')
        return
    tool, timestamp, identity = signing
    subprocess.run([str(tool), 'sign', '/fd', 'SHA256', '/tr', timestamp,
                    '/td', 'SHA256', *identity, str(path)], check=True)
    verify(tool, path)
