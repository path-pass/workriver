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
                    [--run-id ID] [--deadline-s S] [--extra-path DIR] [--cases A,B]
                    [--watch-s S] [--reset-s S]

--connect: where each name is reached (the machine: 127.0.0.1:443, which root redirects to the
fixture's port; a test: the fixture's own port). --hosts-check: each name must resolve to
127.0.0.1 alone (the machine's hosts file). --extra-env: a test's alone (the fake CLI's address).

What it does:
1. The probe: each name reached over TLS, its certificate checked against the CA, the fixture's
   answer seen. Failed: exit 5, nothing runs.
2. For each group (a CLI version x an environment: `product`, the product's environment;
   `quiet`, with the rig's three switches of tests/claude/home.rs), the three controls first: a
   valid made-up login gets OK; an expired one whose refresh succeeds gets OK (twice); no login
   gets no OK. A group whose controls do not all pass is not believed: none of its cases runs.
3. The cases of each believed group (CASES below), each in a fresh HOME and CLAUDE_CONFIG_DIR,
   with the product's command line (sidecar.md 5A.1 / 5B.1).
4. The report: OUT/accept-claude-signin/ (per case its stdin, every stdout frame, stderr, the
   fixture's log, timings, exits; summary.json; summary.md, the short table) and its archive
   OUT/accept-claude-signin-RUN.tar.gz. Every file is scrubbed before it is written (the
   made-up tokens by value, the run's paths, the host's names, the shapes root's scan refuses),
   so the archive passes scan.py; nothing else of a frame is changed.

Exit: 0 every group believed and every case ran; 1 a group not believed (FAIL); 3 no group
believed (STOPPED: the fixture is not believed); 2 the deadline came first; 5 the probe failed.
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

HERE = os.path.dirname(os.path.abspath(__file__))
# The fixture beside this file (root's folder on the machine); no bytecode left in the checkout.
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)
import signin_fixture as fx  # noqa: E402

TOP = "accept-claude-signin"
GUIDE = "Reply OK without tools."
# The rig's three switches (tests/claude/home.rs RIG): the `quiet` environment.
QUIET = {"DISABLE_AUTOUPDATER": "1", "DISABLE_TELEMETRY": "1", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}
INIT_S = 30
TURN_S = 180
CLOSE_S = 10
HOUR_MS = 3600 * 1000
CASES = ["refresh_refused_before", "api401_then_refused", "running_refused", "return_in_place",
         "return_no_replace", "return_resume", "limit_429_plain", "limit_429_unified"]
CONTROLS = ["control_valid", "control_refresh", "control_no_login"]


def now_ms():
    return int(time.time() * 1000)


# --- the scrub: what root's scan.py refuses never reaches a file ------------------------------
SHAPES = [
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
        self.frames = []  # (t_ms, text, parsed or None)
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
                self.frames.append((self.case.ms(), line, v))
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
        """The index of the first frame from `since` that `pred` holds of; None at the limit or
        when the output ended first."""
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
                    return None
                self.cond.wait(min(left, 0.5))

    def initialize(self):
        rid = f"wr-{self.name}-1"
        since = len(self.frames)
        self.write({"type": "control_request", "request_id": rid, "request": {"subtype": "initialize"}})
        i = self.wait(since, lambda v: v.get("type") == "control_response"
                      and (v.get("response") or {}).get("request_id") == rid, INIT_S)
        ok = i is not None and (self.frames[i][2].get("response") or {}).get("subtype") == "success"
        self.case.event(f"{self.name} initialize: {'success' if ok else 'no success answer'}")
        return ok

    def turn(self, mark):
        """One prompt; what came of it, up to its `result` (or the limit, or the end)."""
        u = str(uuid.uuid4())
        since = len(self.frames)
        fix_since = self.case.fixture.mark()
        sent = self.case.ms()
        wrote = self.write({"type": "user", "uuid": u, "session_id": "", "parent_tool_use_id": None,
                            "message": {"role": "user", "content": f"{mark} Reply with the word OK."},
                            "priority": "later"})
        i = self.wait(since, lambda v: v.get("type") == "result", TURN_S) if wrote else None
        end = len(self.frames) if i is None else i + 1
        span = [f[2] for f in self.frames[since:end] if f[2] is not None]
        t = {"mark": mark, "proc": self.name, "pid": self.pid, "sent_ms": sent,
             "ended_ms": self.frames[i][0] if i is not None else None,
             "outcome": "result" if i is not None else ("exited" if self.eof else ("unwritten" if not wrote else "timeout"))}
        res = self.frames[i][2] if i is not None else {}
        t["result"] = {k: res.get(k) for k in ("subtype", "is_error", "result", "errors", "api_error_status", "stop_reason") if k in res}
        t["assistant_errors"] = [v.get("error") for v in span if v.get("type") == "assistant" and v.get("error")]
        t["assistant_texts"] = [b.get("text") for v in span if v.get("type") == "assistant"
                                for b in ((v.get("message") or {}).get("content") or []) if isinstance(b, dict) and b.get("type") == "text"]
        t["rate_limit_events"] = [v.get("rate_limit_info", v) for v in span if v.get("type") == "rate_limit_event"]
        t["system"] = sorted({v.get("subtype") for v in span if v.get("type") == "system" and v.get("subtype")})
        t["requests"] = [{"t_ms": e["t_ms"] - self.case.offset} | {k: e.get(k) for k in ("route", "status", "token", "refresh", "grant_type", "issued", "marks", "limit") if k in e}
                         for e in self.case.fixture.entries(fix_since)]
        t["ok"] = (t["outcome"] == "result" and t["result"].get("subtype") == "success" and not t["result"].get("is_error")
                   and "OK" in str(t["result"].get("result") or ""))
        self.case.event(f"{self.name} {mark}: {t['outcome']}, ok={t['ok']}, alive={self.alive()}")
        return t

    def close(self):
        """Its input closed; its end waited for, then made (TERM, KILL) and recorded."""
        how = "had exited by itself" if self.p.poll() is not None else "exited after its input closed"
        try:
            self.p.stdin.close()
        except OSError:
            pass
        try:
            self.p.wait(CLOSE_S)
        except subprocess.TimeoutExpired:
            how = "ended by TERM"
            os.killpg(self.pid, signal.SIGTERM)
            try:
                self.p.wait(5)
            except subprocess.TimeoutExpired:
                how = "ended by KILL"
                os.killpg(self.pid, signal.SIGKILL)
                self.p.wait()
        with self.cond:
            self.cond.wait_for(lambda: self.eof, 5)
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
        self.t0 = time.monotonic()
        self.wall0 = now_ms()
        self.fix0 = self.fixture.mark()
        # The fixture's clock to the case's: a request's t_ms minus this is the case's time.
        self.offset = int((self.t0 - self.fixture.t0) * 1000)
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

    def ms(self):
        return int((time.monotonic() - self.t0) * 1000)

    def event(self, what):
        self.events.append({"t_ms": self.ms(), "what": what})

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
        time.sleep(secs)
        got = {"secs": secs, "frames": len(p.frames) - f0,
               "requests": [{k: e.get(k) for k in ("route", "status", "token")} for e in self.fixture.entries(r0)],
               "alive": p.alive()}
        self.event(f"watched {secs} s: {got['frames']} frames, {len(got['requests'])} requests, alive={got['alive']}")
        return got

    def finish(self):
        for p in self.procs:
            if p.exit is None:
                p.close()
        self.snapshot("at the end")


def saw(turn, route, status, token=None):
    return any(r.get("route") == route and r.get("status") == status and (token is None or r.get("token") == token)
               for r in turn["requests"])


# --- the controls ----------------------------------------------------------------------------
def control_valid(c):
    c.token("A"), c.token("R", True)
    c.fixture.set(access={c.tokens["A"]: "ok"}, refresh={}, limit=None)
    c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
    p = c.start()
    init = p.initialize()
    t1 = p.turn("MARK-1")
    passed = init and t1["ok"] and saw(t1, "messages", 200, "A")
    return {"turns": [t1], "passed": passed,
            "why": "a valid made-up login: OK, with A on Messages" if passed else "no OK with A"}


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
    refreshed = any(r.get("route") == "token" and r.get("refresh") == "R" and r.get("status") == 200 for r in t1["requests"])
    passed = init and t1["ok"] and t2["ok"] and refreshed and saw(t1, "messages", 200, "B")
    return {"turns": [t1, t2], "passed": passed, "rotated_file": rot.get("access") == "B",
            "why": "an expired login refreshed (R), then OK with B, twice" if passed else "no refresh-then-OK"}


def control_no_login(c):
    c.fixture.set(access={}, refresh={}, limit=None)
    c.snapshot("before (no file)")
    p = c.start()
    p.initialize()
    t1 = p.turn("MARK-1")
    passed = not t1["ok"] and not saw(t1, "messages", 200)
    return {"turns": [t1], "passed": passed,
            "why": "no login, no OK" if passed else "an OK without a login: the fixture answers anyone"}


# --- the cases -------------------------------------------------------------------------------
def refresh_refused_before(c):
    c.token("A"), c.token("R", True)
    c.fixture.set(access={}, refresh={c.tokens["R"]: "refuse"}, limit=None)
    c.write_creds("A", "R", now_ms() - HOUR_MS)
    p = c.start()
    p.initialize()
    t1 = p.turn("MARK-1")
    return {"turns": [t1], "failed_turn": t1, "alive_after_failure": alive_after(p)}


def api401_then_refused(c):
    c.token("A"), c.token("R", True)
    c.fixture.set(access={c.tokens["A"]: "401"}, refresh={c.tokens["R"]: "refuse"}, limit=None)
    c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
    p = c.start()
    p.initialize()
    t1 = p.turn("MARK-1")
    return {"turns": [t1], "failed_turn": t1, "alive_after_failure": alive_after(p)}


def running_start(c):
    """A conversation whose first turn is OK with A; then A is refused and so is its refresh."""
    for lab in ("A", "C"):
        c.token(lab)
    for lab in ("R", "R3"):
        c.token(lab, True)
    c.fixture.set(access={c.tokens["A"]: "ok"}, refresh={c.tokens["R"]: "refuse"}, limit=None)
    c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
    p = c.start()
    p.initialize()
    t1 = p.turn("MARK-1")
    c.fixture.set(access={c.tokens["A"]: "401"})
    c.event("the fixture now refuses A (401) and R (invalid_grant)")
    t2 = p.turn("MARK-2")
    return p, t1, t2


def running_refused(c):
    p, t1, t2 = running_start(c)
    return {"turns": [t1, t2], "first_ok": t1["ok"], "failed_turn": t2, "alive_after_failure": alive_after(p)}


def the_return(c):
    """The login back: C (and R3) renamed over the old file; the fixture accepts C alone."""
    c.fixture.set(access={c.tokens["A"]: "401", c.tokens["C"]: "ok"}, refresh={c.tokens["R"]: "refuse"})
    c.write_creds("C", "R3", now_ms() + 6 * HOUR_MS, how="rename")


def return_in_place(c):
    p, t1, t2 = running_start(c)
    alive = alive_after(p)
    out = {"first_ok": t1["ok"], "failed_turn": t2, "alive_after_failure": alive}
    if not p.alive():
        out.update(turns=[t1, t2], next="not: the process had ended")
        return out
    the_return(c)
    out["watch"] = c.watch(p, c.drv.a.watch_s)
    t3 = p.turn("MARK-3")
    out["turns"] = [t1, t2, t3]
    works = t3["ok"] and saw(t3, "messages", 200, "C") and t3["pid"] == t1["pid"]
    out["next"] = "in place" if works else "not in place"
    return out


def return_no_replace(c):
    p, t1, t2 = running_start(c)
    alive = alive_after(p)
    out = {"first_ok": t1["ok"], "failed_turn": t2, "alive_after_failure": alive}
    if not p.alive():
        out.update(turns=[t1, t2], next="not: the process had ended")
        return out
    out["watch"] = c.watch(p, c.drv.a.watch_s)
    t3 = p.turn("MARK-3")
    out["turns"] = [t1, t2, t3]
    out["next"] = "OK with no new login (the control failed)" if t3["ok"] else "not (as expected: no new login)"
    return out


def return_resume(c):
    p, t1, t2 = running_start(c)
    out = {"first_ok": t1["ok"], "failed_turn": t2, "alive_after_failure": alive_after(p)}
    the_return(c)
    p.close()
    q = c.start(resume=True)
    init = q.initialize()
    t3 = q.turn("MARK-3")
    out["turns"] = [t1, t2, t3]
    out["resume_initialized"] = init
    # How often each earlier turn's mark stands in what the resumed process sent.
    out["marks_in_resumed_request"] = [r.get("marks") for r in t3["requests"] if r.get("route") == "messages"]
    out["next"] = "after resume" if t3["ok"] and saw(t3, "messages", 200, "C") else "not after resume"
    return out


def limit_case(c, kind):
    c.token("A"), c.token("R", True)
    reset = int(time.time()) + c.drv.a.reset_s
    c.fixture.set(access={c.tokens["A"]: "ok"}, refresh={}, limit=("plain",) if kind == "plain" else ("unified", reset))
    c.write_creds("A", "R", now_ms() + 6 * HOUR_MS)
    p = c.start()
    p.initialize()
    t1 = p.turn("MARK-1")
    out = {"failed_turn": t1, "alive_after_failure": alive_after(p),
           "limited_requests": sum(1 for r in t1["requests"] if r.get("status") == 429)}
    if kind == "unified":
        wait = reset + 1 - time.time()
        if wait > 0:
            c.event(f"waiting {wait:.0f} s for the scripted reset")
            time.sleep(wait)
    c.fixture.set(limit=None)
    c.event("the fixture no longer limits")
    if not p.alive():
        out.update(turns=[t1], next="not: the process had ended")
        return out
    t2 = p.turn("MARK-2")
    out["turns"] = [t1, t2]
    out["next"] = "in place" if t2["ok"] else "not in place"
    return out


def limit_429_plain(c):
    return limit_case(c, "plain")


def limit_429_unified(c):
    return limit_case(c, "unified")


def alive_after(p):
    """Alive a moment after its failed turn's result."""
    time.sleep(2)
    return p.alive()


FUNCS = {f.__name__: f for f in (control_valid, control_refresh, control_no_login, refresh_refused_before,
                                  api401_then_refused, running_refused, return_in_place, return_no_replace,
                                  return_resume, limit_429_plain, limit_429_unified)}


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
        for h in {socket.gethostname(), socket.getfqdn()}:
            if h and h not in ("localhost",):
                self.scrub.add(h, "<host>")
        self.report = os.path.join(self.out, TOP)
        os.makedirs(self.report)
        self.fixture = fx.Fixture(a.listen, a.cert, a.key).start()
        self.deadline = time.monotonic() + a.deadline_s
        self.rows = []
        self.cases = [x for x in a.cases.split(",") if x] if a.cases else CASES
        for x in self.cases:
            if x not in CASES:
                sys.exit(f"signin: no case {x}")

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
                 duration_ms=c.ms(), started_wall_ms=c.wall0,
                 procs=[{"name": p.name, "pid": p.pid, "exit": p.exit} for p in c.procs],
                 credentials=c.creds, events=c.events)
        d = f"cases/{group['id']}/{name}"
        self.write(f"{d}/case.json", json.dumps(r, indent=1))
        self.write(f"{d}/stdin.jsonl", "".join(json.dumps(s) + "\n" for s in c.sent))
        self.write(f"{d}/stdout.jsonl", "".join(json.dumps({"t_ms": t, "proc": p.name, "pid": p.pid, "line": line}) + "\n"
                                                for p in c.procs for (t, line, _) in p.frames))
        self.write(f"{d}/stderr.txt", "".join(f"[{p.name} {t} ms] {line}\n" for p in c.procs for (t, line) in p.err))
        self.write(f"{d}/fixture.jsonl", "".join(json.dumps({"case_t_ms": e["t_ms"] - c.offset} | e) + "\n"
                                                 for e in self.fixture.entries(c.fix0)))
        self.say(f"{group['id']} {name}: {row_of(r)['next']}; alive after failure: {row_of(r)['alive']}")
        return r

    def main(self):
        a = self.a
        started = now_ms()
        probe = self.probe()
        groups = [{"id": f"{v}-{e}", "version": v, "bin": b, "env": e}
                  for (v, b) in (x.split("=", 1) for x in a.claude) for e in a.envs.split(",")]
        summary = {"started_wall_ms": started, "probe": probe, "groups": [], "unexpected_routes": 0,
                   "cases": [], "rows": [], "deadline_hit": False}
        code = 0
        if any(v != "ok" for v in probe.values()):
            self.say("the probe failed: " + json.dumps(probe))
            summary["cases"] = [{"case": "controls", "verdict": "STOPPED", "why": "the probe failed"}]
            code = 5
        else:
            for g in groups:
                ctl = []
                for name in CONTROLS:
                    if time.monotonic() > self.deadline:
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
                        if time.monotonic() > self.deadline:
                            summary["deadline_hit"] = True
                            self.say(f"{g['id']}: the deadline came before {name}")
                            break
                        rows.append(self.run_case(g, name))
                summary["rows"] += [row_of(r) for r in rows]
                summary["groups"].append({k: v for k, v in g.items() if k != "bin"})
            believed = [g["believed"] for g in groups]
            verdict = "PASS" if all(believed) else ("FAIL" if any(believed) else "STOPPED")
            summary["cases"] = [{"case": "controls", "verdict": verdict,
                                 "why": "groups believed: " + ", ".join(f"{g['id']}={g['believed']}" for g in groups)}]
            code = {"PASS": 0, "FAIL": 1, "STOPPED": 3}[verdict]
            if summary["deadline_hit"] and code == 0:
                code = 2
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
        if ft.get("assistant_errors"):
            parts.append("assistant.error=" + ",".join(map(str, ft["assistant_errors"])))
        if ft.get("outcome") == "result":
            parts.append(f"result {res.get('subtype')} is_error={res.get('is_error')}")
            if res.get("api_error_status") is not None:
                parts.append(f"api_error_status={res.get('api_error_status')}")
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
            "alive": "n/a" if alive is None else ("yes" if alive else "no"), "next": r.get("next", "n/a")}


def table(s):
    out = ["# signin measurement", "",
           f"Probe: {json.dumps(s['probe'])}. Unexpected routes: {s['unexpected_routes']} "
           f"({'; '.join(s.get('unexpected') or []) or 'none'}). Deadline hit: {s['deadline_hit']}.", "",
           "| group | case | error class | exact words | process alive | next message works |",
           "|---|---|---|---|---|---|"]
    for r in s["rows"]:
        words = r["words"].replace("|", "\\|").replace("\n", " ")
        out.append(f"| {r['group']} | {r['case']} | {r['class']} | {words[:400]} | {r['alive']} | {r['next']} |")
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
    ap.add_argument("--deadline-s", type=int, default=3000)
    # A subset of CASES (a test's); the controls always run.
    ap.add_argument("--cases", default="")
    # After a failure and a replacement: how long to watch for a request nobody asked for.
    ap.add_argument("--watch-s", type=float, default=10)
    # The scripted subscription limit's reset, this many seconds after it is set.
    ap.add_argument("--reset-s", type=int, default=30)
    a = ap.parse_args()
    if not re.fullmatch(r"[a-z0-9-]{1,40}", a.run_id):
        sys.exit("signin: --run-id: lower-case letters, digits and '-'")
    for e in a.envs.split(","):
        if e not in ("product", "quiet"):
            sys.exit(f"signin: no environment {e}")
    sys.exit(Driver(a).main())


if __name__ == "__main__":
    main()
