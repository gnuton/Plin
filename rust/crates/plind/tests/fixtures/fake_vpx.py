#!/usr/bin/env python3
"""Synthetic VPX engine test stub.

Non-production fixture for Plin supervisor tests. Supports deterministic
normal/crash/hang modes, optional child process spawning, optional large
stdout/stderr output, and logs argv/env to FAKE_VPX_LOG.
"""

import json
import os
import signal
import subprocess
import sys
import time


def fail(message, code):
    print(f"fake_vpx: {message}", file=sys.stderr)
    sys.exit(code)


def option_value(argv, option):
    for index in range(1, len(argv) - 1):
        if argv[index] == option:
            return argv[index + 1]
    return None


def main():
    argv = sys.argv
    play = option_value(argv, "-Play")
    ini = option_value(argv, "-Ini")
    table_ini = option_value(argv, "-TableIni")
    if play is None or ini is None or table_ini is None:
        fail("missing required -Play/-Ini/-TableIni arguments", 64)
    for option, value in (("-Play", play), ("-Ini", ini), ("-TableIni", table_ini)):
        if not value or not os.path.isfile(value):
            fail(f"{option} path is not a readable file: {value!r}", 65)

    child_pid = None
    child = None
    if os.environ.get("FAKE_VPX_SPAWN_CHILD") == "1":
        child = subprocess.Popen(["sleep", "60"])
        child_pid = child.pid
        child_pid_path = os.environ.get("FAKE_VPX_CHILD_PID")
        if child_pid_path:
            try:
                with open(child_pid_path, "w", encoding="utf-8") as handle:
                    handle.write(str(child_pid))
            except OSError as error:
                print(f"fake_vpx: child pid write failed: {error}", file=sys.stderr)

    log_path = os.environ.get("FAKE_VPX_LOG")
    if log_path:
        record = {
            "argv": argv,
            "env": dict(os.environ),
            "pid": os.getpid(),
            "pgid": os.getpgrp(),
            "ppid": os.getppid(),
            "cwd": os.getcwd(),
            "child_pid": child_pid,
        }
        try:
            with open(log_path, "w", encoding="utf-8") as handle:
                json.dump(record, handle, indent=2, sort_keys=True)
        except OSError as error:
            print(f"fake_vpx: log write failed: {error}", file=sys.stderr)

    if os.environ.get("FAKE_VPX_LARGE") == "1":
        total = int(os.environ.get("FAKE_VPX_LARGE_BYTES", str(8 * 1024 * 1024)))
        chunk = b"X" * 65536
        for stream in (sys.stdout.buffer, sys.stderr.buffer):
            written = 0
            while written < total:
                size = min(len(chunk), total - written)
                stream.write(chunk[:size])
                stream.flush()
                written += size

    mode = os.environ.get("FAKE_VPX_MODE", "normal")
    if mode == "crash":
        print("fake_vpx: simulated engine crash", file=sys.stderr)
        sys.exit(int(os.environ.get("FAKE_VPX_EXIT", "7")))
    if mode == "hang":
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        print("fake_vpx: simulated engine hang (ignoring SIGTERM)", file=sys.stderr)
        sys.stdout.flush()
        sys.stderr.flush()
        while True:
            time.sleep(0.2)
    if mode != "normal":
        fail(f"unknown FAKE_VPX_MODE {mode!r}", 66)
    if child is not None:
        # Leave the child in our process group so the supervisor must reap it.
        pass
    sys.exit(0)


if __name__ == "__main__":
    main()
