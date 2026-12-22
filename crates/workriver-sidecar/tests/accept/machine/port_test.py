"""The one new listener. No real firewall, process table or network."""
import os
from pathlib import Path
import sys
import tempfile
from unittest.mock import patch

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here))
import machine_port as port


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
    with patch.object(port, "NET", net):
        before = port.listeners(123)
        # A machine without a listener exits during the wait. Do not poll
        # the kernel table again until the bounded wait has expired.
        from unittest.mock import Mock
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
# A pipe between two unprivileged stages. No copy in the supervisor,
# no read end inherited through the intervening machine exec.
import subprocess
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
print("port_test: all passed")
