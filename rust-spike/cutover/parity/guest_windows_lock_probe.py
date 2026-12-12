"""Windows guest probe for the lock error 33 that blocks the first backups after owner setup (F12).

watch   reads one byte of every file in the instance folder (the database folder is skipped) every
        second. A file that gives a lock violation (Windows error 33) or a sharing violation (32) is
        logged with the programs that hold a handle on it, found through the Restart Manager, and the
        full list of running Moss programs. Output is one JSON line per finding.

Standard library only. Runs on the guest.
"""
import argparse
import ctypes
import json
import os
import sys
import time
from ctypes import wintypes
from pathlib import Path

LOCK_VIOLATION, SHARING_VIOLATION = 33, 32
SKIP_TOP = {'database', 'backups'}


def is_lock_error(error):
    """True for a Windows lock or sharing violation."""
    return getattr(error, 'winerror', None) in (LOCK_VIOLATION, SHARING_VIOLATION)


def read_first_byte(path):
    # The CRT behind Python open/read can translate Win32 error 33 to errno 13
    # without retaining winerror. ReadFile reports the native error directly.
    import _winapi
    handle = _winapi.CreateFile(str(path), 0x80000000, 7, 0, 3, 0, 0)
    try:
        _winapi.ReadFile(handle, 1)
    finally:
        _winapi.CloseHandle(handle)


def scan(folder, skip=SKIP_TOP):
    """Paths under `folder` that cannot be read right now, as (relative path, winerror)."""
    folder = Path(folder)
    found = []
    for root, dirs, files in os.walk(folder):
        if Path(root) == folder:
            dirs[:] = [d for d in dirs if d not in skip]
        for name in files:
            path = Path(root) / name
            try:
                read_first_byte(path)
            except OSError as e:
                if is_lock_error(e):
                    found.append((path.relative_to(folder).as_posix(), e.winerror))
    return sorted(found)


class _Unique(ctypes.Structure):
    _fields_ = [('pid', wintypes.DWORD), ('start', wintypes.FILETIME)]


class _Info(ctypes.Structure):
    _fields_ = [('process', _Unique), ('app', ctypes.c_wchar * 256), ('service', ctypes.c_wchar * 64),
                ('type', ctypes.c_int), ('status', wintypes.ULONG), ('session', wintypes.DWORD),
                ('restartable', wintypes.BOOL)]


def holders(path):
    """Programs with a handle on `path`, as (pid, image name) pairs. Empty when none is found."""
    rm = ctypes.WinDLL('rstrtmgr')
    session = wintypes.DWORD()
    key = ctypes.create_unicode_buffer(33)
    if rm.RmStartSession(ctypes.byref(session), 0, key):
        return []
    try:
        files = (wintypes.LPCWSTR * 1)(str(path))
        if rm.RmRegisterResources(session, 1, files, 0, None, 0, None):
            return []
        needed, count, reasons = wintypes.UINT(), wintypes.UINT(8), wintypes.DWORD()
        info = (_Info * 8)()
        if rm.RmGetList(session, ctypes.byref(needed), ctypes.byref(count), info, ctypes.byref(reasons)):
            return []
        return [(info[i].process.pid, info[i].app) for i in range(count.value)]
    finally:
        rm.RmEndSession(session)


def running_moss():
    import subprocess
    out = subprocess.run(['tasklist', '/FO', 'CSV', '/NH'], capture_output=True, text=True).stdout
    names = [line.split('","')[0].strip('"') + ':' + line.split('","')[1] for line in out.splitlines() if line.count('","') > 1]
    return sorted(n for n in names if n.lower().startswith(('moss', 'postgres')))


def watch(args):
    folder = Path(args.folder)
    end = time.monotonic() + args.seconds
    seen = set()
    while time.monotonic() < end:
        for name, code in scan(folder):
            key = (name, code)
            if key in seen:
                continue
            seen.add(key)
            line = {'at': time.strftime('%H:%M:%S'), 'file': name, 'winerror': code,
                    'holders': holders(folder / name), 'moss_processes': running_moss()}
            with open(args.log, 'a') as f:
                f.write(json.dumps(line) + '\n')
        time.sleep(1)
    with open(args.log, 'a') as f:
        f.write(json.dumps({'at': time.strftime('%H:%M:%S'), 'done': True, 'findings': len(seen)}) + '\n')
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest='cmd', required=True)
    p = sub.add_parser('watch')
    p.add_argument('--folder', required=True)
    p.add_argument('--log', required=True)
    p.add_argument('--seconds', type=int, default=600)
    args = ap.parse_args(argv)
    return watch(args)


if __name__ == '__main__':
    sys.exit(main())
