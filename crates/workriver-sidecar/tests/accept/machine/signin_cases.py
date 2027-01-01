#!/usr/bin/env python3
"""The signin mode's case driver (docs/design/next/accept-ec2.md, section 9): it measures what
the Claude CLI does when its subscription sign-in has expired and when it is back, against the
local fixture (signin_fixture.py, run here in a thread), with made-up logins alone. No key, no
secret, no account, no model. Python's standard library alone.

On the machine signin.sh runs it as the rig's user, after the names are mapped and the way out
is closed; locally signin_test.py runs it against a fake CLI. Never point it at a real CLI on a
machine that has a network or a login of its own.

    signin_cases.py --claude VERSION=PATH [--claude ...] --out DIR --tmp DIR --ca CA.pem
                    --cert LEAF.pem --key LEAF.key --listen PORT --connect HOST:PORT
                    [--envs product,quiet] [--hosts-check] [--extra-env K=V ...]
                    [--run-id ID] [--deadline-s S] [--reserve-s S] [--extra-path DIR]
                    [--cases A,B] [--watch-s S] [--reset-s S] [--init-s S] [--turn-s S]

--connect: where each name is reached (the machine: 127.0.0.1:443, which root redirects to the
fixture's port; a test: the fixture's own port). --hosts-check: each name must resolve to
127.0.0.1 alone (the machine's hosts file). --extra-env: a test's alone (the fake CLI's address).

What it does:
1. The probe: each name reached over TLS, its certificate checked against the CA, the fixture's
   answer seen. Failed: exit 5, nothing runs.
2. For each group (a CLI version x an environment: `product`, the product's environment;
   `quiet`, with the rig's three switches of tests/claude/home.rs), the three controls first: a
   valid made-up login gets OK; an expired one whose refresh succeeds gets OK (twice); no login
   gets a failure and no OK. Each passes on positive evidence alone, in order (initialize
   succeeded; the marked turn's own result; the requests the fixture saw); a timeout never passes.
   A group whose controls do not all pass is not believed: none of its cases runs.
3. The cases of each believed group (CASES below), each in a fresh HOME and CLAUDE_CONFIG_DIR,
   with the product's command line (sidecar.md 5A.1 / 5B.1). A case whose ground was not seen
   (the first OK, the refusal, the terminal failure, in that order) says `inconclusive` and why,
   and draws no conclusion about the return.
4. The report: OUT/accept-claude-signin/ (per case its stdin, every stdout frame, stderr, the
   fixture's log, timings, exits; summary.json; summary.md, the short table) and its archive
   OUT/accept-claude-signin-RUN.tar.gz. Every file is scrubbed before it is written (the
   made-up tokens by value, the run's paths, the host's names, the shapes root's scan refuses),
   so the archive passes scan.py; nothing else of a frame is changed.

Every wait is bounded by the deadline, less a reserve for closing, writing and packing.

Exit: 0 every group believed and every case complete; 1 a group not believed (FAIL); 3 no group
believed (STOPPED: the fixture is not believed); 2 incomplete (a case broken or cut by the
deadline, or the deadline before a case); 5 the probe failed.
"""

import argparse
import json
import os
import re
import secrets
import signal
import socket
import ssl
import subprocess
import sys
import tarfile
import threading
import time
import uuid
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
# The fixture beside this file (root's folder on the machine); no bytecode left in the checkout.
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)
import signin_fixture as fx  # noqa: E402
from scan import LOCAL_IPV4  # noqa: E402

TOP = "accept-claude-signin"
GUIDE = "Reply OK without tools."
# The rig's three switches (tests/claude/home.rs RIG): the `quiet` environment.
QUIET = {"DISABLE_AUTOUPDATER": "1", "DISABLE_TELEMETRY": "1", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}
CLOSE_S = 10
HOUR_MS = 3600 * 1000
CASES = ["refresh_refused_before", "api401_then_refused", "running_refused", "return_in_place",
         "return_no_replace", "return_resume", "limit_429_plain", "limit_429_unified",
         "repeat_failed", "rewind_failed", "rewind_plain", "rewind_fresh", "rewind_resume", "rewind_restart",
         "usage_read", "limit_seven_day", "limit_xyz_week"]
CONTROLS = ["control_valid", "control_refresh", "control_no_login"]


def now_ms():
    return int(time.time() * 1000)


# --- the scrub: what root's scan.py refuses never reaches a file ------------------------------
SHAPES = [
    (re.compile(LOCAL_IPV4), "<address>"),
    (re.compile(r"(Bearer\s+)[A-Za-z0-9._~+/=\-]{8,}"), r"\1<token>"),
    (re.compile(r"sk-ant-[A-Za-z0-9_\-]{6,}"), "<key>"),
    (re.compile(r"bedrock-api-key-[A-Za-z0-9+/=_\-]{8,}"), "<key>"),
    (re.compile(r"ABSK[A-Za-z0-9+/=]{16,}"), "<key>"),
    (re.compile(r"\b(AKIA|ASIA)[A-Z0-9]{16}\b"), "<aws-key-id>"),
    (re.compile(r"arn:aws[a-z\-]*:[^\s\"',]*"), "<arn>"),
    (re.compile(r"\bip-\d{1,3}-\d{1,3}-\d{1,3}-\d{1,3}(\.[A-Za-z0-9.\-]+)?"), "<host>"),
    (re.compile(r"\b(i|vol|eni|sg|subnet|vpc|snap|ami|r)-(?:[0-9a-f]{17}|[0-9a-f]{8})\b"), r"<\1-id>"),
]
DIGITS = re.compile(r"[0-9]+")


class Scrub:
    def __init__(self):
        self.exact = []

    def add(self, value, to):
        if value and len(value) >= 4:
            self.exact.append((value, to))
            self.exact.sort(key=lambda p: -len(p[0]))

    def __call__(self, text):
        for v, to in self.exact:
            text = text.replace(v, to)
        for r, to in SHAPES:
            text = r.sub(to, text)
        return DIGITS.sub(lambda m: "<twelve-digits>" if len(m.group(0)) == 12 else m.group(0), text)



# --- one CLI process -------------------------------------------------------------------------
class Proc:
    """The CLI started once: every line it writes is kept with its time; stdin stays open."""

    def __init__(self, case, name, argv, env, cwd):
        self.case, self.name = case, name
        self.cond = threading.Condition()
        self.frames = []  # (fixture microseconds, text, parsed or None)
        self.err = []
        self.eof = False
        self.exit = None
        self.p = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  env=env, cwd=cwd, start_new_session=True)
        self.pid = self.p.pid
        case.event(f"{name} started pid {self.pid}")
        threading.Thread(target=self._out, daemon=True).start()
        threading.Thread(target=self._err, daemon=True).start()

    def _out(self):
        for raw in self.p.stdout:
            line = raw.decode("utf-8", "replace").rstrip("\n")
            try:
                v = json.loads(line)
            except ValueError:
                v = None
            with self.cond:
                self.frames.append((self.case.fixture.us(), line, v if isinstance(v, dict) else None))
                self.cond.notify_all()
        with self.cond:
            self.eof = True
            self.cond.notify_all()

    def _err(self):
        for raw in self.p.stderr:
            with self.cond:
                self.err.append((self.case.ms(), raw.decode("utf-8", "replace").rstrip("\n")))

    def alive(self):
        return self.p.poll() is None

    def write(self, obj):
        line = json.dumps(obj)
        self.case.sent.append({"t_ms": self.case.ms(), "proc": self.name, "line": line})
        try:
            self.p.stdin.write(line.encode() + b"\n")
            self.p.stdin.flush()
            return True
        except (OSError, ValueError):
            self.case.event(f"{self.name}: the write met a closed pipe")
            return False

    def wait(self, since, pred, limit):
        """The index of the first frame from `since` that `pred` holds of; None at the limit
        (bounded by the run's deadline: a cut wait marks the case), or when the output ended."""
        limit = self.case.bound(limit)
        end = time.monotonic() + limit
        with self.cond:
            while True:
                for i in range(since, len(self.frames)):
                    v = self.frames[i][2]
                    if v is not None and pred(v):
                        return i
                since = len(self.frames)
                left = end - time.monotonic()
                if self.eof or left <= 0:
                    if left <= 0:
                        self.case.waited_out()
                    return None
                self.cond.wait(min(left, 0.5))

    def ended(self):
        """After the output ended: exited (its code), or its output closed while it still runs.
        The end of the output alone proves no exit."""
        try:
            self.p.wait(self.case.bound(2))
            return "exited"
        except subprocess.TimeoutExpired:
            self.case.waited_out()
            return "cut-by-deadline" if self.case.cut else "output-closed"

    def control(self, subtype, **params):
        """Only a reply to this request counts. Keep refusals and the absence of a reply distinct."""
        rid = f"wr-{self.name}-{len(self.case.sent) + 1}"
        since = len(self.frames)
        start = self.case.fixture.mark()
        if not self.write({"type": "control_request", "request_id": rid, "request": {"subtype": subtype, **params}}):
            return {"outcome": "unwritten", "requests": []}
        i = self.wait(since, lambda v: v.get("type") == "control_response"
                      and (v.get("response") or {}).get("request_id") == rid, self.case.drv.a.init_s)
        end = self.frames[i][0] if i is not None else self.case.fixture.us()
        return {"outcome": "reply" if i is not None else self.ended() if self.eof else "timeout",
                "response": self.frames[i][2]["response"] if i is not None else None,
                "requests": [self.case.req(e) for e in self.case.fixture.entries(start) if e["t_us"] <= end]}

    def initialize(self):
        ok = (self.control("initialize").get("response") or {}).get("subtype") == "success"
        self.case.event(f"{self.name} initialize: {'success' if ok else 'no success answer'}")
        return ok

    def turn(self, mark):
        """One prompt and what came of it. Its own result is the first `result` after the
        `command_lifecycle` `started` that names its UUID (as the adapter reads a turn, sidecar.md
        5B.1); a result before that start is another's (kept as stray, its raw frame too). A result
        that no started turn owns (no start of this prompt's comes within 5 s of it) never ends the
        turn as a failure or an OK: the outcome is `inconclusive-unowned`, its raw frame kept.
        The turn's requests are the fixture's between the prompt's send and its own result, each
        marked before or after the start frame was read (the CLI's order of its start line and its
        request is not known: the send, not the start, bounds them below; nothing of another turn
        falls in that window, the one before having ended and the next not sent)."""
        u = str(uuid.uuid4())
        since = len(self.frames)
        fix_since = self.case.fixture.mark()
        sent_us = self.case.fixture.us()
        limit = self.case.drv.a.turn_s
        end = time.monotonic() + limit
        wrote = self.write({"type": "user", "uuid": u, "session_id": "", "parent_tool_use_id": None,
                            "message": {"role": "user", "content": f"{mark} Reply with the word OK."},
                            "priority": "later"})
        is_start = lambda v: v.get("type") == "command_lifecycle" and v.get("state") == "started" and v.get("command_uuid") == u  # noqa: E731
        is_result = lambda v: v.get("type") == "result"  # noqa: E731
        start = res = unmatched = None
        stray = []
        outcome = "unwritten"
        if wrote:
            at = since
            while True:
                i = self.wait(at, lambda v: is_start(v) or is_result(v), max(0.0, end - time.monotonic()))
                if i is None:
                    break
                if is_start(self.frames[i][2]):
                    start = i
                    break
                stray.append(i)
                at = i + 1
                # A result before the start: another turn's, or this prompt's failure with no
                # start of its own. A few seconds more for the start.
                j = self.wait(at, is_start, min(5.0, max(0.0, end - time.monotonic())))
                if j is not None:
                    start = j
                    break
                unmatched = i
                break
            if start is not None:
                res = self.wait(start + 1, is_result, max(0.0, end - time.monotonic()))
            if res is not None:
                outcome = "result"
            elif unmatched is not None:
                outcome = "inconclusive-unowned"
            elif self.case.cut:
                outcome = "cut-by-deadline"
            elif self.eof:
                outcome = self.ended()
            else:
                outcome = "timeout"
        last = res if res is not None else (unmatched if unmatched is not None else len(self.frames) - 1)
        span = [f[2] for f in self.frames[since:last + 1] if f[2] is not None]
        start_us = self.frames[start][0] if start is not None else None
        end_us = self.frames[res][0] if res is not None else None
        t = {"mark": mark, "uuid": u, "proc": self.name, "pid": self.pid, "sent_ms": self.case.ms(sent_us), "outcome": outcome,
             "started_ms": self.case.ms(start_us) if start_us is not None else None,
             "ended_ms": self.case.ms(end_us) if end_us is not None else None,
             "stray_results": [self.frames[i][2].get("subtype") for i in stray if i != unmatched],
             "stray_raw": [self.frames[i][1] for i in stray if i != unmatched]}
        fields = ("subtype", "is_error", "result", "errors", "api_error_status", "stop_reason")
        got = self.frames[res][2] if res is not None else {}
        t["result"] = {k: got.get(k) for k in fields if k in got}
        if unmatched is not None:
            u_got = self.frames[unmatched][2]
            t["unowned"] = {k: u_got.get(k) for k in fields if k in u_got} | {"raw": self.frames[unmatched][1]}
        owned = [v for _, _, v in self.frames[start:last + 1] if v and v.get("type") == "assistant"] if start is not None else []
        t["assistant_errors"] = [v["error"] for v in owned if v.get("error")]
        t["assistant_uuids"] = [v["uuid"] for v in owned if v.get("uuid") and not v.get("error")]
        t["assistant_texts"] = [b.get("text") for v in span if v.get("type") == "assistant"
                                for b in ((v.get("message") or {}).get("content") or []) if isinstance(b, dict) and b.get("type") == "text"]
        t["rate_limit_events"] = [v.get("rate_limit_info", v) for v in span if v.get("type") == "rate_limit_event"]
        t["retries"] = [v.get("rate_limit_type") for v in span if v.get("subtype") == "api_retry"]
        t["system"] = sorted({v.get("subtype") for v in span if v.get("type") == "system" and v.get("subtype")})
        # On the fixture's clock in microseconds: the fixture logs a request before it answers it,
        # and the CLI's result follows the answer, so a request of this turn is never after it.
        upto = end_us if end_us is not None else self.case.fixture.us()
        t["requests"] = []
        for e in self.case.fixture.entries(fix_since):
            if e["route"] != "connection-error" and sent_us <= e["t_us"] <= upto:
                q = self.case.req(e)
                q["after_start"] = start_us is not None and e["t_us"] >= start_us
                t["requests"].append(q)
        r = t["result"]
        t["ok"] = outcome == "result" and r.get("subtype") == "success" and not r.get("is_error") and "OK" in str(r.get("result") or "")
        # A terminal failure is seen, never inferred: its own result that is an error, or the
        # process's exit. A result no started turn owns is neither.
        t["failed"] = (outcome == "result" and not t["ok"]
                       and (r.get("is_error") is True or r.get("subtype") not in (None, "success"))) or outcome == "exited"
        self.case.event(f"{self.name} {mark}: {outcome}, ok={t['ok']}, failed={t['failed']}, alive={self.alive()}")
        return t

    def close(self):
        """Its input closed; its end waited for, then made (TERM, KILL) and recorded."""
        def remaining():
            return max(0.0, self.case.drv.deadline - time.monotonic())

        def grace(seconds):
            try:
                self.p.wait(self.case.bound(seconds))
            except subprocess.TimeoutExpired:
                self.case.waited_out()

        def close_input():
            try:
                self.p.stdin.close()
            except OSError:
                pass

        # After a cut go straight to KILL. Closing stdin or sending TERM with no grace
        # period would race the resulting exit against the next signal.
        how = "had exited by itself"
        if self.case.drv.left() > 0 and self.alive():
            how = "exited after its input closed"
            close_input()
            grace(CLOSE_S)
            if self.case.drv.left() > 0 and self.alive():
                how = "ended by TERM"
                os.killpg(self.pid, signal.SIGTERM)
                grace(5)
        if self.alive():
            self.case.waited_out()
            how = "ended by KILL"
            os.killpg(self.pid, signal.SIGKILL)
            try:
                self.p.wait(remaining())
            except subprocess.TimeoutExpired:
                how = "sent KILL, no exit seen"
                self.case.waited_out()
        if not self.p.stdin.closed:
            close_input()
        with self.cond:
            if not self.cond.wait_for(lambda: self.eof, min(5, remaining())):
                self.case.waited_out()
        self.exit = {"how": how, "code": self.p.returncode}
        self.case.event(f"{self.name} {how}, code {self.p.returncode}")
        # Anything it left behind in its group.
        try:
            os.killpg(self.pid, signal.SIGKILL)
        except OSError:
            pass


# --- one case --------------------------------------------------------------------------------
class Case:
    def __init__(self, drv, group, name):
        self.drv, self.group, self.name = drv, group, name
        self.fixture = drv.fixture
        self.start_us = self.fixture.us()
        self.wall0 = now_ms()
        self.fix0 = self.fixture.mark()
        self.cut = False
        self.sent, self.events, self.procs, self.creds = [], [], [], []
        self.root = os.path.join(drv.tmp, f"{group['id']}-{name}")
        os.makedirs(self.root, mode=0o700)
        d = lambda n: os.path.join(self.root, n)  # noqa: E731
        self.home, self.config, self.tmp, self.project = d("home"), d("config"), d("tmp"), d("project")
        self.xdg = {"XDG_CACHE_HOME": d("cache"), "XDG_CONFIG_HOME": d("xdgconfig"),
                    "XDG_DATA_HOME": d("data"), "XDG_STATE_HOME": d("state")}
        for p in [self.home, self.config, self.tmp, self.project, *self.xdg.values()]:
            os.makedirs(p, mode=0o700)
        self.session = str(uuid.uuid4())
        self.tokens = {}

    def ms(self, us=None):
        """Display elapsed milliseconds. Order events on the fixture's microsecond clock."""
        return ((self.fixture.us() if us is None else us) - self.start_us) // 1000

    def event(self, what):
        self.events.append({"t_ms": self.ms(), "what": what})

    def bound(self, limit):
        """A wait's limit, cut to what the run's deadline leaves (its reserve kept for the end)."""
        left = max(0.0, self.drv.left())
        if left < limit:
            self.event(f"a wait of {limit:.0f} s cut to {left:.0f} s by the deadline")
            return left
        return limit

    def waited_out(self):
        if self.drv.left() <= 0 and not self.cut:
            self.cut = True
            self.event("the deadline ended a wait: the case is incomplete")

    def sleep(self, secs):
        secs = self.bound(secs)
        time.sleep(secs)
        self.waited_out()

    def req(self, e):
        """A request of the fixture's log on the case's clock, as a case reads it."""
        return {"t_ms": self.ms(e["t_us"])} | {k: e.get(k) for k in (
            "t_us", "route", "status", "token", "refresh", "grant_type", "issued", "marks", "limit", "claim", "utilization") if k in e}

    def requests(self):
        """Every request of the case so far, from its start (a refresh before `initialize` too)."""
        return [self.req(e) for e in self.fixture.entries(self.fix0)]

    def token(self, label, refresh=False):
        """A made-up token of the shape the CLI stores (GUESSED from its strings), known by label."""
        v = f"sk-ant-{'ort' if refresh else 'oat'}01-madeup-{label}-{secrets.token_hex(12)}"
        self.tokens[label] = v
        self.fixture.name({v: label})
        self.drv.scrub.add(v, f"<token-{label}>")
        return v

    def write_creds(self, access, refresh, expires_ms, how="write"):
        """The candidate credentials file (the unit's method, step 3; not a documented contract),
        0600, written in place or renamed over the old path while the CLI runs."""
        body = {"claudeAiOauth": {"accessToken": self.tokens[access], "refreshToken": self.tokens[refresh],
                                  "expiresAt": expires_ms,
                                  "scopes": ["user:profile", "user:inference", "user:sessions:claude_code"],
                                  "subscriptionType": "pro", "rateLimitTier": "default_claude_ai"}}
        path = os.path.join(self.config, ".credentials.json")
        tmp = path + ".new" if how == "rename" else path
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as f:
            json.dump(body, f)
        if how == "rename":
            os.replace(tmp, path)
        self.event(f"credentials {how}: access {access}, refresh {refresh}, expires in {(expires_ms - now_ms()) // 1000} s")
        self.snapshot(f"after {how}")

    def snapshot(self, when):
        """The credentials file as the CLI left it: labels and expiry alone."""
        path = os.path.join(self.config, ".credentials.json")
        s = {"when": when, "t_ms": self.ms()}
        try:
            st = os.stat(path)
            s["mode"] = oct(st.st_mode & 0o777)
            with open(path) as f:
                o = json.load(f).get("claudeAiOauth") or {}
            back = {v: k for k, v in self.tokens.items()}
            s.update(access=back.get(o.get("accessToken"), "other" if o.get("accessToken") else "none"),
                     refresh=back.get(o.get("refreshToken"), "other" if o.get("refreshToken") else "none"),
                     expires_in_s=(o.get("expiresAt") - now_ms()) // 1000 if isinstance(o.get("expiresAt"), int) else None,
                     keys=sorted(o))
        except FileNotFoundError:
            s["file"] = "missing"
        except (OSError, ValueError) as e:
            s["file"] = f"unreadable: {type(e).__name__}"
        self.creds.append(s)
        return s

    def start(self, resume=False):
        g = self.group
        argv = [g["bin"], "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
                "--include-partial-messages", "--replay-user-messages", "--permission-prompt-tool", "stdio",
                "--permission-mode", "auto"]
        argv += ["--resume", self.session] if resume else ["--append-system-prompt", GUIDE, "--session-id", self.session]
        env = {"PATH": os.pathsep.join([os.path.dirname(g["bin"]), *self.drv.extra_path, "/usr/bin", "/bin"]),
               "HOME": self.home, "CLAUDE_CONFIG_DIR": self.config, "TMPDIR": self.tmp, "LANG": "C.UTF-8",
               "NODE_EXTRA_CA_CERTS": self.drv.ca, **self.xdg}
        if g["env"] == "quiet":
            env.update(QUIET)
        env.update(self.drv.extra_env)
        p = Proc(self, f"p{len(self.procs) + 1}", argv, env, self.project)
        self.procs.append(p)
        return p

    def watch(self, p, secs):
        """What came by itself in `secs`: frames and requests nobody asked for."""
        f0, r0 = len(p.frames), self.fixture.mark()
        self.sleep(secs)
        got = {"secs": secs, "frames": len(p.frames) - f0,
               "requests": [self.req(e) for e in self.fixture.entries(r0)], "alive": p.alive()}
        self.event(f"watched {secs} s: {got['frames']} frames, {len(got['requests'])} requests, alive={got['alive']}")
        return got

    def finish(self):
        for p in self.procs:
            if p.exit is None:
                p.close()
        self.snapshot("at the end")


def find(reqs, route, status, token=None, mark=None, refresh=None, after=-1):
    """The index of the first request from `after`+1 that matches; None if none."""
    for i, r in enumerate(reqs):
        if i <= after or r.get("route") != route or r.get("status") != status:
            continue
        if token is not None and r.get("token") != token:
            continue
        if refresh is not None and r.get("refresh") != refresh:
            continue
        if mark is not None and not (r.get("marks") or {}).get(mark):
            continue
        return i
    return None


def unmet(*checks):
    """The words of each check that does not hold."""
    return [why for ok, why in checks if not ok]


# --- the controls: each passes on positive evidence, in order, alone ----------------------------
def control_valid(c):
    c.token("A"), c.token("R", True)
    c.fixture.set(access={c.tokens["A"]: "ok"}, refresh={}, limit=None)
    c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
    p = c.start()
    init = p.initialize()
    t1 = p.turn("MARK-1")
    miss = unmet((init, "initialize did not succeed"), (t1["ok"], f"MARK-1's own result is not OK ({t1['outcome']})"),
                 (find(t1["requests"], "messages", 200, "A", "MARK-1") is not None, "no Messages 200 with A carrying MARK-1"))
    return {"turns": [t1], "passed": not miss,
            "why": "a valid made-up login: OK, with A on Messages" if not miss else "; ".join(miss)}


def control_refresh(c):
    for lab in ("A", "B"):
        c.token(lab)
    for lab in ("R", "R2"):
        c.token(lab, True)
    c.fixture.set(access={c.tokens["B"]: "ok"}, refresh={c.tokens["R"]: ("ok", c.tokens["B"], c.tokens["R2"], 21600)}, limit=None)
    c.write_creds("A", "R", now_ms() - HOUR_MS)
    p = c.start()
    init = p.initialize()
    t1 = p.turn("MARK-1")
    rot = c.snapshot("after the refresh")
    t2 = p.turn("MARK-2")
    # The refresh from the whole case (one the CLI makes at its start, before initialize, counts);
    # each Messages request within its own turn (after its send, by its own result), after it.
    reqs = c.requests()
    ref = next((r for r in reqs if r.get("route") == "token" and r.get("refresh") == "R"
                and r.get("status") == 200 and r.get("issued") == "B"), None)
    m1 = find(t1["requests"], "messages", 200, "B", "MARK-1")
    m2 = find(t2["requests"], "messages", 200, "B", "MARK-2")
    miss = unmet((init, "initialize did not succeed"), (ref is not None, "no refresh of R that issued B"),
                 (m1 is not None, "no Messages 200 with B carrying MARK-1 within MARK-1's turn"),
                 (ref is None or m1 is None or ref["t_us"] < t1["requests"][m1]["t_us"], "the refresh came after MARK-1's Messages 200"),
                 (t1["ok"], f"MARK-1's own result is not OK ({t1['outcome']})"),
                 (m2 is not None, "no Messages 200 with B carrying MARK-2 within MARK-2's turn"),
                 (t2["ok"], f"MARK-2's own result is not OK ({t2['outcome']})"))
    return {"turns": [t1, t2], "passed": not miss, "rotated_file": rot.get("access") == "B",
            "why": "an expired login refreshed (R to B), then OK with B, twice" if not miss else "; ".join(miss)}


def control_no_login(c):
    c.fixture.set(access={}, refresh={}, limit=None)
    c.snapshot("before (no file)")
    p = c.start()
    init = p.initialize()
    t1 = p.turn("MARK-1")
    miss = unmet((init, "initialize did not succeed"),
                 (t1["failed"], f"no terminal failure of MARK-1 seen ({t1['outcome']})"),
                 (find(c.requests(), "messages", 200) is None, "a Messages 200 without a login: the fixture answers anyone"))
    return {"turns": [t1], "passed": not miss, "why": "no login: a failure seen, no OK" if not miss else "; ".join(miss)}


# --- the cases: each says `inconclusive` when what it rests on was not seen --------------------
def refresh_refused_before(c):
    c.token("A"), c.token("R", True)
    c.fixture.set(access={}, refresh={c.tokens["R"]: "refuse"}, limit=None)
    c.write_creds("A", "R", now_ms() - HOUR_MS)
    p = c.start()
    init = p.initialize()
    t1 = p.turn("MARK-1")
    miss = unmet((init, "initialize did not succeed"),
                 (find(c.requests(), "token", 400, refresh="R") is not None, "no refused refresh of R seen"),
                 (t1["failed"], f"no terminal failure of MARK-1 ({t1['outcome']})"))
    return {"turns": [t1], "failed_turn": t1, "alive_after_failure": alive_after(c, p), "inconclusive": miss}


def api401_then_refused(c):
    c.token("A"), c.token("R", True)
    c.fixture.set(access={c.tokens["A"]: "401"}, refresh={c.tokens["R"]: "refuse"}, limit=None)
    c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
    p = c.start()
    init = p.initialize()
    t1 = p.turn("MARK-1")
    reqs = t1["requests"]
    m = find(reqs, "messages", 401, "A", "MARK-1")
    miss = unmet((init, "initialize did not succeed"), (m is not None, "no Messages 401 with A carrying MARK-1"),
                 (find(reqs, "token", 400, refresh="R", after=-1 if m is None else m) is not None, "no refused refresh of R after the 401"),
                 (t1["failed"], f"no terminal failure of MARK-1 ({t1['outcome']})"))
    return {"turns": [t1], "failed_turn": t1, "alive_after_failure": alive_after(c, p), "inconclusive": miss}


def running_start(c, first=None):
    """Refuse A and its refresh on MARK-2. Normally MARK-1 succeeds in the same process.
    For a first-turn refusal, omit MARK-1 (fresh) or answer it in a previous process (resume)."""
    for lab in ("A", "C"):
        c.token(lab)
    for lab in ("R", "R3"):
        c.token(lab, True)
    c.fixture.set(access={c.tokens["A"]: "ok"}, refresh={c.tokens["R"]: "refuse"}, limit=None)
    c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
    t1, miss = None, []
    if first != "fresh":
        p = c.start()
        init = p.initialize()
        t1 = p.turn("MARK-1")
        miss = unmet((init, "initialize did not succeed"), (t1["ok"], f"MARK-1's own result is not OK ({t1['outcome']})"),
                     (find(t1["requests"], "messages", 200, "A", "MARK-1") is not None, "no Messages 200 with A carrying MARK-1"))
        if first == "resume":
            p.close()
            if p.alive():
                miss.append("seed process still alive")
    c.fixture.set(access={c.tokens["A"]: "401"})
    c.event("the fixture now refuses A (401) and R (invalid_grant)")
    if first:
        p = c.start(resume=first == "resume")
        if not p.initialize():
            miss.append(f"{first} initialize did not succeed")
    t2 = p.turn("MARK-2")
    r2 = t2["requests"]
    m = find(r2, "messages", 401, "A", "MARK-2")
    miss += unmet((m is not None, "no Messages 401 with A carrying MARK-2"),
                  (find(r2, "token", 400, refresh="R", after=-1 if m is None else m) is not None, "no refused refresh of R after that 401"),
                  (t2["failed"], f"no terminal failure of MARK-2 ({t2['outcome']})"))
    if first == "resume" and m is not None and r2[m]["marks"].get("MARK-1") != 1:
        miss.append("resumed request lost or duplicated MARK-1")
    return p, t1, t2, miss


def running_refused(c):
    p, t1, t2, miss = running_start(c)
    return {"turns": [t1, t2], "failed_turn": t2, "alive_after_failure": alive_after(c, p), "inconclusive": miss}


def the_return(c):
    """The login back: C (and R3) renamed over the old file; the fixture accepts C alone."""
    c.fixture.set(access={c.tokens["A"]: "401", c.tokens["C"]: "ok"}, refresh={c.tokens["R"]: "refuse"})
    c.write_creds("C", "R3", now_ms() + 6 * HOUR_MS, how="rename")


def third(t3, token):
    """Turn 3 read alone: OK with `token` carrying MARK-3, a failure, or neither."""
    if t3["ok"] and find(t3["requests"], "messages", 200, token, "MARK-3") is not None:
        return "ok"
    return "failed" if t3["failed"] else "neither"


def return_in_place(c):
    p, t1, t2, miss = running_start(c)
    alive = alive_after(c, p)
    out = {"turns": [t1, t2], "failed_turn": t2, "alive_after_failure": alive, "inconclusive": miss}
    if miss:
        out["next"] = "inconclusive"
        return out
    if not alive:
        out["next"] = "not: the process had ended"
        return out
    the_return(c)
    out["watch"] = c.watch(p, c.drv.a.watch_s)
    t3 = p.turn("MARK-3")
    out["turns"].append(t3)
    got = third(t3, "C")
    if got == "ok" and t3["pid"] == t1["pid"] and t3["outcome"] == "result":
        out["next"] = "in place"
    elif got == "failed":
        out["next"] = "not in place"
    else:
        out["next"] = "inconclusive"
        out["inconclusive"] = [f"turn 3: neither OK with C carrying MARK-3 nor a failure ({t3['outcome']})"]
    return out


def return_no_replace(c):
    p, t1, t2, miss = running_start(c)
    alive = alive_after(c, p)
    out = {"turns": [t1, t2], "failed_turn": t2, "alive_after_failure": alive, "inconclusive": miss}
    if miss:
        out["next"] = "inconclusive"
        return out
    if not alive:
        out["next"] = "not: the process had ended"
        return out
    out["watch"] = c.watch(p, c.drv.a.watch_s)
    t3 = p.turn("MARK-3")
    out["turns"].append(t3)
    if t3["ok"]:
        out["next"] = "OK with no new login (the control failed)"
    elif t3["failed"] and find(t3["requests"], "messages", 200, mark="MARK-3") is None:
        out["next"] = "not (as expected: no new login)"
    else:
        out["next"] = "inconclusive"
        out["inconclusive"] = [f"turn 3: no failure seen ({t3['outcome']})"]
    return out


def return_resume(c):
    p, t1, t2, miss = running_start(c)
    out = {"turns": [t1, t2], "failed_turn": t2, "alive_after_failure": alive_after(c, p), "inconclusive": miss}
    if miss:
        out["next"] = "inconclusive"
        return out
    the_return(c)
    p.close()
    resumed_third(c, out)
    return out


def resumed_third(c, out):
    q = c.start(resume=True)
    init = q.initialize()
    t3 = q.turn("MARK-3")
    out["turns"].append(t3)
    out["resume_initialized"] = init
    # How often each earlier turn's mark stands in what the resumed process sent.
    out["marks_in_resumed_request"] = [r.get("marks") for r in t3["requests"] if r.get("route") == "messages"]
    got = third(t3, "C")
    if init and got == "ok":
        out["next"] = "after resume"
    elif init and got == "failed":
        out["next"] = "not after resume"
    else:
        out["next"] = "inconclusive"
        out["inconclusive"].append(f"the resumed process: initialize {'succeeded' if init else 'did not succeed'}, turn 3 {t3['outcome']}")
    return q


def copies(c, rewind=None):
    """Same failed text three times, distinct UUIDs. Count only in the next successful request."""
    p, first, failed, miss = running_start(c)
    out = {"turns": [first, failed], "failed_turn": failed, "rewinds": [], "inconclusive": miss}
    if miss:
        return out

    def undo(turn):
        flags = {"if_unanswered": True} if rewind == "conditional" else {}
        reply = p.control("rewind_conversation", target_message_uuid=turn["uuid"], **flags)
        out["rewinds"].append(reply)
        if reply["outcome"] != "reply" or not p.alive():
            miss.append(f"rewind: {reply['outcome']}, alive={p.alive()}")

    for attempt in range(3):
        if attempt:
            failed = p.turn("MARK-2")
            out["turns"].append(failed)
        if failed["result"].get("is_error") is not True or "authentication_failed" not in failed["assistant_errors"]:
            miss.append(f"attempt {attempt + 1} did not end in an authentication failure")
            return out
        if rewind:
            undo(failed)
            if miss:
                return out
    out["alive_after_failure"] = p.alive()
    the_return(c)
    restored = p.turn("MARK-3")
    out["turns"].append(restored)
    if third(restored, "C") != "ok":
        miss.append(f"no successful MARK-3 with C ({restored['outcome']})")
        return out
    reqs = restored["requests"]
    marks = reqs[find(reqs, "messages", 200, "C", "MARK-3")]["marks"]
    if marks.get("MARK-1") != 1 or marks.get("MARK-3") != 1:
        miss.append("the successful request lost or duplicated the history or recovery marker")
        return out
    out["copies"] = marks.get("MARK-2", 0)
    out["next"] = "in place"
    if rewind:
        if rewind == "conditional":
            undo(restored)  # The contrast: this UUID has an answer.
        if not miss:
            retry = p.turn("MARK-2")
            out["turns"].append(retry)
            index = find(retry["requests"], "messages", 200, "C", "MARK-2")
            if retry["ok"] and index is not None:
                marks = retry["requests"][index]["marks"]
                out["retry_copies"] = marks["MARK-2"]
                out["kept_answered"] = marks.get("MARK-3") == 1
            else:
                miss.append(f"no successful retry of MARK-2 ({retry['outcome']})")
    return out


def repeat_failed(c):
    return copies(c)


def rewind_failed(c):
    return copies(c, "conditional")


def rewind_plain(c):
    return copies(c, "plain")


def rewind_first(c, first):
    p, seed, failed, miss = running_start(c, first)
    out = {"turns": [seed, failed] if seed else [failed], "failed_turn": failed, "rewinds": [],
           "alive_after_failure": p.alive(), "inconclusive": miss, "next": "inconclusive"}
    if failed["result"].get("is_error") is not True or "authentication_failed" not in failed["assistant_errors"]:
        miss.append("MARK-2 did not end in an authentication failure")
    if miss:
        return out
    reply = p.control("rewind_conversation", target_message_uuid=failed["uuid"])
    out["rewinds"].append(reply)
    if reply["outcome"] != "reply" or not p.alive():
        miss.append(f"rewind: {reply['outcome']}, alive={p.alive()}")
        return out
    the_return(c)
    retry = p.turn("MARK-2")
    out["turns"].append(retry)
    index = find(retry["requests"], "messages", 200, "C")
    if not retry["ok"] or index is None or not retry["requests"][index]["marks"].get("MARK-2"):
        miss.append(f"no successful retry with C carrying MARK-2 ({retry['outcome']})")
        return out
    marks = retry["requests"][index]["marks"]
    out.update(retry_copies=marks["MARK-2"], next="in place")
    if seed:
        out["seed_copies"] = marks.get("MARK-1", 0)
    return out


def rewind_fresh(c):
    return rewind_first(c, "fresh")


def rewind_resume(c):
    return rewind_first(c, "resume")


def disk_marks(c, miss):
    """Raw user rows, including any no longer on the active branch. Never copy the text."""
    files = list((Path(c.config) / "projects").glob(f"*/{c.session}.jsonl"))
    if len(files) != 1:
        miss.append(f"found {len(files)} session transcripts")
        return None
    marks = []
    with files[0].open() as f:
        for line in f:
            row = json.loads(line)
            if row.get("type") == "user":
                marks.extend(fx.MARK.findall(json.dumps(row["message"]["content"])))
    if marks.count("MARK-1") != 1:
        miss.append("missing or repeated seed in the transcript")
    return marks


def rewind_restart(c):
    p, seed, failed, miss = running_start(c)
    out = {"turns": [seed, failed], "failed_turn": failed, "alive_after_failure": p.alive(),
           "inconclusive": miss, "next": "inconclusive"}
    if miss:
        return out
    reply = p.control("rewind_conversation", target_message_uuid=failed["uuid"])
    out["rewinds"] = [reply]
    response = reply.get("response") or {}
    body = response.get("response") or {}
    if response.get("subtype") != "success" or body.get("rewound") is not True \
            or body.get("removedUserMessageUuids") != [failed["uuid"]]:
        miss.append(f"no confirmed rewind of MARK-2 ({reply['outcome']})")
        return out
    p.close()
    # Both versions exited 1 on EOF after the failed turn, even though
    # the rewind succeeded. A forced end proves nothing about persistence.
    if p.exit["how"] != "exited after its input closed" or p.exit["code"] not in (0, 1):
        miss.append(f"unexpected first exit: {p.exit}")
        return out
    out["disk_before"] = disk_marks(c, miss)
    the_return(c)
    q = resumed_third(c, out)
    if out["next"] == "after resume":
        reqs = out["turns"][-1]["requests"]
        marks = reqs[find(reqs, "messages", 200, "C", "MARK-3")]["marks"]
        if marks.get("MARK-1") == marks.get("MARK-3") == 1:
            out["copies"] = marks.get("MARK-2", 0)
        else:
            miss.append("missing or repeated seed or new prompt after resume")
    q.close()
    if q.exit["how"] != "exited after its input closed" or q.exit["code"] != 0:
        miss.append(f"unexpected resumed exit: {q.exit}")
    out["disk_after"] = disk_marks(c, miss)
    return out


def usage_read(c):
    """No prompt, even for the initial refusal. A cached answer need not reflect the fixture."""
    for label in ("A", "C"):
        c.token(label)
    for label in ("R", "R3"):
        c.token(label, True)
    c.fixture.set(access={c.tokens["A"]: "401"}, refresh={c.tokens["R"]: "refuse"}, limit=None, usage=100)
    try:
        c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
        p = c.start()
        out = {"turns": [], "reads": {}, "inconclusive": unmet((p.initialize(), "initialize failed"))}
        for stage in ("expired", "at limit", "available"):
            if out["inconclusive"]:
                break
            if stage == "at limit":
                the_return(c)
            elif stage == "available":
                c.fixture.set(usage=12)
            read = p.control("get_usage")
            out["reads"][stage] = read
            if read["outcome"] != "reply":
                out["inconclusive"].append(f"{stage}: {read['outcome']}")
        return out
    finally:
        c.fixture.set(usage=None)


def limit_case(c, kind, claim="five_hour"):
    """A limit on every Messages request. `plain`: until turn 1's end (no reset is said). `unified`:
    until the reset its headers name, on the fixture's own clock (the fixture lifts it then)."""
    c.token("A"), c.token("R", True)
    c.fixture.set(access={c.tokens["A"]: "ok"}, refresh={}, limit=None)
    c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
    p = c.start()
    init = p.initialize()
    reset = int(time.time()) + c.drv.a.reset_s
    c.fixture.set(limit=("plain",) if kind == "plain" else ("unified", reset, claim))
    t1 = p.turn("MARK-1")
    r1 = t1["requests"]
    out = {"failed_turn": t1, "turns": [t1], "limited_requests": sum(1 for r in r1 if r.get("status") == 429),
           "inconclusive": unmet((init, "initialize did not succeed"),
                                 (find(r1, "messages", 429, "A", "MARK-1") is not None, "no 429 carrying MARK-1"))}
    if out["inconclusive"]:
        out["next"] = "inconclusive"
        return out
    if claim != "five_hour":
        # Measure the initial turn only. No second prompt or sleep standing for a reset.
        out["claim"] = claim
        out["alive_after_failure"] = p.alive()
        if not t1["result"]:
            out["inconclusive"].append(f"no terminal result ({t1['outcome']})")
        return out
    if kind == "unified" and t1["ok"]:
        # The CLI asked again by itself: a 200 comes only after the reset (the fixture lifts the
        # limit then), and it must be seen.
        after = find(r1, "messages", 200, "A", "MARK-1")
        if after is None:
            out["next"] = "inconclusive"
            out["inconclusive"] = ["turn 1 OK with no Messages 200 by A carrying MARK-1"]
            return out
        out["next"] = "by itself after the reset (no new message)"
        out["alive_after_failure"] = p.alive()
        out["recovered_at_ms"] = r1[after]["t_ms"]
        return out
    if not t1["failed"]:
        out["next"] = "inconclusive"
        out["inconclusive"] = [f"turn 1: neither OK nor a failure ({t1['outcome']})"]
        return out
    out["alive_after_failure"] = alive_after(c, p)
    if kind == "unified":
        wait = reset + 1 - time.time()
        if wait > 0:
            c.event(f"waiting {wait:.0f} s for the scripted reset")
            c.sleep(wait)
    else:
        c.fixture.set(limit=None)
        c.event("the fixture no longer limits")
    if not p.alive():
        out["next"] = "not: the process had ended"
        return out
    t2 = p.turn("MARK-2")
    out["turns"].append(t2)
    if t2["ok"] and find(t2["requests"], "messages", 200, "A", "MARK-2") is not None:
        out["next"] = "in place (a new message after the limit)"
    elif t2["failed"]:
        out["next"] = "not in place"
    else:
        out["next"] = "inconclusive"
        out["inconclusive"] = [f"turn 2: neither OK nor a failure ({t2['outcome']})"]
    return out


def limit_429_plain(c):
    return limit_case(c, "plain")


def limit_429_unified(c):
    return limit_case(c, "unified")


def limit_seven_day(c):
    return limit_case(c, "unified", "seven_day")


def limit_xyz_week(c):
    return limit_case(c, "unified", "xyz_week")


def alive_after(c, p):
    """Alive a moment after its failed turn's result."""
    c.sleep(2)
    return p.alive()


FUNCS = {f.__name__: f for f in (control_valid, control_refresh, control_no_login, refresh_refused_before,
                                  api401_then_refused, running_refused, return_in_place, return_no_replace,
                                  return_resume, limit_429_plain, limit_429_unified, repeat_failed, rewind_failed,
                                  rewind_plain, rewind_fresh, rewind_resume, rewind_restart, usage_read, limit_seven_day, limit_xyz_week)}


# --- the driver ------------------------------------------------------------------------------
class Driver:
    def __init__(self, a):
        self.a = a
        self.scrub = Scrub()
        self.out = os.path.abspath(a.out)
        self.tmp = os.path.abspath(a.tmp)
        self.ca = os.path.abspath(a.ca)
        self.extra_env = dict(kv.split("=", 1) for kv in a.extra_env)
        self.extra_path = [p for p in a.extra_path if p]
        for p in (self.tmp, os.path.realpath(self.tmp)):
            self.scrub.add(p, "<run>")
        # Root already has the FQDN for the scan. Looking it up again can block before the probe.
        for h in {socket.gethostname(), os.environ.get("SIGNIN_HOST_FQDN")}:
            if h and h not in ("localhost",):
                self.scrub.add(h, "<host>")
        self.report = os.path.join(self.out, TOP)
        os.makedirs(self.report)
        self.fixture = fx.Fixture(a.listen, a.cert, a.key).start()
        self.deadline = time.monotonic() + a.deadline_s
        self.cases = [x for x in a.cases.split(",") if x] if a.cases else CASES
        for x in self.cases:
            if x not in CASES:
                sys.exit(f"signin: no case {x}")

    def left(self):
        """Seconds a wait may still take: to the deadline, less the reserve for the end (closing
        the case's processes, writing the report, packing)."""
        return self.deadline - time.monotonic() - self.a.reserve_s

    def say(self, line):
        print("signin: " + self.scrub(line), flush=True)

    def write(self, rel, text):
        path = os.path.join(self.report, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(self.scrub(text))

    def probe(self):
        host, port = self.a.connect.rsplit(":", 1)
        ctx = ssl.create_default_context(cafile=self.ca)
        res = {}
        for name in (fx.SIGNIN, fx.API):
            try:
                if self.a.hosts_check:
                    addrs = {i[4][0] for i in socket.getaddrinfo(name, 443, proto=socket.IPPROTO_TCP)}
                    if addrs != {"127.0.0.1"}:
                        raise RuntimeError(f"resolves to {sorted(addrs)}, not 127.0.0.1 alone")
                with socket.create_connection((host, int(port)), timeout=10) as s:
                    with ctx.wrap_socket(s, server_hostname=name) as t:
                        t.sendall(f"GET {fx.PROBE} HTTP/1.1\r\nHost: {name}\r\nConnection: close\r\n\r\n".encode())
                        data = b""
                        while chunk := t.recv(4096):
                            data += chunk
                body = data.split(b"\r\n\r\n", 1)[1]
                if json.loads(body).get("fixture") != name:
                    raise RuntimeError("another answer than the fixture's")
                res[name] = "ok"
            except Exception as e:  # noqa: BLE001 (every failure is the probe's)
                res[name] = f"failed: {type(e).__name__}: {e}"
        return res

    def run_case(self, group, name):
        c = Case(self, group, name)
        self.say(f"{group['id']} {name}: start")
        try:
            r = FUNCS[name](c)
        except Exception as e:  # noqa: BLE001 (a case's own failure is recorded, not raised)
            r = {"turns": [], "broken": f"{type(e).__name__}: {e}"}
        c.finish()
        r.update(case=name, group=group["id"], version=group["version"], env=group["env"], session=c.session,
                 duration_ms=c.ms(), started_wall_ms=c.wall0, cut_by_deadline=c.cut,
                 procs=[{"name": p.name, "pid": p.pid, "exit": p.exit} for p in c.procs],
                 credentials=c.creds, events=c.events)
        d = f"cases/{group['id']}/{name}"
        self.write(f"{d}/case.json", json.dumps(r, indent=1))
        self.write(f"{d}/stdin.jsonl", "".join(json.dumps(s) + "\n" for s in c.sent))
        self.write(f"{d}/stdout.jsonl", "".join(json.dumps({"t_us": t, "t_ms": c.ms(t), "proc": p.name, "pid": p.pid, "line": line}) + "\n"
                                                for p in c.procs for (t, line, _) in p.frames))
        self.write(f"{d}/stderr.txt", "".join(f"[{p.name} {t} ms] {line}\n" for p in c.procs for (t, line) in p.err))
        self.write(f"{d}/fixture.jsonl", "".join(json.dumps({"case_t_ms": c.ms(e["t_us"])} | e) + "\n"
                                                 for e in self.fixture.entries(c.fix0)))
        row = row_of(r)
        self.say(f"{group['id']} {name}: {row['class'][:80]}; alive after failure: {row['alive']}; next: {row['next']}")
        return r

    def main(self):
        a = self.a
        started = now_ms()
        probe = self.probe()
        groups = [{"id": f"{v}-{e}", "version": v, "bin": b, "env": e}
                  for (v, b) in (x.split("=", 1) for x in a.claude) for e in a.envs.split(",")]
        summary = {"started_wall_ms": started, "probe": probe, "groups": [], "unexpected_routes": 0,
                   "cases": [], "rows": [], "deadline_hit": False}
        if any(v != "ok" for v in probe.values()):
            self.say("the probe failed: " + json.dumps(probe))
            summary["cases"] = [{"case": "controls", "verdict": "STOPPED", "why": "the probe failed"}]
            code = 5
        else:
            for g in groups:
                ctl = []
                for name in CONTROLS:
                    if self.left() <= 0:
                        summary["deadline_hit"] = True
                        break
                    ctl.append(self.run_case(g, name))
                g["believed"] = len(ctl) == len(CONTROLS) and all(r.get("passed") for r in ctl)
                g["controls"] = {r["case"]: {"passed": bool(r.get("passed")), "why": r.get("why"), "broken": r.get("broken")} for r in ctl}
                self.say(f"{g['id']}: " + ("the fixture is believed" if g["believed"]
                                           else "the fixture is NOT believed: its cases do not run"))
                rows = list(ctl)
                if g["believed"]:
                    for name in self.cases:
                        if self.left() <= 0:
                            summary["deadline_hit"] = True
                            self.say(f"{g['id']}: the deadline came before {name}")
                            break
                        rows.append(self.run_case(g, name))
                summary["rows"] += [row_of(r) for r in rows]
                summary["groups"].append({k: v for k, v in g.items() if k != "bin"})
            if any(r.get("cut") for r in summary["rows"]):
                summary["deadline_hit"] = True
            believed = [g.get("believed", False) for g in groups]
            verdict = "PASS" if all(believed) else ("FAIL" if any(believed) else "STOPPED")
            summary["cases"] = [{"case": "controls", "verdict": verdict,
                                 "why": "groups believed: " + ", ".join(f"{g['id']}={g.get('believed', False)}" for g in groups)}]
            code = exit_code(verdict, summary["rows"], summary["deadline_hit"])
        summary["incomplete"] = [f"{r['group']} {r['case']}" for r in summary["rows"] if r.get("broken") or r.get("cut")]
        summary["unexpected_routes"] = self.fixture.unexpected
        summary["unexpected"] = sorted({f"{e.get('host')} {e.get('method')} {e.get('path')}"
                                        for e in self.fixture.entries() if e.get("route") == "unexpected"})
        summary["ended_wall_ms"] = now_ms()
        self.write("summary.json", json.dumps(summary, indent=1))
        self.write("summary.md", table(summary))
        self.write("fixture-all.jsonl", "".join(json.dumps(e) + "\n" for e in self.fixture.entries()))
        self.fixture.stop()
        name = f"{TOP}-{a.run_id}.tar.gz"
        with tarfile.open(os.path.join(self.out, name), "w:gz") as t:
            t.add(self.report, arcname=TOP)
        self.say(f"report {name}; exit {code}")
        return code


def exit_code(verdict, rows, deadline_hit):
    """0 every group believed and every case complete; 3 no group believed; 2 a case broken or
    cut, or the deadline before a case (incomplete); else 1 (a group not believed)."""
    if verdict == "STOPPED":
        return 3
    if deadline_hit or any(r.get("broken") or r.get("cut") for r in rows):
        return 2
    return 0 if verdict == "PASS" else 1


def observation(r):
    """Short comparisons for the report. Keep the complete controls and turns in each case."""
    miss = r.get("inconclusive") or []
    note = "; ".join(miss) or r.get("broken") or "—"
    group, name = r["group"], r["case"]

    def answer(call):
        reply = call.get("response")
        if not reply:
            return call["outcome"]
        body = json.dumps(reply.get("error", reply.get("response")), ensure_ascii=False)
        return f"{reply.get('subtype')} {body[:240]}" + ("…" if len(body) > 240 else "")

    if name in ("repeat_failed", "rewind_failed", "rewind_plain"):
        rewinds = [answer(call) for call in r.get("rewinds", [])]
        kept = {True: "yes", False: "no", None: "—"}[r.get("kept_answered")]
        return [[group, name, r.get("copies", "?"), r.get("retry_copies", "—"), kept, " / ".join(rewinds[:3]) or "—",
                 rewinds[3] if len(rewinds) > 3 else "—", r.get("next", "?"), note]]
    if name in ("rewind_fresh", "rewind_resume"):
        call = next(iter(r.get("rewinds", [])), {})
        reply = call.get("response") or {}
        body = reply.get("response") or {}
        preceding = body.get("precedingAssistantUuid", "missing")
        removed = body.get("removedUserMessageUuids")
        seed = r["turns"][0]["assistant_uuids"] if name == "rewind_resume" and r.get("turns") else []
        return [[group, name, "null" if preceding is None else preceding,
                 ", ".join(removed) or "[]" if isinstance(removed, list) else "missing",
                 json.dumps(body["rewound"]) if "rewound" in body else "missing",
                 r.get("retry_copies", "?"), r.get("seed_copies", "?" if name == "rewind_resume" else "—"),
                 ", ".join(seed) or "—", reply.get("subtype", call.get("outcome", "—")), note]]
    if name == "rewind_restart":
        return [[group, name, r.get("copies", "?"), ", ".join(r.get("disk_before") or ["?"]),
                 ", ".join(r.get("disk_after") or ["?"]), r.get("next", "?"), note]]
    if name == "usage_read":
        result = []
        for stage, read in r.get("reads", {}).items():
            seen = [f"{q['token']} {q['status']} {q.get('utilization', '')}" for q in read["requests"] if q["route"] == "usage"]
            result.append([group, stage, ", ".join(seen) or "no usage request", answer(read), note])
        return result or [[group, "—", "—", "—", note]]
    if name in ("limit_seven_day", "limit_xyz_week"):
        t = r.get("failed_turn") or {}
        types = [e.get("rateLimitType") or "unnamed" for e in t.get("rate_limit_events", []) if e.get("status") == "rejected"]
        elapsed = t["ended_ms"] - t["sent_ms"] if t.get("ended_ms") is not None else "?"
        return [[group, r.get("claim", name[6:]), ", ".join(types) or "—", r.get("limited_requests", "?"),
                 t.get("retries", []), elapsed, t.get("result", {}).get("is_error", "?"), note]]
    return []


def row_of(r):
    """One line of the short table: the case -> the error class and its exact words -> alive ->
    the next message."""
    ft = r.get("failed_turn") or {}
    res = ft.get("result") or {}
    if r.get("broken"):
        cls, words = "broken: " + r["broken"], ""
    elif r["case"].startswith("control_"):
        cls, words = ("passed" if r.get("passed") else "FAILED"), r.get("why", "")
    elif not ft:
        cls, words = "no turn", ""
    else:
        parts = []
        if r.get("inconclusive"):
            parts.append("INCONCLUSIVE (" + "; ".join(r["inconclusive"]) + ")")
        if ft.get("assistant_errors"):
            parts.append("assistant.error=" + ",".join(map(str, ft["assistant_errors"])))
        if ft.get("outcome") == "result":
            parts.append(f"result {res.get('subtype')} is_error={res.get('is_error')}")
            if res.get("api_error_status") is not None:
                parts.append(f"api_error_status={res.get('api_error_status')}")
        elif ft.get("outcome") == "inconclusive-unowned":
            un = ft.get("unowned") or {}
            parts.append(f"INCONCLUSIVE: a result no started turn owns ({un.get('subtype')} is_error={un.get('is_error')})")
            res = un
        else:
            parts.append(ft.get("outcome", ""))
        if ft.get("rate_limit_events"):
            parts.append(f"rate_limit_event x{len(ft['rate_limit_events'])}")
        if ft.get("ok"):
            parts.append("(the turn was OK)")
        cls = "; ".join(parts)
        words = str(res.get("result") if res.get("result") is not None else " | ".join(map(str, ft.get("assistant_texts") or [])))
    alive = r.get("alive_after_failure")
    return {"group": r["group"], "case": r["case"], "class": cls, "words": words,
            "alive": "n/a" if alive is None else ("yes" if alive else "no"), "next": r.get("next", "n/a"),
            "broken": bool(r.get("broken")), "cut": bool(r.get("cut_by_deadline")), "observation": observation(r)}


def table(s):
    out = ["# signin measurement", "",
           f"Probe: {json.dumps(s['probe'])}. Unexpected routes: {s['unexpected_routes']} "
           f"({'; '.join(s.get('unexpected') or []) or 'none'}). Deadline hit: {s['deadline_hit']}. "
           f"Incomplete: {', '.join(s.get('incomplete') or []) or 'none'}.", "",
           "| group | case | error class | exact words | process alive | next message works |",
           "|---|---|---|---|---|---|"]
    for r in s["rows"]:
        words = r["words"].replace("|", "\\|").replace("\n", " ")
        flag = " (CUT by the deadline)" if r.get("cut") else ""
        out.append(f"| {r['group']} | {r['case']} | {r['class']}{flag} | {words[:400]} | {r['alive']} | {r['next']} |")
    def compare(title, names, columns, caveat):
        rows = [row for r in s["rows"] if r["case"] in names for row in r["observation"]]
        if rows:
            out.extend(["", "## " + title, "", caveat, "", "| " + columns + " |", "|---" * len(rows[0]) + "|"])
            for row in rows:
                out.append("| " + " | ".join(str(x).replace("|", "\\|").replace("\n", " ") for x in row) + " |")

    copy_cols = "group | case | failed copies in MARK-3 | copies on retry | kept MARK-3 | failed rewinds | answered rewind | recovery | missing evidence"
    compare("M1. Three failures", ["repeat_failed"], copy_cols,
            "Counts in the first successful MARK-3 request after replacement. The refusal is scripted. No model ran.")
    compare("M2. Conditional and plain rewind", ["rewind_failed", "rewind_plain"], copy_cols,
            "Same process and markers. Zero means no old copy before resending. Check replies and exits in case.json.")
    compare("First-turn plain rewind", ["rewind_fresh", "rewind_resume"],
            "group | case | precedingAssistantUuid | removedUserMessageUuids | rewound | MARK-2 copies | MARK-1 copies | seed assistant UUIDs | reply | missing evidence",
            "Counts in the first successful retry request with C. Compare the full reply and target in case.json.")
    compare("Plain rewind before restart", ["rewind_restart"],
            "group | case | MARK-2 copies in MARK-3 | disk before resume | disk after resume | recovery | missing evidence",
            "First successful MARK-3 request with C. Disk lists all user markers after each exit, even on abandoned branches.")
    compare("M3. Usage without prompts", ["usage_read"],
            "group | step | usage requests (login, HTTP, %) | reply | missing evidence",
            "Guessed route and body. A cached reply or no request cannot establish current usage. Full replies in stdout.jsonl.")
    compare("Named limits", ["limit_seven_day", "limit_xyz_week"],
            "group | claim sent | rejected type | 429s | retry types | turn ms | error | missing evidence",
            "The fixture chose the claims and reset. This measures CLI handling only, not what a real service sends.")
    return "\n".join(out) + "\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--claude", action="append", required=True, help="VERSION=PATH")
    ap.add_argument("--out", required=True)
    ap.add_argument("--tmp", required=True)
    ap.add_argument("--ca", required=True)
    ap.add_argument("--cert", required=True)
    ap.add_argument("--key", required=True)
    ap.add_argument("--listen", type=int, required=True)
    ap.add_argument("--connect", required=True)
    ap.add_argument("--envs", default="product,quiet")
    ap.add_argument("--hosts-check", action="store_true")
    ap.add_argument("--extra-env", action="append", default=[])
    ap.add_argument("--extra-path", action="append", default=[])
    ap.add_argument("--run-id", default="local")
    # Every wait is bounded by it, less the reserve (the end: closing, the report, packing).
    ap.add_argument("--deadline-s", type=float, default=3000)
    ap.add_argument("--reserve-s", type=float, default=150)
    # A subset of CASES (a test's); the controls always run.
    ap.add_argument("--cases", default="")
    # After a failure and a replacement: how long to watch for a request nobody asked for.
    ap.add_argument("--watch-s", type=float, default=10)
    # The scripted subscription limit's reset, this many seconds after it is set.
    ap.add_argument("--reset-s", type=int, default=30)
    # How long `initialize` and a turn may take (shorter in a test).
    ap.add_argument("--init-s", type=float, default=30)
    ap.add_argument("--turn-s", type=float, default=180)
    a = ap.parse_args()
    if not re.fullmatch(r"[a-z0-9-]{1,40}", a.run_id):
        sys.exit("signin: --run-id: lower-case letters, digits and '-'")
    for e in a.envs.split(","):
        if e not in ("product", "quiet"):
            sys.exit(f"signin: no environment {e}")
    sys.exit(Driver(a).main())


if __name__ == "__main__":
    main()
