"""Root's part of the whole path. Only the kernel supplies the machine port."""
from contextlib import contextmanager
from pathlib import Path
import subprocess
import sys

NET = Path("/proc/net")


def listeners(uid):
    # The network namespace's kernel tables, never a process's own files.
    sockets = set()
    for name in ("tcp", "tcp6"):
        for line in (NET / name).read_text().splitlines()[1:]:
            fields = line.split()
            if fields[3] == "0A" and int(fields[7]) == uid:
                sockets.add((fields[1], fields[9]))
    return sockets


def only_new(before, after):
    ((address, _),) = after - before
    host, number = address.split(":")
    port = int(number, 16)
    if host != "0100007F" or port in (0, 47820, 8898, 8899):
        raise ValueError("unexpected machine listener")
    return port


def listening(machine, uid, before):
    import socket
    import time
    deadline = time.monotonic() + 60
    while machine.poll() is None and time.monotonic() < deadline:
        after = listeners(uid)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        if after - before:
            port = only_new(before, after)
            with socket.create_connection(("127.0.0.1", port), timeout=min(3, remaining)):
                if machine.poll() is None and listeners(uid) - before == after - before:
                    return port
            break
        try:
            machine.wait(timeout=min(0.05, remaining))
            break
        except subprocess.TimeoutExpired:
            continue
    raise ValueError("no machine listener")


@contextmanager
def prepared(exe, opts):
    # A single disposable password fits in the pipe. Only the driver reads it.
    with subprocess.Popen([exe, "prepare"], stdout=subprocess.PIPE, **opts) as child:
        if child.wait():
            raise subprocess.CalledProcessError(child.returncode, child.args)
        yield child.stdout


def run():
    import os
    import pwd
    import signal
    import selectors

    def interrupted(*_):
        raise InterruptedError()

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGHUP, interrupted)
    root = Path("/opt/accept")
    rt, mode, harness, binary, model, cases, run_id = sys.argv[1:]
    user = pwd.getpwnam("wrrig")
    rig = Path(rt) / "rig"
    env = dict(PATH="/usr/bin:/bin", HOME=str(rig), TMPDIR=str(rig / "t"),
               ACCEPT_ROOT=str(rig), ACCEPT_PAGE_PORT="47900", ACCEPT_STAND_PORT="47901",
               ACCEPT=mode, ACCEPT_HARNESS=harness, ACCEPT_BIN=binary, ACCEPT_MODEL=model,
               ACCEPT_CASES=cases, ACCEPT_RUN_ID=run_id, ACCEPT_OUT=str(rig / "out"),
               ACCEPT_PATH=str(root / "node/bin"), ACCEPT_PRODUCT=str(root / "bin/workriver"))
    opts = dict(user=user.pw_uid, group=user.pw_gid, extra_groups=[], cwd=rig,
                stdin=subprocess.DEVNULL, env=env)
    exe = root / "bin/accept_real"
    with prepared(exe, opts) as reader:
        env = env.copy()
        if mode == "live":
            if harness == "codex":
                env.update(AWS_REGION="us-east-1", AWS_BEARER_TOKEN_BEDROCK=sys.stdin.readline().strip(),
                           ACCEPT_CODEX_CONFIG=rt + "/codex.toml")
            else:
                env.update(ANTHROPIC_API_KEY=sys.stdin.readline().strip())

        # The unprivileged launcher execs the product. Both children remain ours
        # until wait, and a machine exit at any point invalidates the step.
        before = listeners(user.pw_uid)
        machine = subprocess.Popen([exe, "machine"], **dict(opts, env=env))
        try:
            listening(machine, user.pw_uid, before)
            if machine.poll() is not None:
                raise ValueError("machine lost before drive")
            driver = subprocess.Popen([exe, "drive"], **dict(opts, stdin=reader))
            with selectors.DefaultSelector() as sel:
                for child in (machine, driver):
                    sel.register(os.pidfd_open(child.pid), selectors.EVENT_READ)
                try:
                    sel.select()
                    if machine.poll() is not None:
                        raise ValueError("machine lost during drive")
                    return driver.wait()
                finally:
                    for key in list(sel.get_map().values()):
                        os.close(key.fd)
        finally:
            machine.kill()
            machine.wait()


if __name__ == "__main__":
    try:
        sys.exit(run())
    except (ValueError, OSError, subprocess.SubprocessError, KeyboardInterrupt):
        print("run: INVALID machine or isolation check", file=sys.stderr)
        sys.exit(2)
