"""Compare the required Play registration set with an accepted stock query."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

from registration_census import census


def compare(mods, capture):
    stock = json.loads(capture.read_bytes())
    assert stock["outcome"] == "spawn"
    expected = [row for row in stock["channels"]["1"] if not row["optional"]]
    assert expected
    client = Path(__file__).resolve().parents[3] / "mc-client-hyper"
    rows = census(str(mods), 0, 0, 16 << 20, [])
    assert rows["meta"]["parse_errors"] == 0, rows["meta"]
    with tempfile.TemporaryDirectory() as temp:
        actual = []
        for index, jar in enumerate(sorted(mods.glob("*.jar"))):
            owners = sorted({row["owner"] for row in rows["definitions"]
                             if row["classification"] == "event_handler_entry" and jar.name in row["jars"]})
            if not owners:
                continue
            root = Path(temp) / str(index)
            with zipfile.ZipFile(jar) as archive:
                for name in archive.namelist():
                    if not name.endswith(".class") or name.startswith("META-INF/"):
                        continue
                    target = root / name
                    if not target.resolve().is_relative_to(root.resolve()):
                        raise ValueError(name)
                    target.parent.mkdir(parents=True, exist_ok=True)
                    with target.open("xb") as out:
                        out.write(archive.read(name))
            output = subprocess.check_output(["cargo", "run", "--locked", "-q", "-p",
                "horizon-mmt-aot", "--example", "registration", "--", str(root), *owners], cwd=client)
            actual.extend(json.loads(output))

    def fields(rows):
        return sorted((r["id"], r["version"], r.get("flow"), r["optional"]) for r in rows)

    if fields(actual) != fields(expected):
        raise AssertionError((fields(actual), fields(expected)))
    if len(sys.argv)>3:
        Path(sys.argv[3]).write_text(json.dumps(actual),encoding="utf-8")
    print(f"Matched {len(actual)} required Play declarations, including class-removal controls")


if __name__ == "__main__":
    compare(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
