"""Decode one trace in its original directory on the collection host."""
import argparse
import bisect
import collections
import json
import re
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("directory", type=Path)
parser.add_argument("--partial", action="store_true")
parser.add_argument("--previous", type=Path)
args = parser.parse_args()
root = args.directory
stats = [json.loads(line) for line in (root / "sched.jsonl").read_text().splitlines()]
timing = (dict(start=stats[0]["ns"], end=stats[-1]["ns"]) if args.partial else
          json.loads((root / "timing.json").read_text()))
start, end = timing["start"], timing["end"]
leader = next(iter(stats[0]["tasks"]))
markers = [(start, "vm-start")]
for line in (root / "events.jsonl").read_text().splitlines():
    event = json.loads(line)
    for key, label in [("VM ready", "launcher"), ("ModLauncher running", "mod-launcher"),
                       ("MIXIN Subsystem", "mixin"), ("Found mod file", "discovery"),
                       ("Launching target", "forge-server"), ("Initializing MixinExtras", "minecraft"),
                       ("Initialized '", "settings-written"), ("[spike] ERR", "failure")]:
        if key in event["line"] and label not in dict((v, k) for k, v in markers):
            if markers[-1][0] < event["ns"] < end:
                markers.append((event["ns"], label))
            break
edges = [ns for ns, _ in markers] + [end]
rows = [collections.Counter() for _ in markers]
threads = collections.Counter()
totals = collections.Counter()
symbols = {}
with (root / "cpu.data").open("rb") as data, (root / "decode.log").open("w") as err, \
        (root / "samples.tsv").open("w") as out:
    perf = subprocess.Popen(["perf", "script", "-i", "-", "-F", "time,tid,ip,sym,dso", "--ns"],
                            stdin=data, stdout=subprocess.PIPE, stderr=err, text=True)
    for line in perf.stdout:
        fields = line.split(maxsplit=4)
        if len(fields) != 5 or not fields[0].isdigit():
            continue
        tid, timestamp, ip, sym, dso = fields
        ns = int(timestamp.rstrip(":").replace(".", ""))
        if not start <= ns < end:
            continue
        idx = bisect.bisect_right(edges, ns) - 1
        sid = symbols.setdefault(sym, len(symbols))
        rows[idx][sym] += 1
        threads[tid] += 1
        totals[sym] += 1
        out.write(f"{ns-start}\t{tid}\t{ip}\t{sid}\n")
    if perf.wait() and not args.partial:
        raise SystemExit("perf script failed, inspect decode.log")
if not totals:
    raise SystemExit("No CPU samples")
names = subprocess.check_output(["c++filt", "-s", "rust"], input="\n".join(symbols)+"\n",
                                text=True).splitlines()
names = dict(zip(symbols, (re.sub(r"\[[a-f0-9]{16}\]", "", n) for n in names), strict=True))
(root / "symbols.json").write_text(json.dumps(list(names.values())))
groups = [
    ("unknown", r"^\[unknown\]"), ("compiler", r"cranelift|regalloc2|wasmtime|gimli::"),
    ("jit-bridge", r"fast_jit::"), ("interpreter", r"ristretto_vm::(frame|instruction)"),
    ("dispatch", r"ristretto_vm::thread"), ("heap", r"ristretto_gc|ristretto_heap"),
    ("loader", r"ristretto_(class|jimage|jar)"), ("intrinsics", r"ristretto_intrinsics"),
    ("libc-memory", r"malloc|_int_free|^free$|^__mem|^realloc|^calloc")]
group = {s: next((label for label, regex in groups if re.search(regex, name)), "other")
         for s, name in names.items()}
def aggregate(counts):
    result = collections.Counter()
    for s, count in counts.items():
        result[group[s]] += count
    return dict(result.most_common())

# Assign each observed scheduler delta to the interval ending at its snapshot.
# A thread that exits between snapshots can leave an unobserved tail.
scheduled = [0] * len(rows)
queued = [0] * len(rows)
leader_cpu = [0] * len(rows)
leader_wait = [0] * len(rows)
last = stats[0]["tasks"]
for sample in stats[1:]:
    i = min(len(rows) - 1, bisect.bisect_right(edges, sample["ns"]) - 1)
    for tid, (cpu, wait, _) in sample["tasks"].items():
        old = last.get(tid, (0, 0, 0))
        scheduled[i] += cpu - old[0]
        queued[i] += wait - old[1]
        if tid == leader:
            leader_cpu[i] += cpu - old[0]
            leader_wait[i] += wait - old[1]
    last = sample["tasks"]
previous = {}
if args.previous:
    for line in (args.previous / "stages.jsonl").read_text().splitlines():
        row = json.loads(line)
        previous[row["stage"]] = row["ms"]
print(timing)
print("samples", totals.total(), "top threads", threads.most_common(4))
print(aggregate(totals))
with (root / ("partial.jsonl" if args.partial else "stages.jsonl")).open("w") as out:
    for i, (ns, stage) in enumerate(markers):
        ms = (edges[i+1]-ns)/1e6
        row = dict(run=root.name, stage=stage, ms=ms, offset_ms=(ns-start)/1e6,
                   cpu_s=scheduled[i]/1e9, runqueue_ms=queued[i]/1e6,
                   leader_cpu_ms=leader_cpu[i]/1e6, leader_queue_ms=leader_wait[i]/1e6,
                   samples=rows[i].total(), categories=aggregate(rows[i]),
                   top=[(names[s], n) for s,n in rows[i].most_common(12)])
        out.write(json.dumps(row)+"\n")
        print(stage, round(ms, 1), "ms", rows[i].total(), "samples",
              f"delta {ms-previous[stage]:+.1f} ms" if stage in previous else "")
main = [r["tasks"][leader] for r in stats if leader in r["tasks"]]
print("leader scheduled/runqueue ms through last snapshot", *(round((b-a)/1e6,1)
      for a,b in zip(main[0][:2],main[-1][:2])))
for s, n in totals.most_common(12):
    print(n, names[s][:115])
