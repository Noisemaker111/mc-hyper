"""Linux CPU samples and monotonic log events for one isolated startup."""
import json
import os
import ctypes
import signal
import select
import subprocess
import sys
import time
from pathlib import Path

clock = time.monotonic_ns
pid = os.fork()
if pid == 0:
    # Terminate the probe too if run.py has to kill the tracing parent.
    ctypes.CDLL(None).prctl(1, signal.SIGKILL, 0, 0, 0)
    os.kill(os.getpid(), signal.SIGSTOP)
    os.execv(sys.argv[1], sys.argv[1:])
os.waitpid(pid, os.WUNTRACED)
try:
    with open("cpu.data", "wb") as data, open("perf.log", "wb") as err:
        os.mkfifo("control", 0o600)
        os.mkfifo("ack", 0o600)
        control = os.open("control", os.O_RDWR)
        ack = os.open("ack", os.O_RDWR)
        child = os.pidfd_open(pid)
        perf = subprocess.Popen(["sudo", "-n", "perf", "record", "--clockid", "mono",
                                 "-e", "cpu-clock:u", "-F", "999", "-p", str(pid),
                                 "-D", "-1", "--control=fifo:control,ack", "-o", "-"], stdout=data, stderr=err)
        os.write(control, b"enable\n")
        ready, _, _ = select.select([ack, os.pidfd_open(perf.pid)], [], [], 10)
        if ack not in ready or not os.read(ack, 64).startswith(b"ack"):
            raise RuntimeError(Path("perf.log").read_text())
        start = clock()
        next_stat = start
        stats = open("sched.jsonl", "w", buffering=1)
        os.kill(pid, signal.SIGCONT)
        with open("events.jsonl", "w", buffering=1) as events, open("run.log", "rb") as log:
            while True:
                done, status, usage = os.wait4(pid, os.WNOHANG)
                now = clock()
                for line in log:
                    events.write(json.dumps(dict(ns=now, line=line.decode(errors="replace").strip())) + "\n")
                if done:
                    pid = None
                    break
                if now >= next_stat:
                    tasks = {}
                    for task in Path(f"/proc/{pid}/task").iterdir():
                        try:
                            tasks[task.name] = list(map(int, (task / "schedstat").read_text().split()))
                        except (FileNotFoundError, ProcessLookupError):
                            continue
                    stats.write(json.dumps(dict(ns=now, tasks=tasks)) + "\n")
                    next_stat = now + 100_000_000
                select.select([child], [], [], 0.005)
        perf.wait(timeout=20)
        summary = dict(start=start, end=now, wall_ms=(now-start)/1e6,
                       user_s=usage.ru_utime, kernel_s=usage.ru_stime,
                       peak_mb=usage.ru_maxrss/1024, voluntary=usage.ru_nvcsw,
                       involuntary=usage.ru_nivcsw, perf=perf.returncode,
                       exit=os.waitstatus_to_exitcode(status))
        Path("timing.json").write_text(json.dumps(summary))
        print(summary)
        sys.exit(summary["exit"] or perf.returncode)
finally:
    if pid:
        os.kill(pid, signal.SIGKILL)
