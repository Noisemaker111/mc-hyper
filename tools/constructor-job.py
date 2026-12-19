"""Run the constructor probe under a private commit limit, including grandchildren."""
import ctypes as c
from ctypes import wintypes as w
import subprocess
import sys


class BasicLimits(c.Structure):
    _fields_ = [
        ("process_time", c.c_longlong), ("job_time", c.c_longlong),
        ("flags", w.DWORD), ("min_working", c.c_size_t), ("max_working", c.c_size_t),
        ("processes", w.DWORD), ("affinity", c.c_size_t), ("priority", w.DWORD),
        ("scheduling", w.DWORD),
    ]


class Limits(c.Structure):
    _fields_ = [
        ("basic", BasicLimits), ("io_counters", c.c_ulonglong * 6),
        ("process_memory", c.c_size_t), ("job_memory", c.c_size_t),
        ("peak_process", c.c_size_t), ("peak_job", c.c_size_t),
    ]


def run(command):
    kernel = c.WinDLL("kernel32", use_last_error=True)
    kernel.CreateJobObjectW.restype = w.HANDLE
    kernel.GetCurrentProcess.restype = w.HANDLE
    kernel.SetInformationJobObject.argtypes = [w.HANDLE, c.c_int, c.c_void_p, w.DWORD]
    kernel.AssignProcessToJobObject.argtypes = [w.HANDLE, w.HANDLE]
    job = kernel.CreateJobObjectW(None, None)
    limits = Limits()
    limits.basic.flags = 0x200  # JOB_OBJECT_LIMIT_JOB_MEMORY
    limits.job_memory = 6 * 1024**3
    # Join before launching Cargo. Its test binary inherits this job without
    # a race, and the parent Bun process is outside the limit.
    if not job or not kernel.SetInformationJobObject(job, 9, c.byref(limits), c.sizeof(limits)):
        raise c.WinError(c.get_last_error())
    if not kernel.AssignProcessToJobObject(job, kernel.GetCurrentProcess()):
        raise c.WinError(c.get_last_error())
    return subprocess.call(command)


if __name__ == "__main__":
    sys.exit(run(sys.argv[1:]))
