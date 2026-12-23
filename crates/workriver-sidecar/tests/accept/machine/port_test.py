"""Start the data service first. No real firewall, process table or network."""
from contextlib import nullcontext
from io import BytesIO, StringIO
import os
import subprocess
from pathlib import Path
import sys
import tempfile
from unittest.mock import Mock, patch

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here))
import machine_port as port


# Neither service starts before its predecessor is ready. The key goes
# only to the machine, and the driver gets the password pipe alone.
for mode, harness, secret in [("live", "claude", "ANTHROPIC_API_KEY"),
                              ("live", "codex", "AWS_BEARER_TOKEN_BEDROCK"), ("dry", "codex", None)]:
    for message in [b"serve up\n", b"", b"unexpected\n"]:
        driver = Mock(stdout=BytesIO(message))
        writer, reader = BytesIO(), BytesIO()
        def start(argv, **opts):
            if argv[1] == "drive":
                assert opts["stdin"] is reader and opts["stdout"] == subprocess.PIPE
                return driver
            assert argv[1] == "machine" and driver.stdout.tell() == len(b"serve up\n"), argv
            raise InterruptedError("machine")
        with patch.object(sys, "argv", ["run", "/tmp", mode, harness, "bin", "model", "cli_path", "run"]), \
                patch.object(sys, "stdin", StringIO("sample-key\n")), patch("pwd.getpwnam"), patch("signal.signal"), \
                patch.object(port, "prepared", return_value=nullcontext((reader, writer))) as prepare, \
                patch.object(subprocess, "run") as check, patch.object(subprocess, "Popen", side_effect=start) as launch:
            try:
                port.run()
            except InterruptedError as err:
                assert str(err) == "machine" and message == b"serve up\n"
            except ValueError:
                assert message != b"serve up\n"
            else:
                raise AssertionError("continued without machine")
            check.assert_not_called()
            assert launch.call_count == (2 if message == b"serve up\n" else 1)
            for opts in [prepare.call_args.args[1], launch.call_args_list[0].kwargs]:
                assert "sample-key" not in repr(opts)
            for call in launch.call_args_list:
                env = call.kwargs["env"]
                assert not any(k.lower().endswith("_proxy") for k in env)
                assert "CLAUDE_MACHINE_RULE" not in env and "ANTHROPIC_BASE_URL" not in env
            if secret and launch.call_count == 2:
                assert launch.call_args.kwargs["env"][secret] == "sample-key"

# The machine inherits neither end of the password pipe.
with tempfile.TemporaryDirectory() as tmp:
    opts = dict(stdin=subprocess.DEVNULL, cwd=tmp)
    helper = Path(tmp) / "helper"
    helper.write_text("#!/bin/sh\n[ \"$1\" = prepare ] && printf sample\n")
    helper.chmod(0o700)
    with port.prepared(helper, opts) as (reader, writer):
        writer.close()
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

print("port_test: all passed")
