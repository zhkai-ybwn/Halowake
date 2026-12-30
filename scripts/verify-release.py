"""Offline release checks. Invoke from the source root, without signing credentials."""

import csv
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import os
import re
import struct
import shutil
import subprocess
import sys
import tarfile

EVIDENCE = Path("docs/audits/2026-12-comprehensive/evidence")
DECISIONS = EVIDENCE / "second-batch-advisory-review.csv"
INPUTS = ["package.json", "package-lock.json", "src-tauri/Cargo.toml",
          "src-tauri/Cargo.lock", DECISIONS.as_posix()]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def review(today):
    evidence = json.loads((EVIDENCE / "second-batch-inputs.json").read_text(encoding="utf-8"))
    for name in INPUTS:
        digest = hashlib.sha256(Path(name).read_bytes().replace(b"\r\n", b"\n")).hexdigest()
        require(digest == evidence.get(name), "Dependency review is stale for " + name)

    groups = {}
    with (EVIDENCE / "advisories.csv").open(encoding="utf-8-sig", newline="") as stream:
        for row in csv.DictReader(stream):
            if row["观察范围"] in {"npm 开发树", "npm 非开发树，未见渲染代码", "四目标 normal 图外"}:
                continue
            key = (row["生态"], row["组件"], row["锁定版本"], row["同包同版本归并标识"])
            groups.setdefault(key, set()).add(row["上游分级"])

    require(len(groups) == 76, "Expected the 76 original distribution advisory groups")
    with DECISIONS.open(encoding="utf-8-sig", newline="") as stream:
        review_decisions(groups, csv.DictReader(stream), today)
    print("All 76 distribution advisory groups have current decisions.")


def review_decisions(groups, rows, today):
    remaining = groups.copy()
    for item in rows:
        key = (item["生态"], item["组件"], item["原版本"], item["归并编号"])
        levels = remaining.pop(key, None)
        require(levels and all(item.values()), "Missing, extra or duplicate review record")
        verdict = item["处置"]
        require(verdict in {"修复", "排除", "限期复核"}, "Blocking advisory remains unresolved")
        if verdict == "限期复核":
            require(not levels.intersection({"CRITICAL", "HIGH"}), "Unresolved high severity advisory")
        checked = datetime.strptime(item["复核日"], "%Y-%m-%d").date()
        deadline = datetime.strptime(item["复查截止"], "%Y-%m-%d").date()
        require(checked <= today <= deadline, "Expired dependency review for " + item["组件"])
    require(not remaining, "Incomplete release review")


def load_json(file):
    def unique(fields):
        require(len(dict(fields)) == len(fields), "Duplicate JSON key")
        return dict(fields)

    return json.loads(Path(file).read_text(encoding="utf-8"), object_pairs_hook=unique)


def targets(version):
    prefix = f"Halowake_{version}_"
    return {
        **dict.fromkeys(["windows-x86_64", "windows-x86_64-nsis"], prefix + "x64-setup.exe"),
        **dict.fromkeys(["linux-x86_64", "linux-x86_64-appimage"], prefix + "amd64.AppImage"),
        "linux-x86_64-deb": prefix + "amd64.deb",
        **dict.fromkeys(["darwin-x86_64", "darwin-aarch64", "darwin-x86_64-app",
                         "darwin-aarch64-app"], "Halowake_universal.app.tar.gz"),
    }


def verify_manifest(manifest, signatures, version, base):
    expected = targets(version)
    require(manifest["version"] == version, "Mismatched updater version")
    platforms = manifest["platforms"]
    require(platforms.keys() == expected.keys(), "Missing or unexpected platform mapping")
    require(signatures.keys() == set(expected.values()), "Missing or unexpected signature")
    for target, name in expected.items():
        entry = platforms[target]
        require(entry["url"] == base + name, "Unexpected update URL for " + target)
        require(signatures[name].strip() and entry["signature"] == signatures[name],
                "Signature does not match its asset for " + target)


def inventory(metadata, version, base):
    require(metadata["draft"] is True and metadata["prerelease"] is False
            and metadata["tag_name"] == "v" + version, "Expected an unpublished release for this tag")
    signed = set(targets(version).values())
    names = signed | {name + ".sig" for name in signed} | {"latest.json", f"Halowake_{version}_universal.dmg"}
    items = metadata["assets"]
    require(len(items) == len(names) and {a["name"] for a in items} == names, "Unexpected draft assets")
    # Until publication GitHub can use a temporary tag in all draft URLs.
    prefixes = {a["browser_download_url"].removesuffix(a["name"]) for a in items}
    require(len(prefixes) == 1, "Inconsistent draft asset URLs")
    prefix = prefixes.pop()
    root = base.removesuffix("v" + version + "/")
    require(prefix == base or re.fullmatch(re.escape(root) + r"untagged-[A-Za-z0-9_-]+/", prefix),
            "Unexpected draft release URL")
    snapshot = {}
    for item in items:
        name = item["name"]
        require(item["state"] == "uploaded" and item["size"] > 0
                and item["browser_download_url"] == prefix + name
                and re.fullmatch(r"sha256:[a-f0-9]{64}", item["digest"] or ""), "Invalid draft asset " + name)
        snapshot[name] = (item["id"], item["size"], item["digest"], prefix)
    return metadata["id"], snapshot


def check_mac(path):
    # Inspect the universal binary without writing archive entries to disk.
    with tarfile.open(path, "r:gz") as bundle:
        files = [m for m in bundle if m.name.removeprefix("./") == "Halowake.app/Contents/MacOS/Halowake"]
        require(len(files) == 1 and files[0].isfile(), "Missing bundled macOS executable")
        binary = bundle.extractfile(files[0])
        magic, count = struct.unpack(">II", binary.read(8))
        require(magic in (0xCAFEBABE, 0xCAFEBABF) and count == 2, "Expected a universal macOS binary")
        stride = 20 if magic == 0xCAFEBABE else 32
        header = binary.read(stride * count)
        arches = set()
        for i in range(count):
            cpu, _, offset, size = struct.unpack_from(">IIII" if stride == 20 else ">IIQQ", header, i * stride)
            require(size >= 32 and offset + size <= files[0].size, "Invalid Mach-O slice")
            binary.seek(offset)
            require(struct.unpack("<II", binary.read(8)) == (0xFEEDFACF, cpu), "Mismatched Mach-O slice")
            arches.add(cpu)
        require(arches == {0x01000007, 0x0100000C}, "Missing Intel or ARM macOS executable")


def check_formats(directory, version):
    names = targets(version)
    nsis = directory / names["windows-x86_64"]
    # NSIS may use a 32-bit launcher. Inspect the installed executable, never run it.
    pe = subprocess.check_output(["7z", "x", "-so", "-bd", str(nsis), "Halowake.exe"])
    require(pe[:2] == b"MZ", "Missing Windows executable")
    offset = struct.unpack_from("<I", pe, 60)[0]
    require(pe[offset:offset + 6] == b"PE\0\0\x64\x86", "Expected Windows x64")
    with (directory / names["linux-x86_64"]).open("rb") as stream:
        elf = stream.read(20)
        require(elf[:6] == b"\x7fELF\x02\x01" and elf[8:11] == b"AI\x02"
                and elf[18:20] == b"\x3e\0", "Expected a Linux x64 AppImage")
    deb = directory / names["linux-x86_64-deb"]
    for field, expected in [("Architecture", "amd64"), ("Version", version)]:
        value = subprocess.check_output(["dpkg-deb", "--field", str(deb), field], text=True)
        require(value.strip() == expected, "Unexpected Debian package " + field)
    check_mac(directory / names["darwin-x86_64"])
    with (directory / f"Halowake_{version}_universal.dmg").open("rb") as stream:
        stream.seek(-512, 2)
        require(stream.read(4) == b"koly", "Invalid DMG trailer")


def verify_assets(directory, snapshot, version, base, pubkey, verifier):
    require({p.name for p in directory.iterdir()} == snapshot.keys(), "Download set differs from draft")
    for name, (_, size, digest, _) in snapshot.items():
        file = directory / name
        require(file.is_file() and not file.is_symlink() and file.stat().st_size == size, "Wrong size for " + name)
        checksum = hashlib.sha256()
        with file.open("rb") as stream:
            for data in iter(lambda: stream.read(1024 * 1024), b""):
                checksum.update(data)
        require("sha256:" + checksum.hexdigest() == digest, "Digest mismatch for " + name)
        print(name, size, digest)

    signatures = {name: (directory / (name + ".sig")).read_bytes().decode("ascii")
                  for name in set(targets(version).values())}
    verify_manifest(load_json(directory / "latest.json"), signatures, version, base)
    for name in sorted(signatures):
        # The macOS archive is signed under the original Tauri bundle name.
        original = "Halowake.app.tar.gz" if name.endswith(".app.tar.gz") else name
        subprocess.run([verifier, str(directory / name), pubkey, version, original], check=True)
    check_formats(directory, version)


def build_record(platform, source, files):
    require(re.fullmatch(r"[a-f0-9]{40}", source), "Expected a source commit")
    return {"platform": platform, "source": source, "files": files}


def verify_record(record, platform, source, files):
    require(record == build_record(platform, source, files), "Build source or content mismatch")


def packages(version):
    names = targets(version)
    return {
        "windows": [names["windows-x86_64"]],
        "linux": [names["linux-x86_64"], names["linux-x86_64-deb"]],
        "macos": [names["darwin-x86_64"], f"Halowake_{version}_universal.dmg"],
    }


def digests(folder, names):
    result = {}
    for name in names:
        path = folder / name
        require(path.is_file() and not path.is_symlink() and path.stat().st_size, "Missing " + name)
        with path.open("rb") as stream:
            h = hashlib.sha256()
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                h.update(chunk)
            result[name] = h.hexdigest()
    return result


def stage(platform, bundles, out, version, source):
    out.mkdir()
    names = packages(version)[platform]
    for name in names:
        if name.endswith(".app.tar.gz"):
            app = bundles / "macos/Halowake.app"
            require(app.is_dir() and not app.is_symlink(), "Missing app bundle")
            with tarfile.open(out / name, "w:gz") as archive:
                archive.add(app, arcname=app.name)
        else:
            hits = list(bundles.glob("*/" + name))
            require(len(hits) == 1 and not hits[0].is_symlink(), "Expected one " + name)
            shutil.copyfile(hits[0], out / name)
    record = build_record(platform, source, digests(out, names))
    (out / "build.json").write_text(json.dumps(record), encoding="utf-8")
    print(json.dumps(record))


def collect(inputs, out, version, source):
    out.mkdir()
    expected = packages(version)
    require({d.name for d in inputs.iterdir()} == {"unsigned-" + p for p in expected}, "Unexpected builds")
    for platform, names in expected.items():
        folder = inputs / ("unsigned-" + platform)
        require(not folder.is_symlink() and {f.name for f in folder.iterdir()} == set(names) | {"build.json"},
                "Unexpected build files")
        for name in names:
            require(not (folder / name).is_symlink(), "Unexpected link")
            shutil.copyfile(folder / name, out / name)
        verify_record(load_json(folder / "build.json"), platform, source, digests(out, names))
    check_formats(out, version)


def write_manifest(folder, version, base):
    names = targets(version)
    signatures = {name: (folder / (name + ".sig")).read_text(encoding="ascii").strip()
                  for name in set(names.values())}
    manifest = {
        "version": version,
        "pub_date": datetime.now(timezone.utc).isoformat(),
        "notes": Path(f"docs/releases/v{version}.md").read_text(encoding="utf-8"),
        "platforms": {target: {"url": base + name, "signature": signatures[name]}
                      for target, name in names.items()},
    }
    verify_manifest(manifest, signatures, version, base)
    (folder / "latest.json").write_text(json.dumps(manifest, ensure_ascii=False), encoding="utf-8")


def main(args):
    review(datetime.now(timezone.utc).date())
    if args == ["review"]:
        return
    action, *params = args
    config = load_json("src-tauri/tauri.conf.json")
    updater = config["plugins"]["updater"]
    version = config["version"]
    require(re.fullmatch(r"\d+\.\d+\.\d+", version) and os.environ["GITHUB_REF_NAME"] == "v" + version
            and load_json("package.json")["version"] == version, "Inconsistent release version")
    root = "https://github.com/" + os.environ["GITHUB_REPOSITORY"] + "/releases/"
    require(updater["endpoints"] == [root + "latest/download/latest.json"]
            and updater["requireSignedVersion"] is True, "Updater configuration mismatch")
    base = root + "download/v" + version + "/"
    if action == "stage":
        platform, bundles, output = params
        return stage(platform, Path(bundles), Path(output), version, os.environ["GITHUB_SHA"])
    if action == "collect":
        inputs, output = params
        return collect(Path(inputs), Path(output), version, os.environ["GITHUB_SHA"])
    if action == "manifest":
        folder, = params
        return write_manifest(Path(folder), version, base)
    if action == "preflight":
        folder, verifier = params
        folder = Path(folder)
        files = [f.name for f in folder.iterdir()]
        required = {n for names in packages(version).values() for n in names}
        required.update(n + ".sig" for n in targets(version).values())
        require(set(files) == required | {"latest.json"}, "Unexpected signed files")
        snapshot = {n: (None, (folder / n).stat().st_size, "sha256:" + h, base)
                    for n, h in digests(folder, files).items()}
        return verify_assets(folder, snapshot, version, base, updater["pubkey"], verifier)
    metadata, *rest = params
    before = inventory(load_json(metadata), version, base)
    if action == "inventory" and not rest:
        return
    if action == "assets":
        folder, verifier = rest
        verify_assets(Path(folder), before[1], version, base, updater["pubkey"], verifier)
    elif action == "unchanged":
        current, = rest
        require(before == inventory(load_json(current), version, base), "Draft changed during validation")
    else:
        raise SystemExit("Unknown release check")


if __name__ == "__main__":
    main(sys.argv[1:])
