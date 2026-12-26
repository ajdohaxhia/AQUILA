#!/usr/bin/env python3
# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""The plug-ins by others that come with AQUILA.

plugins.json names them: who made each, under which licence, where its source is, and its author's own release file for
every system with size and SHA-256. `take` says which of its files and folders come along, `leave` what of these does not.
A plug-in with sounds or
pictures beside it has them under `data`, another file of the same release: what is taken of it lands in the folder `to`.
Where the plug-in looks for such a folder in a place of its own, `places` says so for each system: `{data}` is where
programs keep what is the user's (AppData/Local, Library/Application Support, .local/share), `{roaming}` AppData/Roaming.

Some projects offer only their newest build, always under the same address. `keep` marks them: copies of their files lie
in a release of AQUILA's own (.github/workflows/keep-plugins.yml), and are taken from there once the author's are gone.

Nothing is built or changed here but this: of a file for two kinds of Mac only the asked one is kept, which has to be
signed again, and symbols for debuggers are dropped.

  collect.py get  <platform> <folder>   gets the files, checks them and lays out what AQUILA takes of each
  collect.py settle <platform> <folder> on a build machine: puts their folders where they look for them, as AQUILA does
  (plugin-check <folder>                tries every plug-in: tools/plugin-check)
  collect.py pack <folder> <out> [checked.json]
                                        packs those that passed, each by itself, with an index for the program

  collect.py keep <folder>              gets the files that are to be kept, named as `fetch` asks for them
  collect.py credits                    writes the table of them into CREDITS.md
  collect.py check                      the list is complete and the table is up to date

Platforms: macos-arm64, macos-x86_64, windows-x86_64, linux-x86_64. Tools used where a release needs them: hdiutil and
pkgutil on a Mac, 7z and innoextract on Windows, dpkg-deb on Linux. An installer that neither of the two opens is run
on Windows, but only on a build machine (CI is set there), which is thrown away afterwards.
"""
import fnmatch, hashlib, json, os, pathlib, re, shutil, stat, struct, subprocess, sys, tarfile, tempfile, time, urllib.request, zipfile

HERE = pathlib.Path(__file__).resolve().parent
PLUGINS = json.loads((HERE / "plugins.json").read_text(encoding="utf-8"))
KEPT = "https://github.com/ajdohaxhia/AQUILA/releases/download/plug-ins/"
ARCHIVES = (".zip", ".tar.gz", ".tgz", ".tar.xz", ".tar.bz2", ".tar.zst", ".7z", ".dmg", ".pkg", ".deb", ".exe", ".msi")


def run(*args, **kw):
    return subprocess.run([str(a) for a in args], check=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, **kw).stdout


def kept_name(file):
    return file["sha256"][:16] + "-" + re.sub(r"[^A-Za-z0-9._-]+", "-", file["url"].rsplit("/", 1)[1])


def fetch(file, cache):
    """The release file, from the cache when it is there; only ever the one whose sum is known."""
    path = cache / file["sha256"][:16] / file["url"].rsplit("/", 1)[1].replace("%20", " ")
    if not path.is_file():
        path.parent.mkdir(parents=True, exist_ok=True)
        url = file["url"]
        for attempt in range(5):
            try:
                request = urllib.request.Request(url, headers={"User-Agent": "aquila-build"})
                with urllib.request.urlopen(request, timeout=60) as src, open(path.with_suffix(".part"), "wb") as out:
                    shutil.copyfileobj(src, out, 1 << 20)
                break
            except OSError as error:
                if attempt == 4 or url != file["url"] and getattr(error, "code", 0) == 404:
                    raise
                print(f"  {error}, once more", flush=True)
                if getattr(error, "code", 0) == 404:
                    url = KEPT + kept_name(file)
                else:
                    time.sleep(5 * (attempt + 1))
        path.with_suffix(".part").replace(path)
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if digest != file["sha256"]:
        path.unlink()
        raise SystemExit(f"{file['url']}: its sum is {digest}, not {file['sha256']}")
    return path


def unpack(path, into):
    into.mkdir(parents=True, exist_ok=True)
    name = path.name.lower()
    if name.endswith(".zip"):
        if sys.platform == "darwin":
            run("ditto", "-x", "-k", path, into)
        else:
            with zipfile.ZipFile(path) as z:
                for item in z.infolist():
                    out = pathlib.Path(z.extract(item, into))
                    mode = item.external_attr >> 16
                    if os.name == "posix" and mode:
                        if stat.S_ISLNK(mode):
                            target = out.read_text()
                            out.unlink()
                            out.symlink_to(target)
                        elif out.is_file():
                            out.chmod(mode & 0o777 | 0o600)
    elif ".tar" in name or name.endswith(".tgz"):
        with tarfile.open(path) as t:
            t.extractall(into, filter="data")
    elif name.endswith(".dmg"):
        with tempfile.TemporaryDirectory() as mount:
            # Some ask to accept their licence first.
            run("hdiutil", "attach", "-nobrowse", "-readonly", "-noverify", "-mountpoint", mount, path, input=b"Y\n" * 40)
            try:
                for item in pathlib.Path(mount).iterdir():
                    if not item.is_symlink() and not item.name.startswith("."):
                        run("ditto", item, into / item.name)
            finally:
                run("hdiutil", "detach", "-force", mount)
    elif name.endswith(".pkg"):
        into.rmdir()
        run("pkgutil", "--expand-full", path, into)
    elif name.endswith(".deb"):
        run("dpkg-deb", "-x", path, into)
    elif name.endswith(".exe") and shutil.which("innoextract") and not subprocess.run(["innoextract", "-l", str(path)], capture_output=True).returncode:
        run("innoextract", "-s", "-d", into, path)
    elif subprocess.run(["7z", "x", "-y", f"-o{into}", str(path)], capture_output=True).returncode:
        if not (name.endswith(".exe") and os.name == "nt" and os.environ.get("CI")):
            raise SystemExit(f"{path.name}: nothing here opens it")
        install(path, into)


def install(path, into):
    """Takes what a silent installation adds to the folders of the plug-ins."""
    places = [pathlib.Path(os.environ["CommonProgramFiles"]) / kind for kind in ("CLAP", "VST3")]
    held = lambda: {p for place in places if place.is_dir() for p in place.rglob("*") if p.suffix.lower() in (".clap", ".vst3")}
    before = held()
    run(path, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", timeout=300)
    for new in sorted(held() - before):
        # A bundle holds a file of the same kind.
        if not any(above in before or above.suffix.lower() == ".vst3" for above in new.parents):
            shutil.copytree(new, into / new.name) if new.is_dir() else shutil.copy2(new, into / new.name)


# What the head of a program file says that it is for.
MACHINES = {"windows-x86_64": 0x8664, "linux-x86_64": 62}


def fits(place, platform):
    """Whether it is for this system: some archives hold the files for all, or for 32 bits as well."""
    if platform.startswith("macos-"):
        return place.is_dir() and (place / "Contents/MacOS").is_dir()
    for path in [place] if place.is_file() else sorted(p for p in place.rglob("*") if p.is_file()):
        with open(path, "rb") as f:
            head = f.read(4096)
        if platform.startswith("windows-") and head[:2] == b"MZ":
            at = struct.unpack_from("<I", head, 60)[0]
            if at + 6 <= len(head) and struct.unpack_from("<H", head, at + 4)[0] == MACHINES[platform]:
                return True
        elif platform.startswith("linux-") and head[:4] == b"\x7fELF" and struct.unpack_from("<H", head, 18)[0] == MACHINES[platform]:
            return True
    return False


def wanted(root, names, platform):
    """Where the bundles and folders called so lie, whatever is around them."""
    found = {}
    for folder, dirs, files in os.walk(root):
        for item in list(dirs) + files:
            place = pathlib.Path(folder) / item
            for name in names:
                if fnmatch.fnmatchcase(item, name) and item not in found and not item.startswith("._") and (not item.endswith((".clap", ".vst3")) or fits(place, platform)):
                    found[item] = place
        # What is inside a bundle is its own business.
        dirs[:] = [d for d in dirs if not d.endswith((".clap", ".vst3", ".component", ".lv2", ".app")) and d != "__MACOSX"]
    return found


def licence_text(plugin):
    """Its own, where it names the people who hold the rights; else the common text."""
    own = HERE / "licences" / f"{plugin['id']}.txt"
    return own if own.is_file() else HERE / "licences" / (plugin["licence"].removesuffix("-only").removesuffix("-or-later") + ".txt")


def take(plugin, file, platform, cache, into):
    """Puts what is wanted of a release file into a folder, and says what that is."""
    path = fetch(file, cache)
    into.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        queue, depth, taken = [path], 0, {}
        while queue and depth < 4:
            # A disk image may hold an installer, and that one more.
            nested = []
            for k, archive in enumerate(queue):
                out = pathlib.Path(temp) / f"{depth}-{k}"
                unpack(archive, out)
                for name, place in wanted(out, file["take"], platform).items():
                    taken.setdefault(name, place)
                nested += [p for p in out.rglob("*") if p.is_file() and p.name.lower().endswith(ARCHIVES)]
            if all(any(fnmatch.fnmatchcase(t, name) for t in taken) for name in file["take"]):
                break
            queue, depth = nested, depth + 1
        missing = [n for n in file["take"] if not any(fnmatch.fnmatchcase(t, n) for t in taken)]
        if missing:
            raise SystemExit(f"{plugin['id']}: no {', '.join(missing)} in {path.name}")
        for name, place in taken.items():
            if place.is_dir():
                shutil.copytree(place, into / name, symlinks=True, ignore=shutil.ignore_patterns(".DS_Store", *file.get("leave", [])))
            else:
                shutil.copy2(place, into / name)
    return taken


def lay_out(plugin, file, platform, cache, folder):
    into = folder / plugin["id"]
    taken = [name for name in take(plugin, file, platform, cache, into) if name.endswith((".clap", ".vst3"))]
    for data in plugin.get("data", []):
        take(plugin, data, platform, cache, into / data["to"])
    for name in taken:
        lighten(into / name, platform)
    shutil.copy(licence_text(plugin), into / "LICENCE.txt")
    (into / "SOURCE.txt").write_text(f"{plugin['name']} {plugin['version']} by {plugin['by']}\nLicence: {plugin['licence']}\nSource: {plugin['source']}\nThis file: {file['url']}\n", encoding="utf-8")
    return [{"path": name, "format": name.rsplit(".", 1)[1]} | asks_for(into / name, platform) for name in sorted(taken)]


def asks_for(bundle, platform):
    """The macOS that a bundle needs at least, as its program file says: AQUILA itself runs on older ones than some."""
    if not platform.startswith("macos-"):
        return {}
    least, command = (0, 0), ""
    for path in (bundle / "Contents/MacOS").iterdir():
        for line in run("vtool", "-show-build", path).decode().splitlines():
            name, _, value = line.strip().partition(" ")
            command = value.strip() if name == "cmd" else command
            # Older files say it in a command of its own, where the newer ones have the linker's version.
            if name == "minos" or name == "version" and command == "LC_VERSION_MIN_MACOSX":
                least = max(least, tuple(int(n) for n in value.split(".")[:2]))
    return {"system": "%d.%d" % least}


def lighten(bundle, platform):
    files = [bundle] if bundle.is_file() else [p for p in bundle.rglob("*") if p.is_file() and not p.is_symlink()]
    if platform.startswith("macos-"):
        arch = platform[6:]
        for path in files:
            with open(path, "rb") as f:
                magic = f.read(4)
            if magic in (b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"):
                archs = run("lipo", "-archs", path).decode().split()
                if arch not in archs:
                    raise SystemExit(f"{path}: only {archs}")
                if len(archs) > 1:
                    run("lipo", path, "-thin", arch, "-output", path)
        run("codesign", "--force", "--deep", "--sign", "-", bundle)
    elif platform.startswith("linux-"):
        for path in files:
            with open(path, "rb") as f:
                if f.read(4) == b"\x7fELF":
                    subprocess.run(["strip", "--strip-unneeded", str(path)], check=False)


def get(platform, folder, only):
    folder = pathlib.Path(folder)
    cache = pathlib.Path(os.environ.get("AQUILA_PLUGIN_CACHE", folder.parent / "plugin-cache"))
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    packs = []
    for plugin in PLUGINS:
        files = plugin["files"]
        file = files.get(platform) or files.get("macos" if platform.startswith("macos-") else platform)
        if not file or only and plugin["id"] not in only:
            continue
        print(f"{plugin['id']}: {file['size'] / 1e6:.1f} MB", flush=True)
        bundles = lay_out(plugin, file, platform, cache, folder)
        places = plugin.get("places", {})
        places = places.get(platform) or places.get("macos" if platform.startswith("macos-") else platform) or {}
        packs.append({k: plugin[k] for k in ("id", "name", "by", "about", "licence", "source", "version", "kind")} | {"places": sorted(places.items()), "bundles": bundles})
    (folder / "packs.json").write_text(json.dumps(packs, indent=1, ensure_ascii=False), encoding="utf-8")
    size = sum(p.stat().st_size for p in folder.rglob("*") if p.is_file())
    print(f"{len(packs)} packs, {size / 1e6:.0f} MB laid out")


def settle(platform, folder):
    if not os.environ.get("CI"):
        raise SystemExit("this is for build machines: it writes where the user's own plug-ins keep their data")
    home = pathlib.Path.home()
    data, roaming = {"darwin": (home / "Library/Application Support",) * 2, "win32": (pathlib.Path(os.environ.get("LOCALAPPDATA", "")), pathlib.Path(os.environ.get("APPDATA", "")))}.get(sys.platform, (home / ".local/share",) * 2)
    for entry in json.loads((pathlib.Path(folder) / "packs.json").read_text(encoding="utf-8")):
        for inside, place in entry["places"]:
            root, name = place.split("/", 1)
            shutil.copytree(pathlib.Path(folder) / entry["id"] / inside, (roaming if root == "{roaming}" else data) / name, dirs_exist_ok=True)


def pack(folder, out, checked=None):
    """`checked`: the trial of the same plug-ins for another processor, where this one's cannot run."""
    folder, out = pathlib.Path(folder), pathlib.Path(out)
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    index, total = [], 0
    for entry in json.loads(pathlib.Path(checked or folder / "checked.json").read_text(encoding="utf-8")):
        if not (folder / entry["id"]).is_dir():
            continue
        entry["bundles"] = [{k: b[k] for k in ("path", "format", "system", "plugins") if k in b} for b in entry["bundles"] if b["plugins"]]
        if not entry["bundles"]:
            print(f"left out: {entry['id']}")
            continue
        name = f"{entry['id']}.zip"
        root = folder / entry["id"]
        with zipfile.ZipFile(out / name, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for path in sorted(root.rglob("*")):
                inside = path.relative_to(root).as_posix()
                if path.is_symlink():
                    link = zipfile.ZipInfo(inside)
                    link.external_attr = (stat.S_IFLNK | 0o777) << 16
                    z.writestr(link, os.readlink(path))
                elif path.is_file():
                    z.write(path, inside)
        entry["file"], entry["sha256"] = name, hashlib.sha256((out / name).read_bytes()).hexdigest()
        total += (out / name).stat().st_size
        index.append(entry)
    (out / "index.json").write_text(json.dumps(index, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    held = sum(len(b["plugins"]) for e in index for b in e["bundles"])
    print(f"{len(index)} packs with {held} plug-ins, {total / 1e6:.0f} MB")


def keep(folder):
    folder = pathlib.Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    for plugin in PLUGINS:
        for file in [*plugin["files"].values(), *plugin.get("data", [])] if plugin.get("keep") else []:
            if not (folder / kept_name(file)).exists():
                shutil.copy(fetch(file, folder.parent / "plugin-cache"), folder / kept_name(file))
                print(f"{plugin['id']}: {kept_name(file)}", flush=True)


CREDITS = HERE.parents[1] / "CREDITS.md"
FROM, TO = "<!-- plug-ins by others: written by packaging/plugins/collect.py -->\n", "<!-- end of the plug-ins by others -->"


def table():
    rows = ["| Plug-in | What it is | By | Licence |", "| --- | --- | --- | --- |"]
    for p in sorted(PLUGINS, key=lambda p: p["name"].lower()):
        rows.append(f"| [{p['name']}]({p['source']}) {p['version'].removeprefix('v')} | {p['about']} | {p['by']} | {p['licence']} |")
    return "\n".join(rows) + "\n"


def credits(write):
    text = CREDITS.read_text(encoding="utf-8")
    head, rest = text.split(FROM)
    new = head + FROM + table() + TO + rest.split(TO, 1)[1]
    if write:
        CREDITS.write_text(new, encoding="utf-8")
    elif new != text:
        raise SystemExit("CREDITS.md is not up to date: python3 packaging/plugins/collect.py credits")


def check():
    ids = [p["id"] for p in PLUGINS]
    assert len(set(ids)) == len(ids), "an id twice"
    for p in PLUGINS:
        name = p["id"]
        assert not set(p) - {"data", "places", "keep"} ^ {"id", "name", "by", "about", "licence", "source", "version", "kind", "files"}, f"{name}: {sorted(p)}"
        assert licence_text(p).is_file(), f"{name}: no text of its licence, {p['licence']}"
        assert {"windows-x86_64", "linux-x86_64"} <= set(p["files"]) and any(k.startswith("macos") for k in p["files"]), f"{name}: not for all systems"
        for file in [*p["files"].values(), *p.get("data", [])]:
            assert set(file) - {"to", "leave"} == {"url", "size", "sha256", "take"} and len(file["sha256"]) == 64 and file["url"].startswith("https://") and file["take"], f"{name}: {file}"
    credits(False)
    print(f"{len(PLUGINS)} projects, {sum(p['files']['windows-x86_64']['size'] for p in PLUGINS) / 1e6:.0f} MB of files for Windows")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["get", platform, folder, *only]:
            get(platform, folder, only)
        case ["settle", platform, folder]:
            settle(platform, folder)
        case ["pack", folder, out, *checked]:
            pack(folder, out, *checked)
        case ["keep", folder]:
            keep(folder)
        case ["credits"]:
            credits(True)
        case ["check"]:
            check()
        case _:
            raise SystemExit(__doc__)
