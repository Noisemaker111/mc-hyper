"""Summarize overlapping frames in a perf call-chain sample."""
import collections
import json
import subprocess
import sys
from pathlib import Path

root = Path(sys.argv[1])
keys = ["jit_fast_invoke_slow", "run_async_gc_safe", "dispatch_method",
        "FastStackSyncGuard", "sync_fast_shadow_frames", "jit_fast_checkcast_slow",
        "jit_fast_instanceof_slow", "is_assignable_from", "execute_sync_instructions"]
counts = collections.Counter()
with (root / "late.data").open("rb") as f:
    raw = subprocess.check_output(["perf", "script", "-i", "-"], stdin=f)
text = subprocess.check_output(["c++filt", "-s", "rust"], input=raw).decode(errors="replace")
for stack in text.split("\n\n"):
    if not stack.strip():
        continue
    counts["total"] += 1
    for key in keys:
        if key in stack:
            counts[key] += 1
    if "jit_fast_invoke_slow" in stack and "FastStackSyncGuard" in stack:
        counts["invoke_with_stack_sync"] += 1
if not counts["total"]:
    raise SystemExit("Empty call-chain sample")
print(json.dumps(counts, indent=2))
