"""The one new listener. No real firewall, process table or network."""
from contextlib import nullcontext, redirect_stdout
from io import StringIO
import os
import subprocess
from pathlib import Path
import sys
import tempfile
from unittest.mock import Mock, patch

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here))
import machine_port as port


# Observe the actual two launches, stopping before the driver starts.
with patch.dict(os.environ, ACCEPT_COMPACT_LIMIT="3", ACCEPT_PREPARE_MAX="2"), \
        patch.object(sys, "argv", ["run", "/tmp", "live", "codex", "bin", "model", "cli_live", "run", "host", "placeholder"]), \
        patch.object(sys, "stdin", StringIO("sample\n")), patch("pwd.getpwnam"), patch("signal.signal"), \
        patch.object(port, "prepared", return_value=nullcontext(None)), patch.object(port, "listeners"), \
        patch.object(port, "listening", return_value=47933), patch.object(subprocess, "Popen") as launch, \
        redirect_stdout(StringIO()):
    launch.side_effect = [Mock(**{"poll.return_value":None}), InterruptedError("drive")]
    try:
        port.run()
    except InterruptedError as err:
        assert str(err) == "drive"
    machine, driver = launch.call_args_list
    assert machine.kwargs["env"]["AWS_BEARER_TOKEN_BEDROCK"] == "sample"
    assert "AWS_BEARER_TOKEN_BEDROCK" not in driver.kwargs["env"]

# The whole path neither uses the proxy nor opens a listener exception.
with patch.object(sys, "argv", ["run", "/tmp", "dry", "codex", "bin", "model", "cli_path", "run", "", ""]), \
        patch("pwd.getpwnam"), patch("signal.signal"), patch.object(port, "prepared", return_value=nullcontext(None)), \
        patch.object(port, "listeners"), patch.object(port, "listening", return_value=43210), \
        patch.object(port, "opened") as opened, patch.object(subprocess, "run") as check, patch.object(subprocess, "Popen") as launch:
    launch.side_effect = [Mock(**{"poll.return_value":None}), InterruptedError("drive")]
    try:
        port.run()
    except InterruptedError as err:
        assert str(err) == "drive"
    machine, driver = launch.call_args_list
    for call in (machine, driver):
        assert "CLAUDE_MACHINE_RULE" not in call.kwargs["env"]
        assert not any(k.lower().endswith("_proxy") for k in call.kwargs["env"])
    opened.assert_not_called()
    check.assert_not_called()


def row(number, inode, uid=123, state="0A"):
    return f"0: 0100007F:{number:04X} 00000000:0000 {state} 0:0 0:0 0 {uid} 0 {inode}\n"


with tempfile.TemporaryDirectory() as tmp:
    net = Path(tmp)
    tcp = net / "tcp"
    (net / "tcp6").write_text("header\n")
    old = "header\n" + row(43567, 8) + row(44232, 7, 124)
    tcp.write_text(old)
    (net / "port").write_text("44232")
    fake = net / "iptables"
    fake.write_bytes((here / "__fixtures__/iptables").read_bytes())
    fake.chmod(0o700)
    os.environ.update(FAKE_IPT_STATE=str(net / "rules"), PATH=str(net) + ":" + os.environ["PATH"])
    rules = net / "rules"
    rules.write_text("")
    trace = StringIO()
    with patch.object(port, "NET", net), redirect_stdout(trace):
        before = port.listeners(123)
        # A machine without a listener exits during the wait. Do not poll
        # the kernel table again until the bounded wait has expired.
        machine = Mock()
        machine.poll.side_effect = [None, 1]
        machine.wait.return_value = 1
        with patch.object(port, "listeners", return_value=before) as read:
            try:
                port.listening(machine, 123, before)
            except ValueError:
                pass
            else:
                raise AssertionError("accepted an exited machine")
            assert read.call_count == 1 and machine.wait.call_count == 1
            assert 0 < machine.wait.call_args.kwargs["timeout"] <= 1
        for extra in ("", row(43422, 9, 124), row(45321, 10, state="01"), row(44444, 11) + row(44555, 12)):
            tcp.write_text(old + extra)
            try:
                port.only_new(before, port.listeners(123))
            except ValueError:
                continue
            raise AssertionError("accepted a missing, foreign or ambiguous socket")
        for number in (47900, 47999, 43321, 52000):
            tcp.write_text(old + row(number, 13))
            actual = port.only_new(before, port.listeners(123))
            assert actual == number
            for abort in (False, True):
                try:
                    with port.opened(123, actual):
                        want = "" if 47900 <= number <= 47999 else (
                            f"-A ACCEPT_RULE -m owner --uid-owner 123 -o lo -d 127.0.0.1/32 -p tcp --dport {number} -j RETURN\n")
                        assert rules.read_text() == want, rules.read_text()
                        if abort:
                            raise InterruptedError()
                except InterruptedError:
                    assert abort
                assert not rules.read_text(), "rule left behind"
        # Interrupt either side of insertion, before the context yields.
        run = subprocess.run
        for inserted in (False, True):
            ops = []
            def interrupt(args, **opts):
                ops.append(args[1])
                if args[1] == "-I":
                    if inserted:
                        run(args, **opts)
                    raise InterruptedError("at insert")
                return run(args, **opts)
            with patch.object(subprocess, "run", interrupt):
                try:
                    with port.opened(123, 43321):
                        raise AssertionError("ran after interruption")
                except InterruptedError as err:
                    assert str(err) == "at insert"
            assert ops == ["-I", "-C"] + (["-D"] if inserted else []) + ["-C"], ops
            assert not rules.read_text(), "rule left by interrupted insertion"
        # A cleanup error cannot replace the original drive error.
        with patch.dict(os.environ, FAKE_IPT_FAIL="delete"):
            try:
                with port.opened(123, 43321):
                    raise InterruptedError("drive")
            except InterruptedError as err:
                assert str(err) == "drive"
            assert rules.read_text()
            rules.write_text("")
    lines = trace.getvalue().splitlines()
    assert "run: machine listener port 47900 for uid 123 inside the rig's range, no rule" in lines
    assert "run: machine listener port 43321, one rule added for uid 123" in lines
    assert "run: rule for port 43321 removed" in lines
    assert "run: rule for port 43321 already absent" in lines

# A pipe between two unprivileged stages. No copy in the supervisor,
# no read end inherited through the intervening machine exec.
with tempfile.TemporaryDirectory() as tmp:
    opts = dict(stdin=subprocess.DEVNULL, cwd=tmp)
    helper = Path(tmp) / "helper"
    helper.write_text("#!/bin/sh\n[ \"$1\" = prepare ] && printf sample\n")
    helper.chmod(0o700)
    with port.prepared(helper, opts) as reader:
        fd = reader.fileno()
        assert not os.get_inheritable(fd)
        subprocess.run([sys.executable, "-c",
                        "import os; assert os.read(0,1)==b''"
                        + f"\ntry: os.fstat({fd})\nexcept OSError: pass\nelse: raise AssertionError()"],
                       **opts, check=True)
        subprocess.run([sys.executable, "-c", "import sys; assert sys.stdin.read()=='sample'"],
                       **dict(opts, stdin=reader), check=True)
    assert reader.closed
    helper.write_text("#!/bin/sh\nexit 1\n")
    try:
        with port.prepared(helper, opts):
            raise AssertionError("ran after failed preparation")
    except subprocess.CalledProcessError:
        pass
# Only the two numeric settings cross into a live CLI round.
with patch.dict(os.environ, ACCEPT_COMPACT_LIMIT="3", ACCEPT_PREPARE_MAX="2", UNRELATED="outside"):
    result = subprocess.run([sys.executable, "-I", str(here / "machine_port.py"), "prompts"],
                            capture_output=True)
    assert result.returncode == 0 and result.stdout == b"11\n", result
    assert port.limits() == {"ACCEPT_COMPACT_LIMIT":"3", "ACCEPT_PREPARE_MAX":"2"}
    os.environ["ACCEPT_PREPARE_MAX"] = "2+3"
    try:
        port.limits()
    except ValueError:
        pass
    else:
        raise AssertionError("accepted a non-numeric prompt limit")

# A direct key goes only into the machine's environment.
with patch.object(sys, "argv", ["run", "/tmp", "live", "claude", "bin", "model", "cli_path", "run", "", "placeholder"]), \
        patch.object(sys, "stdin", StringIO("made-up-value\n")), patch("pwd.getpwnam"), patch("signal.signal"), \
        patch.object(port, "prepared", return_value=nullcontext(None)) as prepare, patch.object(port, "listeners"), \
        patch.object(port, "listening", return_value=43210), patch.object(subprocess, "Popen") as launch:
    launch.side_effect = [Mock(**{"poll.return_value": None}), InterruptedError("drive")]
    try:
        port.run()
    except InterruptedError as err:
        assert str(err) == "drive"
    machine, driver = launch.call_args_list
    assert machine.kwargs["env"]["ANTHROPIC_API_KEY"] == "made-up-value"
    assert "ANTHROPIC_BASE_URL" not in machine.kwargs["env"]
    for options in [prepare.call_args.args[1], driver.kwargs]:
        assert "ANTHROPIC_API_KEY" not in options["env"]
        assert "made-up-value" not in repr(options)
print("port_test: all passed")
