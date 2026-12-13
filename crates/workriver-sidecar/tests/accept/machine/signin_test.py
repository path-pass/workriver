#!/usr/bin/env python3
"""signin_cases.py and signin_fixture.py against a FAKE Claude CLI (__fixtures__/fake_claude) on
127.0.0.1: no real CLI, no key, no account, no host outside, nothing of the user's. Run by the
test accept_machine (cargo test -p workriver-sidecar --test accept_machine), or by hand:

    python3 -I crates/workriver-sidecar/tests/accept/machine/signin_test.py

It proves the scripts, not the CLI: the probe; the controls passing with a fake that signs in
as it should, and failing (the group not believed, its cases not run, exit 3) with one that never
sends its token; each case's turns, refusals, the return in place, the return by resume and the
limits as the fake plays them; a CLI that reads its login once at start shown as not returning
in place but after a resume; an unexpected route refused and counted; the report's files, the
table, and the archive passing root's scan (scan.py) with no made-up token or temporary path in
it.
"""

import json
import os
import socket
import subprocess
import sys
import tarfile
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def fail(why):
    print("signin_test: FAIL:", why, file=sys.stderr)
    sys.exit(1)


def ok(what):
    print("signin_test: ok:", what, flush=True)


def openssl(*args, cwd):
    subprocess.run(["openssl", *args], cwd=cwd, check=True, capture_output=True)


def certificates(d):
    """A CA and a leaf naming both services, as signin.sh makes them on the machine."""
    openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes",
            "-keyout", "ca.key", "-out", "ca.pem", "-days", "1", "-subj", "/CN=signin test CA",
            "-addext", "basicConstraints=critical,CA:TRUE", "-addext", "keyUsage=critical,keyCertSign,cRLSign", cwd=d)
    openssl("req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes",
            "-keyout", "leaf.key", "-out", "leaf.csr", "-subj", "/CN=platform.claude.com", cwd=d)
    with open(os.path.join(d, "leaf.ext"), "w") as f:
        f.write("basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\n"
                "extendedKeyUsage=serverAuth\nsubjectAltName=DNS:platform.claude.com,DNS:api.anthropic.com\n"
                "authorityKeyIdentifier=keyid\nsubjectKeyIdentifier=hash\n")
    openssl("x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial",
            "-days", "1", "-out", "leaf.pem", "-extfile", "leaf.ext", cwd=d)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def fake(d):
    """The fake CLI, made executable with this Python (no interpreter looked up on PATH)."""
    src = open(os.path.join(HERE, "__fixtures__", "fake_claude")).read().split("\n", 1)[1]
    p = os.path.join(d, "fake-claude")
    with open(p, "w") as f:
        f.write(f"#!{sys.executable}\n{src}")
    os.chmod(p, 0o755)
    return p


def drive(d, name, fake_bin, env_extra=(), args=(), connect=None):
    port = free_port()
    out, tmp = os.path.join(d, name, "out"), os.path.join(d, name, "tmp")
    os.makedirs(out)
    os.makedirs(tmp)
    cmd = [sys.executable, "-I", os.path.join(HERE, "signin_cases.py"), "--claude", f"9.9.1={fake_bin}",
           "--out", out, "--tmp", tmp, "--ca", os.path.join(d, "ca.pem"), "--cert", os.path.join(d, "leaf.pem"),
           "--key", os.path.join(d, "leaf.key"), "--listen", str(port), "--connect", connect or f"127.0.0.1:{port}",
           "--run-id", f"test-{name}", "--watch-s", "1", "--reset-s", "2", "--deadline-s", "600",
           "--extra-env", f"FAKE_CLAUDE_ORIGIN=127.0.0.1:{port}", *[f"--extra-env={e}" for e in env_extra], *args]
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=900, env={"PATH": "/usr/bin:/bin"})
    report = os.path.join(out, "accept-claude-signin")
    s = json.load(open(os.path.join(report, "summary.json"))) if os.path.exists(os.path.join(report, "summary.json")) else None
    return r, s, out, tmp


def case(out, group, name):
    return json.load(open(os.path.join(out, "accept-claude-signin", "cases", group, name, "case.json")))


def rows(s):
    return {(r["group"], r["case"]): r for r in s["rows"]}


def main():
    with tempfile.TemporaryDirectory(prefix="signin_test-") as d:
        d = os.path.realpath(d)
        certificates(d)
        fb = fake(d)

        # 1. The whole run with a fake that signs in as it should, in both environments.
        r, s, out, tmp = drive(d, "whole", fb)
        if r.returncode != 0 or s is None:
            fail(f"the whole run: exit {r.returncode}\n{r.stdout}\n{r.stderr}")
        if s["cases"] != [{"case": "controls", "verdict": "PASS", "why": "groups believed: 9.9.1-product=True, 9.9.1-quiet=True"}]:
            fail(f"the verdict: {s['cases']}")
        if s["probe"] != {"platform.claude.com": "ok", "api.anthropic.com": "ok"}:
            fail(f"the probe: {s['probe']}")
        rw = rows(s)
        if len(rw) != 22:
            fail(f"{len(rw)} rows, 22 expected (11 a group)")
        ok("the probe, the controls first, every case of both groups")

        for g in ("9.9.1-product", "9.9.1-quiet"):
            for c in ("control_valid", "control_refresh", "control_no_login"):
                if rw[(g, c)]["class"] != "passed":
                    fail(f"{g} {c}: {rw[(g, c)]}")
            ctl = case(out, g, "control_refresh")
            if not ctl["rotated_file"]:
                fail("the refreshed login was not seen in the file")
            for c in ("refresh_refused_before", "api401_then_refused", "running_refused"):
                if "assistant.error=authentication_failed" not in rw[(g, c)]["class"] or "could not be refreshed" not in rw[(g, c)]["words"]:
                    fail(f"{g} {c}: {rw[(g, c)]}")
            rb = case(out, g, "refresh_refused_before")
            routes = [(q["route"], q["status"]) for q in rb["turns"][0]["requests"] if q["route"] != "unexpected"]
            if routes != [("token", 400)]:
                fail(f"refused before any request: {routes}")
            a4 = case(out, g, "api401_then_refused")
            routes = [(q["route"], q["status"], q.get("token") or q.get("refresh")) for q in a4["turns"][0]["requests"] if q["route"] != "unexpected"]
            if routes != [("messages", 401, "A"), ("token", 400, "R")]:
                fail(f"a 401 then a refused refresh: {routes}")
            if rw[(g, "return_in_place")]["next"] != "in place" or rw[(g, "return_in_place")]["alive"] != "yes":
                fail(f"{g} in place: {rw[(g, 'return_in_place')]}")
            if not rw[(g, "return_no_replace")]["next"].startswith("not"):
                fail(f"{g} no replacement: {rw[(g, 'return_no_replace')]}")
            rr = case(out, g, "return_resume")
            if rw[(g, "return_resume")]["next"] != "after resume" or rr["marks_in_resumed_request"] != [{"MARK-1": 1, "MARK-2": 1, "MARK-3": 1}]:
                fail(f"{g} resume: {rw[(g, 'return_resume')]}, {rr.get('marks_in_resumed_request')}")
            if [p["exit"]["how"] for p in rr["procs"]] != ["exited after its input closed"] * 2:
                fail(f"the processes' ends: {rr['procs']}")
            lp = case(out, g, "limit_429_plain")
            if lp["limited_requests"] != 4 or rw[(g, "limit_429_plain")]["next"] != "in place":
                fail(f"{g} plain limit: {lp['limited_requests']} limited, {rw[(g, 'limit_429_plain')]}")
            lu = rw[(g, "limit_429_unified")]
            if "rate_limit_event x1" not in lu["class"] or lu["next"] != "in place" or case(out, g, "limit_429_unified")["limited_requests"] != 1:
                fail(f"{g} unified limit: {lu}")
        ok("each case's turns, refusals and next message, as the fake plays them")

        if "api.anthropic.com GET /api/hello" not in s["unexpected"] or s["unexpected_routes"] != 12:  # 11 cases, the resume starting two processes
            fail(f"the unexpected route: {s['unexpected_routes']} {s['unexpected']}")
        for c in ("control_valid", "return_resume"):
            quiet = [json.loads(x) for x in open(os.path.join(out, "accept-claude-signin", "cases", "9.9.1-quiet", c, "fixture.jsonl"))]
            if any(e["route"] == "unexpected" for e in quiet):
                fail("an unexpected route in the quiet environment")
        ok("an unexpected route refused and counted (the product environment only)")

        report = os.path.join(out, "accept-claude-signin")
        names = sorted(os.listdir(os.path.join(report, "cases", "9.9.1-product", "return_resume")))
        if names != ["case.json", "fixture.jsonl", "stderr.txt", "stdin.jsonl", "stdout.jsonl"]:
            fail(f"a case's files: {names}")
        frames = [json.loads(x) for x in open(os.path.join(report, "cases", "9.9.1-product", "return_resume", "stdout.jsonl"))]
        if {f["proc"] for f in frames} != {"p1", "p2"} or not all(isinstance(f["t_ms"], int) for f in frames):
            fail("the frames of both processes, timed")
        table = open(os.path.join(report, "summary.md")).read()
        if "| 9.9.1-quiet | return_in_place |" not in table or "| process alive | next message works |" not in table:
            fail("the short table")
        for root, _, files in os.walk(report):
            for f in files:
                text = open(os.path.join(root, f)).read()
                if "sk-ant-" in text or tmp in text or d in text:
                    fail(f"{f} holds a token or a temporary path")
        arc = os.path.join(out, "accept-claude-signin-test-whole.tar.gz")
        with tarfile.open(arc) as t:
            if any(not (m.name + "/").startswith("accept-claude-signin/") for m in t.getmembers()):
                fail("an archive member outside accept-claude-signin/")
        dst = os.path.join(d, "scanned.tar.gz")
        sc = subprocess.run([sys.executable, "-I", os.path.join(HERE, "scan.py"), "archive", arc, dst, "accept-claude-signin/"],
                            capture_output=True, text=True, env={"KNOWN": "", "PATH": "/usr/bin:/bin"})
        if sc.returncode != 0:
            fail(f"root's scan refused the archive: {sc.stderr}")
        ok("the report: a case's files, every frame timed, the table, nothing of a token or a path, root's scan passes")

        # 2. A CLI that reads its login once, at its start: not in place, after a resume.
        r, s, out, _ = drive(d, "sticky", fb, ["FAKE_CLAUDE_STICKY=1"], ["--envs", "quiet", "--cases", "return_in_place,return_resume"])
        rw = rows(s) if s else {}
        if r.returncode != 0 or rw.get(("9.9.1-quiet", "return_in_place"), {}).get("next") != "not in place" \
                or rw.get(("9.9.1-quiet", "return_resume"), {}).get("next") != "after resume":
            fail(f"a login read once: exit {r.returncode}, {rw}\n{r.stdout}\n{r.stderr}")
        ok("a CLI that reads its login once: not in place, after a resume (the classification follows the CLI)")

        # 3. A fake that never sends its token: no control passes, nothing else runs, exit 3.
        r, s, out, _ = drive(d, "broken", fb, ["FAKE_CLAUDE_BROKEN=1"], ["--envs", "quiet"])
        if r.returncode != 3 or s["cases"][0]["verdict"] != "STOPPED" or any(not x["case"].startswith("control_") for x in s["rows"]):
            fail(f"a control failing: exit {r.returncode}, {s and s['cases']}, {s and [x['case'] for x in s['rows']]}")
        if "NOT believed" not in r.stdout:
            fail("the run does not say the fixture is not believed")
        ok("a failed control: the fixture not believed, no case runs, exit 3")

        # 4. The probe failing (the names reach nothing): exit 5, no CLI started.
        r, s, out, _ = drive(d, "probe", fb, args=["--envs", "quiet"], connect=f"127.0.0.1:{free_port()}")
        if r.returncode != 5 or s["rows"]:
            fail(f"a failed probe: exit {r.returncode}, {s and s['rows']}")
        ok("a failed probe: exit 5, nothing runs")
    print("signin_test: all passed")


if __name__ == "__main__":
    main()
