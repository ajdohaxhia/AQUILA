"""Write a verified, revision-pinned private source archive on E: only."""
import datetime
from pathlib import Path
import subprocess
import sys
import zipfile

from checkpoints import atomic_json, digest, exclusive
import release
import storage


def save():
    root = release.shared_folder()
    storage.free_space(root)
    with exclusive(root/'snapshot.lock'):
        release.sync()
        revision = release.git('rev-parse','HEAD')
        version = release.version()
        stamp = datetime.datetime.now().strftime('%Y%m%d-%H%M%S')
        folder = root / f'{version}-{stamp}'
        folder.mkdir()
        archive = folder / 'Lemon Studio Source.zip'
        subprocess.run([sys.executable,release.ROOT/'packaging/export-source.py',archive],
                       cwd=release.ROOT,check=True)
        if release.git('rev-parse','HEAD') != revision or release.git('status','--porcelain'):
            raise RuntimeError('Source changed during backup')
        with zipfile.ZipFile(archive) as check:
            if check.testzip() is not None or not check.namelist():
                raise RuntimeError('Invalid source archive')
        record = dict(version=version,commit=revision,source=archive.relative_to(root).as_posix(),
                      sha256=digest(archive),download_page=release.DOWNLOAD_PAGE)
        atomic_json(root/'LATEST.json',record)
        print('Verified local source snapshot:',archive)


if __name__ == '__main__':
    save()
