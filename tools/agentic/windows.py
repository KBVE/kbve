"""What claims and the harness ask of a process and a lock, on Windows."""

import ctypes
import msvcrt
import time
from ctypes import wintypes

QUERY_LIMITED = 0x1000
INVALID_PARAMETER = 87
BELOW_NORMAL = 0x4000
SNAP_PROCESS = 0x2
# FILETIME counts 100 ns steps from 1601.
EPOCH = 11_644_473_600


class Entry(ctypes.Structure):
    _fields_ = [
        ("dwSize", wintypes.DWORD),
        ("cntUsage", wintypes.DWORD),
        ("th32ProcessID", wintypes.DWORD),
        ("th32DefaultHeapID", ctypes.c_size_t),
        ("th32ModuleID", wintypes.DWORD),
        ("cntThreads", wintypes.DWORD),
        ("th32ParentProcessID", wintypes.DWORD),
        ("pcPriClassBase", wintypes.LONG),
        ("dwFlags", wintypes.DWORD),
        ("szExeFile", wintypes.WCHAR * 260),
    ]


k32 = ctypes.WinDLL("kernel32", use_last_error=True)
TIMES = [ctypes.POINTER(wintypes.FILETIME)] * 4
for name, result, args in (
    ("OpenProcess", wintypes.HANDLE, [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]),
    ("CloseHandle", wintypes.BOOL, [wintypes.HANDLE]),
    ("GetCurrentProcess", wintypes.HANDLE, []),
    ("GetPriorityClass", wintypes.DWORD, [wintypes.HANDLE]),
    ("SetPriorityClass", wintypes.BOOL, [wintypes.HANDLE, wintypes.DWORD]),
    ("GetProcessTimes", wintypes.BOOL, [wintypes.HANDLE, *TIMES]),
    ("CreateToolhelp32Snapshot", wintypes.HANDLE, [wintypes.DWORD, wintypes.DWORD]),
    ("Process32FirstW", wintypes.BOOL, [wintypes.HANDLE, ctypes.POINTER(Entry)]),
    ("Process32NextW", wintypes.BOOL, [wintypes.HANDLE, ctypes.POINTER(Entry)]),
):
    fn = getattr(k32, name)
    fn.restype, fn.argtypes = result, args


def started(pid):
    """As claims.started."""
    if not 0 < pid < 2**32:
        return False
    handle = k32.OpenProcess(QUERY_LIMITED, False, pid)
    if not handle:
        return False if ctypes.get_last_error() == INVALID_PARAMETER else None
    try:
        made, gone, kernel, user = (wintypes.FILETIME() for _ in range(4))
        if not k32.GetProcessTimes(handle, made, gone, kernel, user):
            return None
        # An exited process stays openable while anyone holds a handle to it.
        if gone.dwLowDateTime or gone.dwHighDateTime:
            return False
        return ((made.dwHighDateTime << 32) + made.dwLowDateTime) // 10**7 - EPOCH
    finally:
        k32.CloseHandle(handle)


def yield_cpu():
    """As os.nice(10): this process and those it starts give way to whoever is at the keyboard."""
    k32.SetPriorityClass(k32.GetCurrentProcess(), BELOW_NORMAL)


def parent(pid):
    snap = k32.CreateToolhelp32Snapshot(SNAP_PROCESS, 0)
    if snap in (None, ctypes.c_void_p(-1).value):
        return 0
    try:
        e = Entry(dwSize=ctypes.sizeof(Entry))
        more = k32.Process32FirstW(snap, e)
        while more:
            if e.th32ProcessID == pid:
                return e.th32ParentProcessID
            more = k32.Process32NextW(snap, e)
        return 0
    finally:
        k32.CloseHandle(snap)


def lock(f, waiting=lambda: None):
    """As claims.guard; closing the file or dying gives the lock back."""
    told = False
    while True:
        f.seek(0)
        try:
            return msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError:
            if not told:
                waiting()
                told = True
            time.sleep(0.05)
