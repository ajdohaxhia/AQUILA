"""Keep direct download buttons in sync with the platform manifests."""
import re
from urllib.parse import quote, urljoin

PLATFORMS = ('windows', 'linux', 'mac-arm64', 'mac-x86_64')


def render(page, manifests, base):
    """Render eight direct hrefs and four build labels from the same manifests."""
    html = page.decode('utf-8')

    def replace_once(pattern, href):
        nonlocal html
        html, count = re.subn(pattern, lambda match: match[1] + href + '"', html)
        if count != 1:
            raise ValueError(f'Expected one matching download link, found {count}: {pattern}')

    def link(platform, key):
        manifest = manifests[platform]
        path = manifest[key]
        folder = (r'(?:mac|updates/windows-x64)' if key == 'source' and platform.startswith('mac-') else
                  r'updates(?:/windows-x64|/ml-linux-x64)?' if key == 'source' and platform == 'linux' else
                  r'updates(?:/windows-x64)?' if key == 'source' else
                  'mac' if platform.startswith('mac-') else 'downloads' if platform == 'windows' else 'linux')
        if not re.fullmatch(rf'{folder}/{int(manifest["version"])}/[A-Za-z0-9 _.-]+', path) or '..' in path:
            raise ValueError(f'Invalid {platform} {key}: {path}')
        return urljoin(base, quote(path))

    for platform in PLATFORMS:
        group = rf'<div class="download-group" data-platform="{platform}">\s*'
        replace_once('(' + group + r'<a class="button" href=")[^"]*"', link(platform, 'url'))
        source = rf'<a data-source-platform="{platform}" href="'
        replace_once('(' + source + r')[^"]*"', link(platform, 'source'))
        label = group + r'<a\b[^>]*>[^<]*</a>\s*<span class="download-build">Build '
        html, count = re.subn('(' + label + r')\d+(</span>)',
                              lambda match: match[1] + str(int(manifests[platform]['version'])) + match[2], html)
        if count != 1:
            raise ValueError(f'Expected one build label for {platform}, found {count}')
    return html.encode('utf-8')
