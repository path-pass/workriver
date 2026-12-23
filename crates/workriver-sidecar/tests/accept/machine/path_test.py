"""A key in a member, in the gzip header alone, or in a subprocess's output never leaves."""
import gzip
import io
import json
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

key = b"fake-value-without-a-key-prefix"
top = "accept-claude-live/"
with tempfile.TemporaryDirectory() as d:
    here = Path(d)
    source, log = here / "in.gz", here / "log"
    for leak in ("clean", "header", "member", "log", "verdict", "empty", "duplicate", "stop-key", "stop"):
        result = here / (leak + ".tar.gz")
        summary = json.dumps({"cases": [{"case": "cli_path", "verdict": "PASS" if leak != "verdict" else "PASS\nextra"}],
                              "info": key.decode() if leak == "member" else ""}).encode()
        if leak in ("empty", "stop-key", "stop", "duplicate"):
            reason = {"stop-key":key.decode(), "empty":""}.get(leak, "failed to start")
            summary = json.dumps({"cases":[], "stopped":reason}).encode()
        with source.open("wb") as raw, gzip.GzipFile(filename=key.decode() if leak == "header" else "",
                fileobj=raw, mode="wb") as zipped, tarfile.open(fileobj=zipped, mode="w") as bundle:
            row = tarfile.TarInfo(top + "summary.json")
            row.size = len(summary)
            bundle.addfile(row, io.BytesIO(summary))
            if leak == "duplicate":
                bundle.addfile(row, io.BytesIO(summary))
        log.write_bytes(b"run: verdict cli_path PASS\n" + (key if leak == "log" else b""))
        run = subprocess.run([sys.executable, "-I", Path(__file__).with_name("scan.py"),
                              "path", source, result, top, log], env={"KNOWN":key.decode()}, capture_output=True)
        assert key not in run.stdout + run.stderr
        if leak == "stop":
            assert run.returncode == 0 and result.read_bytes() == source.read_bytes(), run
            assert run.stdout == b"run: stopped cli_path before verdict\n"
        elif leak == "clean":
            assert run.returncode == 0 and result.read_bytes() == source.read_bytes(), run
            assert run.stdout == b"run: verdict cli_path PASS\n"
        else:
            assert run.returncode and not result.exists() and not run.stdout, (leak, run)
print("path_test: all passed")
