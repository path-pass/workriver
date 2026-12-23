"""Start the two services in user order. Only the machine receives the key."""
from contextlib import contextmanager
from pathlib import Path
import os
import subprocess
import sys

@contextmanager
def prepared(exe, opts):
    # The parent holds the write end open until it has started the machine.
    # The password goes straight from preparation to the driver, which reads to EOF.
    read, write = os.pipe()
    with os.fdopen(read, "rb") as reader, os.fdopen(write, "wb") as writer:
        subprocess.run([exe, "prepare"], stdout=writer, check=True, **opts)
        yield reader, writer


def run():
    import pwd
    import signal
    import select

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
    with prepared(exe, opts) as (reader, writer):
        env = env.copy()
        if mode == "live":
            if harness == "codex":
                env.update(AWS_REGION="us-east-1", AWS_BEARER_TOKEN_BEDROCK=sys.stdin.readline().strip(),
                           ACCEPT_CODEX_CONFIG=rt + "/codex.toml")
            else:
                env.update(ANTHROPIC_API_KEY=sys.stdin.readline().strip())

        driver = subprocess.Popen([exe, "drive"], stdout=subprocess.PIPE, bufsize=0, **dict(opts, stdin=reader))
        try:
            if driver.stdout.readline(10) != b"serve up\n":
                raise ValueError("data service did not start")
            machine = subprocess.Popen([exe, "machine"], **dict(opts, env=env))
            try:
                writer.close()
                with os.fdopen(os.pidfd_open(machine.pid), "rb", buffering=0) as ended:
                    while True:
                        ready, _, _ = select.select([ended, driver.stdout], [], [])
                        if ended in ready:
                            raise ValueError("machine lost during drive")
                        chunk = driver.stdout.read(65536)
                        if not chunk:
                            code = driver.wait()
                            if machine.poll() is not None:
                                raise ValueError("machine lost during drive")
                            return code
                        sys.stdout.buffer.write(chunk)
            finally:
                machine.kill()
                machine.wait()
        finally:
            driver.stdout.close()
            driver.kill()
            driver.wait()


if __name__ == "__main__":
    try:
        sys.exit(run())
    except (ValueError, OSError, subprocess.SubprocessError, KeyboardInterrupt):
        print("run: INVALID machine or isolation check", file=sys.stderr)
        sys.exit(2)
