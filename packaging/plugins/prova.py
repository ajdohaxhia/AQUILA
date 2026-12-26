# Only on the trial branch: gets all that is on the list, goes on where one fails, and says what is wrong with each.
import collect, fnmatch, hashlib, json, os, pathlib, shutil, subprocess, sys, tempfile, time

platform, folder = sys.argv[1], pathlib.Path(sys.argv[2])
only = set(sys.argv[3:])
cache = folder.parent / "plugin-cache"
# Nothing is passed on from a trial, so the right text can wait.
collect.licence_text = lambda plugin: collect.HERE / "licences" / "GPL-3.0.txt"
shutil.rmtree(folder, ignore_errors=True)
folder.mkdir(parents=True)
packs, report = [], {}
for plugin in collect.PLUGINS:
    if only and plugin["id"] not in only:
        continue
    file = plugin["files"].get(platform) or plugin["files"].get("macos" if platform.startswith("macos-") else platform)
    said = report[plugin["id"]] = {}
    if not file:
        said["wrong"] = "no file"
        continue
    started = time.time()
    try:
        if not file["sha256"]:
            path = cache / "learn" / file["url"].rsplit("/", 1)[1].replace("%20", " ")
            path.parent.mkdir(parents=True, exist_ok=True)
            subprocess.run(["curl", "-sfL", "--retry", "4", "-o", str(path), file["url"]], check=True)
            file["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
            assert path.stat().st_size == file["size"], "another size"
            home = cache / file["sha256"][:16]
            home.mkdir(parents=True, exist_ok=True)
            path.replace(home / path.name)
        said["sha256"], said["url"] = file["sha256"], file["url"]
        said["data"] = [d["to"] for d in plugin.get("data", [])]
        bundles = collect.lay_out(plugin, file, platform, cache, folder)
        said["bundles"] = {b["path"]: sum(p.stat().st_size for p in (folder / plugin["id"] / b["path"]).rglob("*") if p.is_file()) or (folder / plugin["id"] / b["path"]).stat().st_size for b in bundles}
        places = plugin.get("places", {})
        places = places.get(platform) or places.get("macos" if platform.startswith("macos-") else platform) or {}
        said["folders"] = {p.name: [round(sum(f.stat().st_size for f in p.rglob("*") if f.is_file()) / 1e6, 1), sorted(x.name for x in p.iterdir())[:60]] for p in (folder / plugin["id"]).iterdir() if p.is_dir() and p.suffix not in (".clap", ".vst3")}
        packs.append({k: plugin[k] for k in ("id", "name", "by", "about", "licence", "source", "version", "kind")} | {"places": sorted(places.items()), "bundles": bundles})
    except BaseException as wrong:
        out = getattr(wrong, "output", None) or getattr(wrong, "stdout", None) or b""
        said["wrong"] = f"{type(wrong).__name__}: {wrong} {out[-600:].decode('utf-8', 'replace') if isinstance(out, bytes) else out}"
        shutil.rmtree(folder / plugin["id"], ignore_errors=True)
        try:
            with tempfile.TemporaryDirectory() as temp:
                into = pathlib.Path(temp) / "x"
                collect.unpack(cache / file["sha256"][:16] / file["url"].rsplit("/", 1)[1].replace("%20", " "), into)
                said["holds"] = sorted(str(p.relative_to(into)) for p in into.rglob("*"))[:120]
        except BaseException as again:
            said["holds"] = [f"{type(again).__name__}: {again}"]
    # What lies around the plug-ins in the archive: data that one of them may need.
    print(f"{plugin['id']}: {said.get('wrong') or ', '.join(f'{k} {v / 1e6:.1f} MB' for k, v in said['bundles'].items())} ({time.time() - started:.0f} s)", flush=True)
(folder / "packs.json").write_text(json.dumps(packs, indent=1, ensure_ascii=False), encoding="utf-8")
(folder / "report.json").write_text(json.dumps(report, indent=1, ensure_ascii=False), encoding="utf-8")
