"""Join pinned constructor outcomes with archive metadata. Read-only, Python 3.11+."""
import argparse
from collections import Counter, defaultdict
from hashlib import file_digest, sha256
from io import BytesIO
import json
from pathlib import Path
import re
import tomllib
from zipfile import ZipFile


def digest(path):
    with path.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def verify(path, expected):
    if digest(path) != expected:
        raise ValueError(f"changed input: {path}")


def metadata(path):
    with ZipFile(path) as jar:
        names = set(jar.namelist())
        flags = {
            "neo": "META-INF/neoforge.mods.toml" in names,
            "forge": "META-INF/mods.toml" in names,
            "fabric": "fabric.mod.json" in names,
            "jarjar": "META-INF/jarjar/metadata.json" in names,
            "at": "META-INF/accesstransformer.cfg" in names,
            "mixin_name": any("mixin" in n.lower() and n.endswith(".json") and "refmap" not in n.lower() for n in names),
            "blocks": any(re.match(r"assets/[^/]+/blockstates/.+\.json$", n) for n in names),
            "models": any(re.match(r"assets/[^/]+/models/.+\.json$", n) for n in names),
            "data": any(n.startswith("data/") and not n.endswith("/") for n in names),
        }
        ids, required, nested = set(), set(), set()
        if flags["jarjar"]:
            for member in json.loads(jar.read("META-INF/jarjar/metadata.json"))["jars"]:
                with ZipFile(BytesIO(jar.read(member["path"]))) as child:
                    descriptor = "META-INF/neoforge.mods.toml"
                    if descriptor in child.namelist():
                        doc = tomllib.loads(child.read(descriptor).decode("utf-8-sig"))
                        nested.update(m["modId"] for m in doc.get("mods", []))
        if flags["neo"]:
            try:
                doc = tomllib.loads(jar.read("META-INF/neoforge.mods.toml").decode("utf-8-sig"))
            except (UnicodeError, tomllib.TOMLDecodeError):
                flags["unparsed"] = True
            else:
                ids.update(m["modId"] for m in doc.get("mods", []))
                flags["declared_mixins"] = bool(doc.get("mixins"))
                dependencies = doc.get("dependencies", {})
                if not isinstance(dependencies, dict):
                    flags["unknown_dependency_shape"] = True
                    dependencies = {}
                for deps in dependencies.values():
                    if not isinstance(deps, list) or not all(isinstance(d, dict) and "modId" in d for d in deps):
                        flags["unknown_dependency_shape"] = True
                        continue
                    for dep in deps:
                        if dep.get("type", "required") == "required" and dep.get("side", "BOTH") != "CLIENT":
                            required.add(dep["modId"])
        return {name for name, present in flags.items() if present}, ids, required, nested


def family(message):
    parts = message.split(": ", 1)
    if len(parts) == 2 and parts[0] in ("class not found", "field not found", "method not found"):
        owner = parts[1].split(".")[0]
        for prefix in ("net/minecraft/", "net/neoforged/", "java/", "jdk/"):
            if owner.startswith(prefix):
                return f"{parts[0]} {prefix}"
        return parts[0] + " other"
    return parts[0]


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("index", type=Path)
    cli.add_argument("--run", type=Path)
    cli.add_argument("--mods", type=Path)
    args = cli.parse_args()
    manifest = (args.index / "inputs.tsv").read_bytes()
    hashes, features, providers, required = set(), defaultdict(set), defaultdict(set), {}
    nested = defaultdict(set)
    for row in manifest.decode().splitlines():
        number, expected, path = row.split("\t")
        if expected in hashes or int(number) != len(hashes) + 1:
            raise ValueError("duplicate archive or invalid index")
        hashes.add(expected)
        verify(Path(path), expected)
        flags, ids, required[number], children = metadata(path)
        for mod in children:
            nested[mod].add(number)
        for flag in flags:
            features[flag].add(number)
        for mod in ids:
            providers[mod].add(number)
    if not hashes:
        raise ValueError("empty index")
    print("index", sha256(manifest).hexdigest(), len(hashes), "unique jars")
    if args.mods:
        installed = Counter(digest(p) for p in args.mods.glob("*.jar"))
        if installed != Counter(hashes):
            raise ValueError(f"installed-only {sum((installed - Counter(hashes)).values())}, index-only {len(hashes - installed.keys())}")
        print("installed archive hash multiset matched")
    print("overlapping metadata", {k: len(v) for k, v in sorted(features.items())})
    dependents = defaultdict(set)
    for number, mods in required.items():
        for mod in mods - {"neoforge", "minecraft", "java"}:
            dependents[mod].add(number)
    print("NeoForge top-level IDs", len(providers), "duplicate IDs", sum(len(v) > 1 for v in providers.values()))
    indirect = dependents.keys() - providers.keys()
    print("required server/both edges by ID only", sum(map(len, dependents.values())),
          "unique callers", len(set().union(*dependents.values())))
    print("IDs provided only by first-level nested descriptors", sorted(indirect & nested.keys()),
          "unresolved IDs", sorted(indirect - nested.keys()))
    print("unique direct callers needing nested IDs", len(set().union(
        *(dependents[m] for m in indirect & nested.keys()))), "nested IDs in multiple parents",
        sum(len(v) > 1 for v in nested.values()))
    print("direct dependents", Counter({m: len(v) for m, v in dependents.items()}).most_common(12))
    if not args.run:
        return
    if manifest != (args.run / "inputs.tsv").read_bytes():
        raise ValueError("constructor manifest mismatch")
    attempts, failed, initializers = set(), set(), set()
    skipped, families = defaultdict(set), defaultdict(set)
    for row in (args.run / "attempts.tsv").read_text().splitlines():
        number, _, _, _, status, error, *_ = row.split("\t")
        if number not in required:
            raise ValueError("unknown caller")
        if status in ("failed", "returned"):
            attempts.add(number)
            if status == "failed":
                failed.add(number)
                families[family(error)].add(number)
        else:
            skipped[status].add(number)
    for row in (args.run / "initializers.tsv").read_text().splitlines():
        initializers.add(row.split("\t")[0])
    missing = required.keys() - attempts
    print("no attempt", len(missing), "by observed statuses", Counter(
        tuple(sorted(k for k, v in skipped.items() if n in v)) for n in missing))
    print("terminal by unique jar (overlap possible)", Counter({k: len(v) for k, v in families.items()}).most_common())
    print("clean", len(attempts - failed - initializers), "terminal", len(failed),
          "initializer only", len(initializers - failed), "both", len(initializers & failed))
    for group, callers in (("terminal", failed), ("initializer only", initializers - failed)):
        exposed = set().union(*(dependents[m] for m, ids in providers.items() if ids & callers))
        print(group, "providers with direct downstream exposure", len(exposed), "distinct callers")


if __name__ == "__main__":
    main()


