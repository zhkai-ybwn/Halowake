"""Compare diagnostic content on the pinned Windows toolchain without rewriting Rust files."""
from collections import Counter, defaultdict
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BASELINE = ROOT / "scripts" / "baselines" / "rust-quality.json"


def fingerprint(parts):
    return sha256(json.dumps(parts, ensure_ascii=False).encode()).hexdigest()[:20]


def relative(path):
    # rustfmt emits absolute paths (including Windows extended paths), Clippy crate paths.
    return path.replace("\\", "/").rsplit("/src-tauri/", 1)[-1].removeprefix("src-tauri/")


def collect(diagnostics, diff, status):
    found = {"clippy": defaultdict(list), "rustfmt": defaultdict(list)}
    seen = set()
    for row in diagnostics:
        if row.get("reason") != "compiler-message":
            continue
        message = row["message"]
        if message["level"] != "warning":
            continue
        span = next((s for s in message["spans"] if s["is_primary"]), None)
        if not span or not message.get("code"):
            raise ValueError("Unclassified Rust warning: " + message["message"])
        # A macro's primary span can point into the machine-specific Rust sysroot.
        while span.get("expansion"):
            span = span["expansion"]["span"]
        path = relative(span["file_name"])
        if path.startswith("/") or re.match(r"^[A-Za-z]:", path):
            raise ValueError("Rust warning outside the crate: " + message["message"])
        rule = message["code"]["code"]
        location = (path, span["line_start"], span["column_start"], rule)
        if location in seen:
            continue
        seen.add(location)
        source = [line["text"].strip() for line in span["text"]]
        key = rule + ":" + fingerprint([message["message"], source])
        found["clippy"][path].append((key, span["line_start"]))

    # Exit 1 is an expected difference only with a complete rustfmt diff.
    if status == 0 and not diff.strip():
        return found
    if status != 1 or not diff.startswith("Diff in "):
        raise ValueError("Unexpected cargo fmt output or exit status")
    for block in re.split(r"(?m)^Diff in ", diff)[1:]:
        header, _, body = block.partition("\n")
        match = re.fullmatch(r"(.+):(\d+):", header)
        lines = body.splitlines()
        edits = [line for line in lines if line.startswith(("+", "-"))]
        if not match or not edits or any(not line.startswith((" ", "+", "-")) for line in lines):
            raise ValueError("Unrecognized rustfmt block: " + header)
        path = relative(match[1])
        found["rustfmt"][path].append((fingerprint(edits), int(match[2])))
    return found


def baseline(found, tools):
    return {"tools": tools, **{
        kind: {path: sorted(key for key, _ in entries) for path, entries in files.items()}
        for kind, files in found.items()
    }}


def compare(expected, found, tools):
    if expected["tools"] != tools:
        raise ValueError(f"Toolchain mismatch: expected {expected['tools']}, received {tools}")
    failures = []
    for kind, files in found.items():
        for path, entries in sorted(files.items()):
            remaining = Counter(expected[kind].get(path, []))
            for key, line in entries:
                if remaining[key] > 0:
                    remaining[key] -= 1
                else:
                    failures.append(f"{kind} src-tauri/{path}:{line} {key}")
    if failures:
        raise ValueError("New Rust findings:\n" + "\n".join(failures))


def run(*args, check=True):
    return subprocess.run(args, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8", check=check)


def main(args):
    if args not in ([], ["--write-baseline"]):
        raise ValueError("Usage: python scripts/check-rust-quality.py [--write-baseline]")
    rust = run("rustc", "-vV").stdout.splitlines()
    tools = {
        "rustc": rust[0],
        "host": next(line.split()[1] for line in rust if line.startswith("host:")),
        "clippy": run("cargo", "clippy", "--version").stdout.strip(),
        "rustfmt": run("rustfmt", "--version").stdout.strip(),
    }
    expected = json.loads(BASELINE.read_text(encoding="utf-8")) if not args else None
    if expected is not None and expected["tools"] != tools:
        raise ValueError(f"Toolchain mismatch: expected {expected['tools']}, received {tools}")
    manifest = ["--manifest-path", "src-tauri/Cargo.toml"]
    output = run("cargo", "clippy", "--locked", "--offline", *manifest,
                 "--all-targets", "--message-format=json", check=False)
    rows = [json.loads(line) for line in output.stdout.splitlines()]
    if output.returncode:
        for row in rows:
            if row.get("reason") == "compiler-message" and row["message"]["level"] == "error":
                print(row["message"]["rendered"], file=sys.stderr)
        output.check_returncode()
    if not rows or rows[-1].get("reason") != "build-finished" or not rows[-1].get("success"):
        raise ValueError("Clippy did not report a complete build")
    fmt = run("cargo", "fmt", *manifest, "--check", "--", "--color", "never", check=False)
    found = collect(rows, fmt.stdout, fmt.returncode)
    for kind, files in found.items():
        print(f"{kind}: {sum(map(len, files.values()))} findings in {len(files)} files")
    if args:
        BASELINE.parent.mkdir(exist_ok=True)
        BASELINE.write_text(json.dumps(baseline(found, tools), indent=2, sort_keys=True) + "\n", encoding="utf-8")
        print("Wrote", BASELINE)
    else:
        compare(expected, found, tools)
        print("No new Clippy warnings or rustfmt differences.")


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
