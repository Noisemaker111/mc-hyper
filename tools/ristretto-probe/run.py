#!/usr/bin/env python3
"""Run --initSettings in a fresh directory. This does not test a playable server."""
import argparse
import hashlib
import os
import shutil
from pathlib import Path
import subprocess
import tempfile
import zipfile


def vanilla_classpath(bundle, work):
    if hashlib.sha1(bundle.read_bytes()).hexdigest() != "59353fb40c36d304f2035d51e7d6e6baa98dc05c":
        raise ValueError("Expected the official Minecraft 1.21.1 server bundle")
    paths = []
    with zipfile.ZipFile(bundle) as archive:
        for group in ("versions", "libraries"):
            for row in archive.read(f"META-INF/{group}.list").decode().splitlines():
                digest, _, name = row.split("\t")
                data = archive.read(f"META-INF/{group}/{name}")
                if hashlib.sha256(data).hexdigest() != digest:
                    raise ValueError(f"Bad digest for {name}")
                path = work / group / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
                paths.append(str(path))
    return os.pathsep.join(paths)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="ristretto-spike or stock java")
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--bundle", type=Path)
    source.add_argument("--neoforge", type=Path, help="Installed NeoForge server directory")
    parser.add_argument("--java-home", type=Path, help="Required for the Rust probe")
    parser.add_argument("--seconds", type=int, default=420)
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="mch-init-"))
    print(work, flush=True)
    cmd = [args.binary.absolute()]
    if args.java_home:
        cmd.extend(["--java-home", args.java_home.resolve(), "--profile-secs", str(args.seconds)])
    if args.bundle:
        # The outer bundler starts a thread and returns before initialization.
        cmd.extend(["-cp", vanilla_classpath(args.bundle, work), "net.minecraft.server.Main"])
    else:
        libs = args.neoforge.resolve() / "libraries"
        argfile = Path("net/neoforged/neoforge/21.1.268/unix_args.txt")
        if not (libs / argfile).is_file():
            parser.error("Missing NeoForge 21.1.268 unix_args.txt")
        (work / "libraries").symlink_to(libs, target_is_directory=True)
        # NeoForge checks the existing test installation's EULA before initSettings.
        eula = args.neoforge / "eula.txt"
        if not eula.is_file():
            parser.error("Expected eula.txt from an initialized test installation")
        shutil.copyfile(eula, work / "eula.txt")
        cmd.append(f"@libraries/{argfile}")
    with (work / "run.log").open("wb") as log:
        try:
            result = subprocess.run(cmd + ["--initSettings"], cwd=work, stdout=log,
                                    stderr=subprocess.STDOUT, timeout=args.seconds + 20)
        except subprocess.TimeoutExpired:
            raise SystemExit(124)
    if result.returncode:
        raise SystemExit(result.returncode)
    for name in ("server.properties", "eula.txt"):
        path = work / name
        if not path.is_file() or not path.stat().st_size:
            raise SystemExit(f"Launcher returned without generating {name}")
    print("Settings generated")


if __name__ == "__main__":
    main()
