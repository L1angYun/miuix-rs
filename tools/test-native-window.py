# SPDX-License-Identifier: GPL-3.0-only
"""Build and run the hidden downstream Tauri consumer. Python 3.11+."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
FLAGS = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
STATUS = 37
EXAMPLES = ("native", "glass", "scoped_shader")
PROBES = (
    ("reject", 41, "NATIVE_REJECT_OK 41"),
    ("native-consumer", STATUS, f"NATIVE_CONSUMER_OK {STATUS}"),
    ("wake", 0, "HIDDEN_WAKE_OK"),
    ("retire", 43, "NATIVE_RETIRE_OK 43"),
    ("shader", 0, "HIDDEN_SCOPED_SHADER_OK"),
)
PROBE_BINS = tuple(name for name, _, _ in PROBES)
CHECK_BINS = (*EXAMPLES, "guide")


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def prepare(repo, app):
    desktop = repo / "desktop"
    manifest = tomllib.loads((desktop / "Cargo.toml").read_text(encoding="utf-8-sig"))
    require(manifest["package"]["name"] == "miuix-desktop", "Unexpected desktop package")
    require(manifest.get("lib", {}).get("name") == "miuix_tauri", "Expected [lib] name miuix_tauri")
    require("demo" in manifest.get("features", {}).get("default", []), "Missing default demo feature")

    (app / "Cargo.toml").write_text(f'''[workspace]
resolver = "3"

[package]
name = "native-consumer"
edition = "2024"
version = "0.0.0"
publish = false

# This consumer-only feature selects the windowed example verbatim.
# It intentionally shares a name with, but does not enable, the SDK gallery.
[features]
demo = []

[build-dependencies]
tauri-build = "=2.8.1"

[dependencies]
tauri = "=2.13.1"
raw-window-handle = "=0.6.2"
miuix_tauri = {{ package = "miuix-desktop", path = {json.dumps(desktop.as_posix(), ensure_ascii=False)}, default-features = false }}

[profile.dev]
debug = 0
''', encoding="utf-8")
    (app / "src/bin").mkdir(parents=True)
    for name in ("wake", "reject", "retire", "shader"):
        shutil.copyfile(HERE / f"native-window-{name}.rs", app / f"src/bin/{name}.rs")
    for example in EXAMPLES:
        shutil.copyfile(desktop / f"examples/{example}.rs", app / f"src/bin/{example}.rs")
    shutil.copyfile(HERE / "native-window-consumer.rs", app / "src/main.rs")
    guide = (repo / "docs/TAURI.md").read_text(encoding="utf-8")
    require(guide.count("```rust\n") == 1, "Expected one Tauri quickstart")
    source = guide.split("```rust\n")[1].split("\n```")[0]
    entry = """
fn main() -> tauri::Result<()> {
    tauri::Builder::default().setup(add_settings).run(tauri::generate_context!())
}
"""
    (app / "src/bin/guide.rs").write_text(source + "\n" + entry, encoding="utf-8")
    shutil.copyfile(repo / "Cargo.lock", app / "Cargo.lock")
    (app / "build.rs").write_text("fn main() { tauri_build::build() }\n", encoding="utf-8")
    (app / "icons").mkdir()
    for icon in ("icon.ico", "icon.png"):
        shutil.copyfile(desktop / "icons" / icon, app / "icons" / icon)
    config = {
        "productName": "Native consumer", "identifier": "org.example.miuixconsumer",
        "version": "0.0.0", "app": {"windows": []},
        "bundle": {"active": False, "icon": ["icons/icon.ico", "icons/icon.png"]},
    }
    (app / "tauri.conf.json").write_text(json.dumps(config), encoding="utf-8")
    # An accidentally active desktop build script would resolve this app-only
    # resource under desktop/, exposing the application/configuration leak.
    marker = "miuix-consumer-only.txt"
    (app / marker).write_text("Independent app\n", encoding="utf-8")
    return dict(os.environ, TAURI_CONFIG=json.dumps({"bundle": {"resources": [marker]}}))


def _cargo(app, target, env, check, names):
    command = ["cargo", "check" if check else "build", "--offline",
               "--target-dir", str(target), "--message-format=json-render-diagnostics"]
    for name in names:
        command.extend(["--bin", name])
    if "scoped_shader" in names:
        # Otherwise the example only validates WGSL on the CPU and never
        # type-checks RuntimeShader::cached or the application's UI callback.
        command.extend(["--features", "native-consumer/demo"])
    result = subprocess.run(command, cwd=app, stdout=subprocess.PIPE, env=env,
                            creationflags=FLAGS, check=True)
    runtime_seen = False
    binaries = {}
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if event.get("reason") != "compiler-artifact":
            continue
        name = event["target"]["name"]
        if name == "miuix_tauri":
            runtime_seen = True
            require("demo" not in event["features"], "Demo leaked into the runtime build")
        elif "bin" in event["target"]["kind"]:
            if name == "scoped_shader":
                require("demo" in event["features"], "Skipped the scoped shader UI")
            if name == "shader":
                require("demo" not in event["features"], "Probe inherited the example feature")
            binaries[name] = event.get("executable")
    require(runtime_seen, "No miuix_tauri library artifact")
    require(set(binaries) == set(names),
            f"Unexpected consumer targets {sorted(binaries)}")
    if not check:
        require(all(p and Path(p).is_file() for p in binaries.values()), "Missing consumer binary")
    return binaries


def build(app, target, env, check):
    # Keep the example's local feature off for every probe, even in check-only
    # mode. Link just the probes and reuse those artifacts across repetitions.
    checked = _cargo(app, target, env, True, CHECK_BINS)
    return checked | _cargo(app, target, env, check, PROBE_BINS)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=HERE.parent)
    parser.add_argument("--target-dir", type=Path, help="Defaults to the repository's target directory")
    parser.add_argument("--timeout", type=int, default=45, help="Seconds allowed for the hidden app")
    parser.add_argument("--check-only", action="store_true", help="Check all apps without a GPU")
    parser.add_argument("--repeat", type=int, default=1, help="Run the probes again without recompiling")
    args = parser.parse_args()
    require(args.repeat > 0, "Repeat count must be positive")
    require(args.timeout > 0, "Timeout must be positive")
    repo = args.repo.resolve()
    target = (args.target_dir or repo / "target").resolve()
    target.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(prefix="miuix-consumer-", dir=target) as temp:
        app = Path(temp)
        env = prepare(repo, app)
        binaries = build(app, target, env, args.check_only)
        if args.check_only:
            print(f"Guide, {len(EXAMPLES)} examples and {len(PROBES)} probes checked without the gallery.")
            return
        for _ in range(args.repeat):
            for name, code, marker in PROBES:
                result = subprocess.run([binaries[name]], cwd=app, env=env, creationflags=FLAGS,
                                        timeout=args.timeout, capture_output=True)
                output = (result.stdout + result.stderr).decode("utf-8", errors="replace")
                require(result.returncode == code and
                        result.stdout.splitlines().count(marker.encode()) == 1,
                        f"{name} failed with exit {result.returncode}\n{output}")
                print(output.strip())
    print(f"Native consumer passed. Hidden windows, duplicate rejected, no WebViews, exit {STATUS}.")


if __name__ == "__main__":
    try:
        main()
    except subprocess.TimeoutExpired as error:
        raise SystemExit(f"Hidden consumer hung for {error.timeout}s") from error
    except (OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
