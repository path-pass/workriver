#!/usr/bin/env python3
"""signin_cases.py and signin_fixture.py against a FAKE Claude CLI (__fixtures__/fake_claude) on
127.0.0.1: no real CLI, no key, no account, no host outside, nothing of the user's. Run by the
test accept_machine (cargo test -p workriver-sidecar --features rig-tests --test accept_machine), or by hand:

    python3 -I crates/workriver-sidecar/tests/accept/machine/signin_test.py

It proves the scripts, not the CLI (each review finding of the mode has its section): the probe; the controls passing with a fake that signs in
as it should, and failing (the group not believed, its cases not run, exit 3) with one that never
sends its token; each case's turns, refusals, the return in place, the return by resume and the
limits as the fake plays them; a CLI that reads its login once at start shown as not returning
in place but after a resume; an unexpected route refused and counted; the report's files, the
table, and the archive passing root's scan (scan.py) with no made-up token or temporary path in
it.
"""

import http.client
import io
import json
import os
import signal
import socket
import ssl
import subprocess
import sys
import tarfile
import tempfile
import time
from types import SimpleNamespace
from unittest.mock import patch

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


def startup(d, sc):
    # Neither the driver's scrub nor binding the fixture may wait on a reverse lookup.
    a = SimpleNamespace(out=d, tmp=d, ca=os.path.join(d, "ca.pem"), cert=os.path.join(d, "leaf.pem"),
                        key=os.path.join(d, "leaf.key"), listen=0, extra_env=[], extra_path=[], deadline_s=15,
                        cases="")
    with patch.dict(os.environ, SIGNIN_HOST_FQDN="rig.example.invalid"), \
            patch.object(socket, "gethostname", return_value="rig-host"), \
            patch.object(socket, "gethostbyaddr", side_effect=AssertionError("offline startup tried a reverse lookup")):
        driver = sc.Driver(a)
        try:
            if driver.scrub("rig-host rig.example.invalid") != "<host> <host>":
                fail("the host's names were not both scrubbed")
            if driver.scrub("127.0.0.1 10.4.9.2") != "<address> <address>":
                fail("local addresses in a probe failure were not scrubbed")
        finally:
            driver.fixture.stop()


def deadline(d, fb, name, variant, seconds):
    # One second of observation slack for interpreter startup, scheduling and reading the report.
    t0 = time.monotonic()
    r, s, out, _ = drive(d, name, fb, [f"FAKE_CLAUDE_{variant}=1"],
                         ["--envs", "quiet", "--turn-s", "120", "--cases", "running_refused,return_resume",
                          "--deadline-s", str(seconds), "--reserve-s", "1"])
    took = time.monotonic() - t0
    if r.returncode != 2 or not s or not s["deadline_hit"] or s["incomplete"] != ["9.9.1-quiet running_refused"] \
            or ("9.9.1-quiet", "return_resume") in rows(s):
        fail(f"{name}: exit {r.returncode} after {took:.2f} s, {s and s['incomplete']}\n{r.stdout}\n{r.stderr}")
    c = case(out, "9.9.1-quiet", "running_refused")
    if c["failed_turn"]["outcome"] != "cut-by-deadline" or took > seconds + 1 \
            or (variant == "STUCK" and c["procs"][0]["exit"]["code"] != -signal.SIGKILL):
        fail(f"{name}: {took:.2f} s, case {c['duration_ms']} ms, {c['events']}")
    if "CUT by the deadline" not in open(os.path.join(out, "accept-claude-signin", "summary.md")).read():
        fail("the table does not say a case was cut")
    ok(f"{name}: deadline {seconds} s, ended in {took:.2f} s, exit 2")


def refreshed_by(token, answer):
    return token["t_us"] <= answer["t_us"]


def refresh_order(d, sc):
    # Fixed fixture times. Rounding start and request apart gives 60 - 35 = 25,
    # even though the later answer is still only 24 ms into this case.
    fixture = SimpleNamespace(us=lambda: 35_900, mark=lambda: 0)
    c = sc.Case(SimpleNamespace(fixture=fixture, tmp=d), {"id": "fixed"}, "refresh")
    req = c.req({"t_us": 60_027, "t_ms": 60, "route": "token"})
    token = {"t_us": req["t_us"], "case_t_ms": req["t_ms"]}
    answer = {"t_us": 60_028, "t_ms": c.ms(60_028)}
    if not refreshed_by(token, answer) or token["case_t_ms"] != 24 or answer["t_ms"] != 24:
        fail(f"earlier refresh rejected: {token}, {answer}")
    if refreshed_by(token, {"t_us": 60_026, "t_ms": 24}):
        fail("a later refresh passed within the same displayed millisecond")
    ok("a refresh and an answer one microsecond apart are ordered both ways")


def measurements(out, g):
    """Check the experiment against the raw input, output and HTTPS requests independently."""
    root = os.path.join(out, "accept-claude-signin")

    def lines(name, file):
        with open(os.path.join(root, "cases", g, name, file + ".jsonl")) as f:
            return [json.loads(line) for line in f]

    def frames(name, file):
        return [json.loads(row["line"]) for row in lines(name, file)]

    table = open(os.path.join(root, "summary.md")).read()
    for name, resumed in (("rewind_fresh", False), ("rewind_resume", True)):
        c = case(out, g, name)
        inputs = lines(name, "stdin")
        sent = frames(name, "stdin")
        procs = ["p1", "p1"] if resumed else []
        if [i["proc"] for i in inputs] != procs + ["p2" if resumed else "p1"] * 4 or len(c["procs"]) != 1 + resumed:
            fail(f"{name}: wrong process for the seed, failure, rewind or retry")
        if resumed and (sent[1]["message"]["content"].split()[0] != "MARK-1"
                        or c["procs"][0]["exit"]["how"] != "exited after its input closed"):
            fail(f"{name}: seed not sent and closed")
        init, failed, control, retry = sent[-4:]
        if init["request"]["subtype"] != "initialize" or failed["message"]["content"].split()[0] != "MARK-2" \
                or retry["message"] != failed["message"] or retry["uuid"] == failed["uuid"] \
                or control["request"] != {"subtype": "rewind_conversation", "target_message_uuid": failed["uuid"]}:
            fail(f"{name}: need a first-turn failure, immediate plain rewind and one identical retry with a new UUID")
        history = {"MARK-1": 1} if resumed else {}
        seen = [(q["route"], q["status"], q.get("token") or q.get("refresh"), q.get("marks"))
                for q in lines(name, "fixture") if q["route"] in ("messages", "token")]
        expected = [("messages", 200, "A", history)] if resumed else []
        marks = {**history, "MARK-2": 1}
        if seen != expected + [("messages", 401, "A", marks), ("token", 400, "R", None), ("messages", 200, "C", marks)]:
            fail(f"{name}: wrong request order or history: {seen}")
        output = frames(name, "stdout")
        replies = [v["response"] for v in output if v["type"] == "control_response"
                   and v["response"]["request_id"] == control["request_id"]]
        preceding = next(v["uuid"] for v in output if v["type"] == "assistant") if resumed else None
        if len(replies) != 1 or replies[0] != c["rewinds"][0]["response"] or replies[0]["response"] != {
                "rewound": True, "removedUserMessageUuids": [failed["uuid"]], "precedingAssistantUuid": preceding}:
            fail(f"{name}: wrong rewind evidence: {replies}")
        if c["inconclusive"] or c["retry_copies"] != 1 or c["failed_turn"]["assistant_errors"] != ["authentication_failed"] \
                or not c["failed_turn"]["result"]["is_error"] or not c["turns"][-1]["ok"] \
                or f"| {g} | {name} | {preceding or 'null'} | {failed['uuid']} | true | 1 | {'1' if resumed else '—'} |" not in table \
                or (resumed and c["turns"][0]["assistant_uuids"] != [preceding]):
            fail(f"{name}: incomplete evidence of failure, rewind or retry")
    name = "rewind_restart"
    c = case(out, g, name)
    exits = [p["exit"] for p in c["procs"]]
    if exits != [{"how": "exited after its input closed", "code": code} for code in (1, 0)]:
        fail(f"restart: expected exit 1 after the failed turn and rewind, then 0 after recovery: {exits}")
    if [i["proc"] for i in lines(name, "stdin")] != ["p1"] * 4 + ["p2"] * 2:
        fail("restart: close the first process after the rewind, then resume")
    init, seed, failed, control, resume, restored = frames(name, "stdin")
    if [v["message"]["content"].split()[0] for v in (seed, failed, restored)] != ["MARK-1", "MARK-2", "MARK-3"] \
            or init["request"]["subtype"] != resume["request"]["subtype"] or resume["request"]["subtype"] != "initialize" \
            or control["request"] != {"subtype": "rewind_conversation", "target_message_uuid": failed["uuid"]}:
        fail("restart: wrong prompts, rewind target or flag")
    seen = [(q["token"], q["status"], q["marks"]) for q in lines(name, "fixture") if q["route"] == "messages"]
    if seen != [("A", 200, {"MARK-1": 1}), ("A", 401, {"MARK-1": 1, "MARK-2": 1}),
                ("C", 200, {"MARK-1": 1, "MARK-3": 1})]:
        fail(f"restart: wrong requests {seen}")
    if c["inconclusive"] or c["next"] != "after resume" or not c["turns"][-1]["ok"] \
            or c["copies"] != 0 or c["disk_before"] != ["MARK-1"] or c["disk_after"] != ["MARK-1", "MARK-3"] \
            or f"| {g} | rewind_restart | 0 | MARK-1 | MARK-1, MARK-3 |" not in table:
        fail("restart: missing recovery, wrong count or wrong transcript")
    for name, copies in (("repeat_failed", 3), ("rewind_failed", 0), ("rewind_plain", 0)):
        sent = frames(name, "stdin")
        prompts = [v for v in sent if v["type"] == "user"]
        expected = ["MARK-1", "MARK-2", "MARK-2", "MARK-2", "MARK-3"] + ([] if copies else ["MARK-2"])
        if [v["message"]["content"].split()[0] for v in prompts] != expected:
            fail(f"{name}: different text, missing attempt or wrong recovery prompt")
        if len({v["uuid"] for v in prompts}) != len(expected) or len({v["message"]["content"] for v in prompts[1:4]}) != 1:
            fail(f"{name}: each attempt needs its own UUID and the same body")
        restored = [r for r in lines(name, "fixture") if r["route"] == "messages" and r["token"] == "C" and r["status"] == 200]
        if not restored or restored[0]["marks"] != {"MARK-1": 1, "MARK-3": 1, **({"MARK-2": copies} if copies else {})}:
            fail(f"{name}: wrong history in the successful request")
        controls = [v for v in sent if v.get("request", {}).get("subtype") == "rewind_conversation"]
        conditional = name == "rewind_failed"
        targets = prompts[1:5] if conditional else prompts[1:4] if name == "rewind_plain" else []
        flags = {"if_unanswered": True} if conditional else {}
        if [v["request"] for v in controls] != [{"subtype": "rewind_conversation", "target_message_uuid": p["uuid"],
                                                **flags} for p in targets]:
            fail(f"{name}: wrong rewind target or flag")
        if any(sent[sent.index(p) + 1] != v for p, v in zip(targets, controls)):
            fail(f"{name}: another write came before the rewind")
        replies = {v["response"]["request_id"]: v["response"] for v in frames(name, "stdout") if v["type"] == "control_response"}
        expected_replies = [True, True, True] + ([False] if conditional else [])
        if controls and [replies[v["request_id"]]["response"]["rewound"] for v in controls] != expected_replies:
            fail("rewind: missing replies or the answered prompt was removed")
        if len(case(out, g, name)["procs"]) != 1:
            fail(f"{name}: process replaced")
        if controls and (restored[-1]["marks"] != {"MARK-1": 1, "MARK-3": 1, "MARK-2": 1}
                         or f"| {g} | {name} | 0 | 1 | yes |" not in table):
            fail("rewind: retry must keep the answered prompt and carry exactly one copy")
        if f"| {g} | {name} | {copies} |" not in table or (conditional and '"rewound": false' not in table):
            fail(f"{name}: missing copies or answered control in the report")
    usage = frames("usage_read", "stdin")
    if [v["request"]["subtype"] for v in usage] != ["initialize", "get_usage", "get_usage", "get_usage"]:
        fail("usage: a prompt was sent or a read omitted")
    seen = [(r["token"], r["status"], r.get("utilization")) for r in lines("usage_read", "fixture") if r["route"] == "usage"]
    if seen != [("A", 401, None), ("C", 200, 100), ("C", 200, 12)]:
        fail(f"usage: no refusal, replacement or lifted limit: {seen}")
    if any(f"| {g} | {label} |" not in table for label in ("expired", "at limit", "available")):
        fail("usage: the report lost a read")
    replies = [v["response"] for v in frames("usage_read", "stdout") if v["type"] == "control_response"]
    if [r["request_id"] for r in replies] != [v["request_id"] for v in usage] or replies[1]["subtype"] != "error" \
            or [r["response"]["five_hour"]["utilization"] for r in replies[2:]] != [100, 12]:
        fail("usage: mismatched control replies or no change in quota")
    for claim in ("seven_day", "xyz_week"):
        name = "limit_" + claim
        if not any(r.get("claim") == claim and r["status"] == 429 for r in lines(name, "fixture")):
            fail(f"the fixture did not send {claim}")
        if not any(v.get("rate_limit_info", {}).get("rateLimitType") == claim for v in frames(name, "stdout")):
            fail(f"the saved frames lost {claim}")
        if f"| {g} | {claim} | {claim} |" not in table:
            fail(f"the report lost the observed type for {claim}")
    ok(f"{g}: failed copies, conditional and plain rewind, prompt-free usage and named limits")


def report_tail(d):
    """Replay only the reporting end of signin.sh, after the archive's digest.
    ec2.sh returns the last 80 run lines. Four groups of 19 produce 81 lines."""
    archive = "accept-claude-signin-test-report.tar.gz"
    row = {"case": "rewind_fresh", "group": "test", "alive": "yes", "next": "in place"}
    summary = {"cases": [{"case": "controls", "verdict": "PASS"}], "rows": [row] * 76, "unexpected_routes": 0}
    data = json.dumps(summary).encode()
    with tarfile.open(os.path.join(d, archive), "w:gz") as t:
        info = tarfile.TarInfo("accept-claude-signin/summary.json")
        info.size = len(data)
        t.addfile(info, io.BytesIO(data))
    script = open(os.path.join(HERE, "signin.sh")).read().split("\n# --- report ", 1)[1].split("\n", 1)[1]
    digest = "a" * 64
    output = subprocess.check_output(["bash", "-eu", "-c", script], text=True,
                                     env=dict(PATH=os.environ["PATH"], EVIDENCE=d, archive=archive, sha=digest, code="0"))
    lines = [line for line in output.splitlines() if line.startswith("run: ")]
    tail = lines[-80:]
    if len(lines) != 81 or tail[-1] != "run: verdict controls PASS" or f"run: evidence {archive} sha256 {digest}" not in tail:
        fail(f"last 80 of {len(lines)} lines must end in the verdict and retain the evidence, got {lines[-3:]}")
    ok("the evidence and final control verdict survive the 80-line tail")


def main():
    with tempfile.TemporaryDirectory(prefix="signin_test-") as d:
        d = os.path.realpath(d)
        report_tail(d)
        sys.path.insert(0, HERE)
        sys.dont_write_bytecode = True
        import signin_cases as sc
        refresh_order(d, sc)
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
        missing = {name for name in ("rewind_fresh", "rewind_resume", "rewind_restart") if ("9.9.1-quiet", name) not in rw}
        if missing:
            fail(f"no rewind evidence for {sorted(missing)}")
        if len(rw) != 40:
            fail(f"{len(rw)} rows, 40 expected (20 a group)")
        tv = case(out, "9.9.1-quiet", "control_valid")["turns"][0]
        if [(q["route"], q["after_start"]) for q in tv["requests"]] != [("messages", True)]:
            fail(f"a turn's requests are not its own window's, marked against its start: {tv['requests']}")
        ok("the probe, the controls first, every case of both groups; a turn's requests within its own window")

        for g in ("9.9.1-product", "9.9.1-quiet"):
            measurements(out, g)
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
            if lp["limited_requests"] != 4 or rw[(g, "limit_429_plain")]["next"] != "in place (a new message after the limit)":
                fail(f"{g} plain limit: {lp['limited_requests']} limited, {rw[(g, 'limit_429_plain')]}")
            lu = rw[(g, "limit_429_unified")]
            if "rate_limit_event x1" not in lu["class"] or lu["next"] != "in place (a new message after the limit)" \
                    or case(out, g, "limit_429_unified")["limited_requests"] != 1:
                fail(f"{g} unified limit: {lu}")
        ok("each case's turns, refusals and next message, as the fake plays them")

        if "api.anthropic.com GET /api/hello" not in s["unexpected"] or s["unexpected_routes"] != 23:  # 20 cases, three resumes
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
        scan = subprocess.run([sys.executable, "-I", os.path.join(HERE, "scan.py"), "archive", arc, dst, "accept-claude-signin/"],
                              capture_output=True, text=True, env={"KNOWN": "", "PATH": "/usr/bin:/bin"})
        if scan.returncode != 0:
            fail(f"root's scan refused the archive: {scan.stderr}")
        ok("the report: a case's files, every frame timed, the table, nothing of a token or a path, root's scan passes")

        # 2. A CLI that reads its login once, at its start: not in place, after a resume.
        r, s, out, _ = drive(d, "sticky", fb, ["FAKE_CLAUDE_STICKY=1", "FAKE_CLAUDE_OMIT_PRECEDING=1", "FAKE_CLAUDE_STALE_DISK=1"],
                             ["--envs", "quiet", "--cases", "return_in_place,return_resume,repeat_failed,usage_read,rewind_fresh,rewind_restart"])
        rw = rows(s) if s else {}
        if r.returncode != 0 or rw.get(("9.9.1-quiet", "return_in_place"), {}).get("next") != "not in place" \
                or rw.get(("9.9.1-quiet", "return_resume"), {}).get("next") != "after resume":
            fail(f"a login read once: exit {r.returncode}, {rw}\n{r.stdout}\n{r.stderr}")
        ok("a CLI that reads its login once: not in place, after a resume (the classification follows the CLI)")
        sticky = open(os.path.join(out, "accept-claude-signin", "summary.md")).read()
        if "| 9.9.1-quiet | repeat_failed | ? |" not in sticky or "| 9.9.1-quiet | available | A 401" not in sticky:
            fail("a stale login must not yield a zero copy count or an apparent recovery")
        if "| 9.9.1-quiet | rewind_restart | 1 | MARK-1, MARK-2 | MARK-1, MARK-2, MARK-3 |" not in sticky:
            fail("a rewind in memory alone must show the old copy on disk and after resume")
        fresh = case(out, "9.9.1-quiet", "rewind_fresh")
        if "| 9.9.1-quiet | rewind_fresh | missing |" not in sticky or "retry_copies" in fresh or not fresh["inconclusive"]:
            fail("a missing predecessor field is not null, nor a failed retry evidence of a count")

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
        # 5. The turn's own result (P2-2, P2-3): a stray OK result before a turn's start is not
        # taken for it; the no-login control still sees its failure; the cases still conclude.
        r, s, out, _ = drive(d, "stray", fb, ["FAKE_CLAUDE_STRAY=1"], ["--envs", "quiet", "--cases", "refresh_refused_before,return_in_place"])
        rw = rows(s) if s else {}
        g = "9.9.1-quiet"
        if r.returncode != 0 or rw[(g, "control_no_login")]["class"] != "passed" \
                or rw[(g, "return_in_place")]["next"] != "in place" or "INCONCLUSIVE" in rw[(g, "refresh_refused_before")]["class"]:
            fail(f"stray results: exit {r.returncode}, {rw}")
        t = case(out, g, "control_no_login")["turns"][0]
        if t["stray_results"] != ["success"] or t["ok"] or not t["failed"]:
            fail(f"the stray OK was taken for the turn: {t}")
        ok("a stray OK result before a turn's start is not the turn's: the controls and cases read their own")

        # An error result no started turn owns ends no turn: inconclusive, its raw frame kept; so
        # the no-login control is not passed by it (nor any control), exit 3.
        r, s, out, _ = drive(d, "unowned", fb, ["FAKE_CLAUDE_UNOWNED_ERROR=1"], ["--envs", "quiet"])
        nl = rows(s).get((g, "control_no_login"), {}) if s else {}
        t = case(out, g, "control_no_login")["turns"][0] if s else {}
        if r.returncode != 3 or nl.get("class") != "FAILED" or "no terminal failure of MARK-1 seen (inconclusive-unowned)" not in nl.get("words", "") \
                or t.get("failed") or t.get("ok") or t.get("result") or "Not logged in" not in (t.get("unowned") or {}).get("raw", ""):
            fail(f"an unowned error: exit {r.returncode}, {nl}, {t}")
        ok("an error result no started turn owns is inconclusive, its raw frame kept: no control passes by it")

        # Each Messages request is its own turn's: a first turn OK with no request, then one request
        # carrying both marks in the second, passes no control (it would, read across the case).
        r, s, out, _ = drive(d, "skip", fb, ["FAKE_CLAUDE_SKIP_FIRST=1"], ["--envs", "quiet"])
        rw = rows(s) if s else {}
        cr = case(out, g, "control_refresh") if s else {}
        both = [q for t in cr.get("turns", []) for q in t["requests"] if q.get("status") == 200
                and (q.get("marks") or {}).get("MARK-1") and (q.get("marks") or {}).get("MARK-2")]
        if r.returncode != 3 or "no Messages 200 with B carrying MARK-1 within MARK-1's turn" not in rw.get((g, "control_refresh"), {}).get("words", "") \
                or "no Messages 200 with A carrying MARK-1" not in rw.get((g, "control_valid"), {}).get("words", "") \
                or len(both) != 1 or cr["turns"][0]["requests"] or not cr["turns"][1]["ok"]:
            fail(f"the history request stood in for the first turn: exit {r.returncode}, {rw}, {both}")
        ok("each Messages request is bound to its own turn: a later request carrying the history stands in for none")

        # A refresh the CLI makes at its start, before initialize, counts for the control.
        r, s, out, _ = drive(d, "early", fb, ["FAKE_CLAUDE_EARLY_REFRESH=1"], ["--envs", "quiet", "--cases", "refresh_refused_before"])
        cr = case(out, g, "control_refresh") if s else {}
        fx_lines = [json.loads(x) for x in open(os.path.join(out, "accept-claude-signin", "cases", g, "control_refresh", "fixture.jsonl"))]
        frames = [json.loads(x) for x in open(os.path.join(out, "accept-claude-signin", "cases", g, "control_refresh", "stdout.jsonl"))]
        answer = next(f for f in frames if '"control_response"' in f["line"])
        tok = [e for e in fx_lines if e["route"] == "token"]
        if r.returncode != 0 or not cr.get("passed") or not tok or not refreshed_by(tok[0], answer):
            fail(f"a refresh before initialize: exit {r.returncode}, {cr.get('why')}, {tok}, answered at {answer['t_us']} us")
        ok("a refresh before initialize counts: the control reads the whole case's requests, in order")

        # A CLI that answers nothing: initialize fails, the turn times out; no control passes.
        r, s, out, _ = drive(d, "mute", fb, ["FAKE_CLAUDE_MUTE=1"], ["--envs", "quiet", "--init-s", "2", "--turn-s", "3"])
        nl = rows(s).get((g, "control_no_login"), {}) if s else {}
        if r.returncode != 3 or nl.get("class") != "FAILED" or "initialize did not succeed" not in nl.get("words", "") \
                or "no terminal failure of MARK-1 seen (timeout)" not in nl.get("words", ""):
            fail(f"a mute CLI: exit {r.returncode}, {nl}")
        ok("a failed initialize and a timeout never pass a control (no login included)")

        # A refused sign-in that never ends its turn: every return case says inconclusive.
        r, s, out, _ = drive(d, "silent", fb, ["FAKE_CLAUDE_SILENT_FAIL=1"],
                             ["--envs", "quiet", "--turn-s", "3", "--cases", "running_refused,return_in_place,return_no_replace,return_resume"])
        rw = rows(s) if s else {}
        for c in ("return_in_place", "return_no_replace", "return_resume"):
            if rw.get((g, c), {}).get("next") != "inconclusive":
                fail(f"silent {c}: {rw.get((g, c))}")
        if "no terminal failure of MARK-2 (timeout)" not in rw[(g, "running_refused")]["class"] or r.returncode != 0:
            fail(f"silent running_refused: exit {r.returncode}, {rw[(g, 'running_refused')]}")
        if any(len(case(out, g, c)["turns"]) != 2 for c in ("return_in_place", "return_no_replace", "return_resume")):
            fail("a return was tried on a turn that never failed")
        ok("a timeout is never a failure seen: the returns are inconclusive and not tried")

        # The output closed while the process runs: not an exit.
        r, s, out, _ = drive(d, "closed", fb, ["FAKE_CLAUDE_CLOSE_STDOUT=1"], ["--envs", "quiet", "--turn-s", "5", "--cases", "running_refused"])
        rr = case(out, g, "running_refused") if s else {}
        if rr.get("failed_turn", {}).get("outcome") != "output-closed" or rr.get("alive_after_failure") is not True:
            fail(f"an output closed: {rr.get('failed_turn', {}).get('outcome')}, alive {rr.get('alive_after_failure')}")
        ok("the end of the output alone is no exit: output-closed, the process alive")

        # 6. The unified limit ends at its reset on the fixture's clock (P2-4): a CLI that waits it
        # out and asks again by itself gets OK, with no new message.
        r, s, out, _ = drive(d, "reset", fb, ["FAKE_CLAUDE_WAIT_RESET=1"], ["--envs", "quiet", "--cases", "limit_429_unified"])
        lu = rows(s).get((g, "limit_429_unified"), {}) if s else {}
        lifted = [json.loads(x) for x in open(os.path.join(out, "accept-claude-signin", "cases", g, "limit_429_unified", "fixture.jsonl"))]
        if r.returncode != 0 or lu.get("next") != "by itself after the reset (no new message)" or not any(e.get("limit_lifted") for e in lifted):
            fail(f"the reset: exit {r.returncode}, {lu}")
        ok("the unified limit ends at its reset by itself; a retry after it is told apart from a new message")

        # 7. The deadline bounds every wait (P2-5): a turn that never ends is cut, the run ends in
        # time and says it is incomplete (exit 2).
        startup(d, sc)
        deadline(d, fb, "deadline", "SILENT_FAIL", 15)
        deadline(d, fb, "stuck", "STUCK", 4)
        if sc.exit_code("PASS", [{"broken": True}], False) != 2 or sc.exit_code("PASS", [{}], False) != 0 \
                or sc.exit_code("FAIL", [{"cut": True}], False) != 2 or sc.exit_code("STOPPED", [], True) != 3:
            fail("the exit code of a broken or cut case")
        ok("a broken case is exit 2")

        # 8. Any method reaches the fixture's handling (P3-2): PATCH and OPTIONS refused, logged,
        # counted.
        import signin_fixture as sf
        f = sf.Fixture(0, os.path.join(d, "leaf.pem"), os.path.join(d, "leaf.key")).start()
        try:
            ctx = ssl.create_default_context(cafile=os.path.join(d, "ca.pem"))
            for m in ("PATCH", "OPTIONS", "PROPFIND"):
                c = http.client.HTTPSConnection("api.anthropic.com", context=ctx, timeout=10)
                c.sock = ctx.wrap_socket(socket.create_connection(("127.0.0.1", f.port)), server_hostname="api.anthropic.com")
                c.request(m, "/v1/anything")
                if c.getresponse().status != 404:
                    fail(f"{m} not refused by the fixture")
                c.close()
            got = [(e["method"], e["route"]) for e in f.entries()]
            if got != [("PATCH", "unexpected"), ("OPTIONS", "unexpected"), ("PROPFIND", "unexpected")] or f.unexpected != 3:
                fail(f"the methods' log: {got}, {f.unexpected}")
        finally:
            f.stop()
        ok("any method is logged, refused and counted as unexpected")
    print("signin_test: all passed")


if __name__ == "__main__":
    main()
