"""The one new listener. No real firewall, process table or network."""
from contextlib import nullcontext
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
with patch.object(sys, "argv", ["run", "/tmp", "live", "codex", "bin", "model", "cli_path", "run"]), \
        patch.object(sys, "stdin", StringIO("sample\n")), patch("pwd.getpwnam"), patch("signal.signal"), \
        patch.object(port, "prepared", return_value=nullcontext(None)), patch.object(port, "listeners"), \
        patch.object(port, "listening", return_value=47933), patch.object(subprocess, "Popen") as launch:
    launch.side_effect = [Mock(**{"poll.return_value":None}), InterruptedError("drive")]
    try:
        port.run()
    except InterruptedError as err:
        assert str(err) == "drive"
    machine, driver = launch.call_args_list
    assert machine.kwargs["env"]["AWS_BEARER_TOKEN_BEDROCK"] == "sample"
    assert "AWS_BEARER_TOKEN_BEDROCK" not in driver.kwargs["env"]

# The whole path neither uses the proxy nor opens a listener exception.
with patch.object(sys, "argv", ["run", "/tmp", "dry", "codex", "bin", "model", "cli_path", "run"]), \
        patch("pwd.getpwnam"), patch("signal.signal"), patch.object(port, "prepared", return_value=nullcontext(None)), \
        patch.object(port, "listeners"), patch.object(port, "listening", return_value=43210), \
        patch.object(subprocess, "run") as check, patch.object(subprocess, "Popen") as launch:
    launch.side_effect = [Mock(**{"poll.return_value":None}), InterruptedError("drive")]
    try:
        port.run()
    except InterruptedError as err:
        assert str(err) == "drive"
    machine, driver = launch.call_args_list
    for call in (machine, driver):
        assert "CLAUDE_MACHINE_RULE" not in call.kwargs["env"]
        assert not any(k.lower().endswith("_proxy") for k in call.kwargs["env"])
    check.assert_not_called()


def row(number, inode, uid=123, state="0A"):
    return f"0: 0100007F:{number:04X} 00000000:0000 {state} 0:0 0:0 0 {uid} 0 {inode}\n"


with tempfile.TemporaryDirectory() as tmp:
    net = Path(tmp)
    tcp = net / "tcp"
    (net / "tcp6").write_text("header\n")
    old = "header\n" + row(43567, 8) + row(44232, 7, 124)
    tcp.write_text(old)
    with patch.object(port, "NET", net):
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

# A direct key goes only into the machine's environment.
with patch.object(sys, "argv", ["run", "/tmp", "live", "claude", "bin", "model", "cli_path", "run"]), \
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
