"""Root's part of the CLI round. Only the kernel supplies the machine port."""
from contextlib import contextmanager, nullcontext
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


@contextmanager
def opened(uid, port):
    if 47900 <= port <= 47999:
        print(f"run: machine listener port {port} for uid {uid} inside the rig's range, no rule", flush=True)
        yield
        return
    rule = ["ACCEPT_RULE", "-m", "owner", "--uid-owner", str(uid), "-o", "lo",
            "-d", "127.0.0.1/32", "-p", "tcp", "--dport", str(port), "-j", "RETURN"]
    def present():
        check = subprocess.run(["iptables", "-C", *rule], stderr=subprocess.DEVNULL)
        if check.returncode != 1:
            check.check_returncode()
        return check.returncode == 0

    try:
        subprocess.run(["iptables", "-I", *rule], check=True)
        print(f"run: machine listener port {port}, one rule added for uid {uid}", flush=True)
        yield
    finally:
        first = sys.exc_info()[1]
        try:
            found = present()
            if found:
                subprocess.run(["iptables", "-D", *rule], check=True)
            if present():
                raise ValueError("rule still present")
            action = "removed" if found else "already absent"
            print(f"run: rule for port {port} {action}", flush=True)
        except (ValueError, OSError, subprocess.SubprocessError):
            print(f"run: could not confirm removal of rule for port {port}", file=sys.stderr)
            if first is None:
                raise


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


def limits():
    import os
    import re
    values = {name: os.environ.get(name, "") for name in ("ACCEPT_COMPACT_LIMIT", "ACCEPT_PREPARE_MAX")}
    if not all(re.fullmatch("[1-9][0-9]{0,8}", value) for value in values.values()):
        raise ValueError("invalid compaction settings")
    return values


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
    rt, mode, harness, binary, model, cases, run_id, proxy_host, placeholder = sys.argv[1:]
    user = pwd.getpwnam("wrrig")
    rig = Path(rt) / "rig"
    env = dict(PATH="/usr/bin:/bin", HOME=str(rig), TMPDIR=str(rig / "t"),
               ACCEPT_ROOT=str(rig), ACCEPT_PAGE_PORT="47900", ACCEPT_STAND_PORT="47901",
               ACCEPT=mode, ACCEPT_HARNESS=harness, ACCEPT_BIN=binary, ACCEPT_MODEL=model,
               ACCEPT_CASES=cases, ACCEPT_RUN_ID=run_id, ACCEPT_OUT=str(rig / "out"),
               ACCEPT_PATH=str(root / "node/bin"), ACCEPT_PRODUCT=str(root / "bin/workriver"))
    direct = cases == "cli_path"
    if not direct:
        env.update(CLAUDE_MACHINE_RULE="1", HTTPS_PROXY="http://127.0.0.1:8899", NO_PROXY="127.0.0.1,localhost")
    opts = dict(user=user.pw_uid, group=user.pw_gid, extra_groups=[], cwd=rig,
                stdin=subprocess.DEVNULL, env=env)
    exe = root / "bin/accept_real"
    with prepared(exe, opts) as reader:
        env = env.copy()
        if mode == "live":
            if not direct:
                env.update(limits())
            if harness == "codex":
                env.update(AWS_REGION="us-east-1", AWS_BEARER_TOKEN_BEDROCK=sys.stdin.readline().strip(),
                           ACCEPT_CODEX_CONFIG=rt + "/codex.toml")
            elif direct:
                env.update(ANTHROPIC_API_KEY=sys.stdin.readline().strip())
            else:
                env.update(ANTHROPIC_API_KEY=placeholder, ANTHROPIC_BASE_URL="http://127.0.0.1:8898")

        # The unprivileged launcher execs the product. Both children remain ours
        # until wait, and a machine exit at any point invalidates the step.
        before = listeners(user.pw_uid)
        machine = subprocess.Popen([exe, "machine"], **dict(opts, env=env))
        try:
            port = listening(machine, user.pw_uid, before)
            with nullcontext() if direct else opened(user.pw_uid, port):
                if not direct and not 47900 <= port <= 47999:
                    control = 47898 if port == 47899 else 47899
                    subprocess.run(["bash", root / "machine/check.sh", rt, mode, harness, proxy_host, str(control)], check=True)
                if machine.poll() is not None:
                    raise ValueError("machine lost before drive")
                driver_env = opts["env"] if direct else {k: v for k, v in env.items() if k != "AWS_BEARER_TOKEN_BEDROCK"}
                driver = subprocess.Popen([exe, "drive"], **dict(opts, stdin=reader, env=driver_env))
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
        if sys.argv[1:] == ["prompts"]:
            print(9 + int(limits()["ACCEPT_PREPARE_MAX"]))
        else:
            sys.exit(run())
    except (ValueError, OSError, subprocess.SubprocessError, KeyboardInterrupt):
        print("run: INVALID machine or isolation check", file=sys.stderr)
        sys.exit(2)
