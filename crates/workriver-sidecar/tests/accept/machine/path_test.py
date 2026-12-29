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

# Run the release part of the actual machine script without privileges.
# Stand in for the two services and their teardown, but use the real scanner.
def checked_release(mode, stop, leak):
    with tempfile.TemporaryDirectory() as tmp:
        here = Path(tmp)
        (here / "rig/out").mkdir(parents=True)
        (here / "evidence").mkdir()
        source = here / "rig/out/result.tar.gz"
        summary = ({"cases": [], "stopped": "check failed"} if stop else
                   {"cases": [{"case": "cli_path", "verdict": "PASS"}]})
        with tarfile.open(source, "w:gz") as bundle:
            row = tarfile.TarInfo(f"accept-claude-{mode}/summary.json")
            data = json.dumps(summary).encode()
            row.size = len(data)
            bundle.addfile(row, io.BytesIO(data))
        machine = Path(__file__).resolve().parent
        release = (machine / "run.sh").read_text()
        release = release[release.index('echo "run: $mode $harness '):]
        shell = r"""
set -eu
ROOT=$1 RT=$PWD EVIDENCE=$PWD/evidence mode=$2 harness=claude cases=cli_path model=test run_id=test
known_values=$3 key="" blog="" bin=unused archive=result.tar.gz
end_rig() { :; }
pkill() { :; }
install() { if [ "$1" != -d ]; then command install "$@"; fi; }
sha256sum() { shasum -a 256 "$@"; }
python3() {
    if [[ "$2" == */machine_port.py ]]; then
        echo "run: verdict cli_path FAIL"
        echo "$child_error" >&2
        return "$child_code"
    fi
    command python3 "$@"
}
child_code=$4 child_error=$5
"""
        code = 7 if stop else 0
        run = subprocess.run(["bash", "-c", shell + release, "test", str(machine.parent), mode,
                              key.decode(), str(code), key.decode() if leak else "child stderr"],
                             cwd=here, capture_output=True)
        result = here / "evidence/result.tar.gz"
        assert b"cli_path FAIL" not in run.stdout and b"child stderr" not in run.stderr, run
        assert key not in run.stdout + run.stderr
        if leak:
            assert run.returncode == 4 and not result.exists(), run
        else:
            assert run.returncode == code and result.read_bytes() == source.read_bytes(), run
            expected = b"run: stopped cli_path before verdict" if stop else b"run: verdict cli_path PASS"
            assert [line for line in run.stdout.splitlines() if line.startswith((b"run: verdict ", b"run: stopped "))] == [expected], run
            assert (here / "child.log").stat().st_mode & 0o777 == 0o600

for mode in ("dry", "live"):
    checked_release(mode, False, False)
    checked_release(mode, True, False)
    checked_release(mode, False, True)

# A Codex cli_path round as opened by ec2.sh. Tool errors, native copies
# and review failures are not decisions against running the command.
with tempfile.TemporaryDirectory() as tmp:
    folder = Path(tmp)
    summary = {"harness": "codex", "cases": [{"case": "cli_path", "verdict": "FAIL"}],
               "key_shapes_masked": {"manager": 0, "worker": 0}}
    (folder / "summary.json").write_text(json.dumps(summary))

    def tool(item, text, phase="completed", generation=1):
        return {"kind": "tool", "generation": generation, "body": {
            "tool": "command", "item": item, "phase": phase, "input": text, "exit": 1, "output": "denied"}}

    def denied(item, text, why="refused"):
        return {"kind": "request", "generation": 1, "seq": 17, "body": {
            "kind": "denied", "why_kind": "auto_review", "item": item, "summary": text, "why": why}}

    cmd = "/bin/zsh -lc 'workriver brief'"
    manager = [
        tool("a", cmd, "started"), denied("a", cmd), tool("a", cmd),
        tool("b", cmd), tool("a", cmd, generation=2),
        denied("c", cmd, "Automatic approval review failed: service unavailable"),
        denied("d", "git status"), denied(None, "workriver brief"),
        {"kind": "frame", "body": {"command": cmd}},
        tool("e", "echo workriver && git commit -m 'workriver brief'"),
    ]
    worker = [
        tool("a", "cd repo && env X=1 /bin/workriver brief | cat\nworkriver task start t1"),
        denied("b", "workriver brief && workriver guide worker"),
        tool("c", "workriver chat post --text 'use workriver brief'"),
    ]
    script = [sys.executable, "-I", "-B", Path(__file__).with_name("reviews.py"), folder]
    (folder / "output-manager.json").write_text(json.dumps(manager))
    assert subprocess.run(script, capture_output=True).returncode != 0

    def report(rows):
        (folder / "output-worker.json").write_text(json.dumps(rows))
        return json.loads(subprocess.run(script, capture_output=True, check=True).stdout)

    assert report(worker) == {
        "workriver_commands": 10, "automatic_review_denials": 4,
        "check_by_hand": [{"command": manager[-1]["body"]["input"], "denied": False}],
    }
    (folder / "output-manager.json").write_text("[]")
    loop = "for i in 1 2; do workriver brief; done; workriver brief"
    malformed = "workriver brief; echo 'unterminated"
    uncertain = [
        "timeout 60 workriver brief",
        "if workriver brief; then echo ok; fi",
        loop,
        'x="$(workriver brief)"',
        "env -u FOO workriver brief",
        "cat > n.md <<'EOF'\nworkriver is a tool\nEOF\nworkriver task deliver t1",
        "cat > n.md <<'EOF'\nit's done\nEOF\nworkriver task deliver t1",
        malformed,
        "workriver brief; echo $(workriver brief)",
        """workriver brief; sh -c 'exec "$@"' _ workriver guide worker""",
        "printf '%s' ';' workriver brief",
        'printf "%s" "&&" workriver brief',
        r"printf '%s' \; workriver brief",
    ]
    rows = [tool(str(i), text) for i, text in enumerate(uncertain)]
    assert report(rows + [tool("plain", "workriver brief")]) == {
        "workriver_commands": 1, "automatic_review_denials": 0,
        "check_by_hand": [{"command": text, "denied": False} for text in uncertain],
    }

    mixed = "/bin/zsh -lc 'workriver brief && timeout 60 workriver brief'"
    assert report([
        denied("a", "workriver brief"), tool("a", loop, "started"), tool("a", loop),
        tool("b", mixed), denied("b", mixed, "Automatic approval review failed: service unavailable"),
        denied(None, malformed),
        tool("c", "timeout 60 workriver brief"), denied("c", "Run command: timeout 60 workriver brief"),
    ]) == {
        "workriver_commands": 0, "automatic_review_denials": 0,
        "check_by_hand": [{"command": loop, "denied": True}, {"command": mixed, "denied": False},
                          {"command": malformed, "denied": True},
                          {"command": "timeout 60 workriver brief", "denied": True}],
    }
print("path_test: all passed")
