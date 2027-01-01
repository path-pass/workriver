#!/usr/bin/env python3
"""The signin mode's local HTTPS fixture (docs/design/next/accept-ec2.md, section 9): it answers
as Anthropic's sign-in service (platform.claude.com, the token endpoint) and as its API
(api.anthropic.com, Messages), on loopback, with made-up tokens alone. Python's standard library
alone; imported by signin_cases.py, which runs it in a thread and sets what it answers between
turns. It reaches nothing: it only answers.

Routes, by the request's Host and path (any query allowed):

    platform.claude.com  POST /v1/oauth/token            the refresh: per refresh token, a new
                                                          pair (200) or invalid_grant (400)
    api.anthropic.com    POST /v1/messages               per access token, OK (an "OK" message,
                                                          streamed when asked) or 401; or 429
                                                          for every token while a limit is set
    api.anthropic.com    POST /v1/messages/count_tokens  per access token, a count or 401
    api.anthropic.com    GET  /api/oauth/usage           usage_read alone: a scripted limit or 401

Anything else (any method, any path) is refused, 404 with a body of the fixture's own, and
counted as unexpected. A unified limit ends at the reset its headers name. Every
request is logged (Fixture.log): its time, host, method, path, the route, the status, which
made-up token it carried (by label, never by value), how often each turn's mark stands in its
body, and for the refresh its grant type and refresh token's label.

The answers' shapes are GUESSED (the method of the unit: Anthropic's documented error shape for
401 and 429, the token response's fields from the OAuth standard, the stream of events as
tests/claude/stream.rs plays it). The controls check sign-in and Messages. The usage route,
its response and the unified claims are experiment inputs, not verified service contracts.
"""

import http.server
import json
import re
import socketserver
import ssl
import sys
import threading
import time

SIGNIN = "platform.claude.com"
API = "api.anthropic.com"
# The marks a case's turns carry (MARK-1, MARK-2, ...): counted in each Messages body.
MARK = re.compile(r"MARK-\d+")
# The driver's probe of each name (not counted as unexpected).
PROBE = "/__signin_fixture_probe"
# A body is read whole; nothing a case sends is near this.
MAX_BODY = 32 << 20


class Policy:
    """What the fixture answers now; the case driver changes it between turns (under the lock)."""

    def __init__(self):
        # Access token value -> "ok" or "401"; a token not named here gets 401.
        self.access = {}
        # Refresh token value -> ("ok", access, refresh, expires_in) or "refuse".
        self.refresh = {}
        # None, or a limit every Messages request meets: ("plain",), until the driver lifts it, or
        # ("unified", reset_epoch_s, claim), lifted at its reset on the fixture's clock.
        self.limit = None
        self.usage = None  # Only the usage experiment serves this guessed route and body.


class Fixture:
    def __init__(self, port, cert, key, host="127.0.0.1"):
        self.lock = threading.Lock()
        self.policy = Policy()
        # Token value -> label (A, B, C, R, R2, R3): the log names labels alone.
        self.labels = {}
        self.log = []
        self.unexpected = 0
        self.t0 = time.monotonic()
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.minimum_version = ssl.TLSVersion.TLSv1_2
        ctx.load_cert_chain(cert, key)
        fixture = self

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            server_version = "signin-fixture"
            sys_version = ""

            def log_message(self, *_):
                pass

            def setup(self):
                # The handshake here, in the request's own thread: a client that stalls in it
                # holds only its own thread.
                self.request.settimeout(30)
                self.request.do_handshake()
                super().setup()

            def __getattr__(self, name):
                # Every method (PATCH, OPTIONS, any token) reaches the same handling: logged,
                # and refused and counted when it is not a route of the fixture's.
                if name.startswith("do_"):
                    return lambda: fixture.handle(self)
                raise AttributeError(name)

        # HTTPServer binds with a reverse lookup. The handler needs only the loopback socket.
        class Server(socketserver.ThreadingTCPServer):
            daemon_threads = True
            allow_reuse_address = True

            def get_request(self):
                sock, addr = super().get_request()
                return ctx.wrap_socket(sock, server_side=True, do_handshake_on_connect=False), addr

            def handle_error(self, request, client_address):
                # A connection the client closed (between requests, too) is no error. Anything
                # else (a TLS refusal: a CA the client does not trust, say) is logged by its type,
                # never printed.
                e = sys.exc_info()[1]
                if isinstance(e, (ConnectionError, ssl.SSLEOFError, ssl.SSLZeroReturnError, TimeoutError)):
                    return
                with fixture.lock:
                    fixture.log.append({**fixture.stamp(), "route": "connection-error", "status": 0,
                                        "why": f"{type(e).__name__}: {e}"[:200]})

        self.server = Server((host, port), Handler)
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def start(self):
        self.thread.start()
        return self

    def stop(self):
        self.server.shutdown()
        self.server.server_close()

    def stamp(self):
        us = self.us()
        return {"t_us": us, "t_ms": us // 1000}

    def us(self):
        """The fixture's clock in microseconds, for ordering against the driver's frames (read on
        the same clock): milliseconds, each rounded apart, can put two events 1 ms apart in the
        wrong order."""
        return int((time.monotonic() - self.t0) * 1_000_000)

    def label(self, value):
        if value is None:
            return "none"
        return self.labels.get(value, "other")

    def set(self, **kw):
        """Replace parts of the policy at once: access=, refresh=, limit=."""
        with self.lock:
            for k, v in kw.items():
                setattr(self.policy, k, v)

    def name(self, labels):
        """Token value -> label, for the log (added to what is known)."""
        with self.lock:
            self.labels.update(labels)

    def entries(self, since=0):
        with self.lock:
            return [dict(e) for e in self.log[since:]]

    def mark(self):
        with self.lock:
            return len(self.log)

    # --- one request ---------------------------------------------------------------------
    def handle(self, h):
        host = (h.headers.get("host") or "").split(":")[0].lower()
        path, _, query = h.path.partition("?")
        entry = {**self.stamp(), "wall": round(time.time(), 3), "host": host, "method": h.command,
                 "path": path, "query": bool(query)}
        body = b""
        try:
            body = read_body(h)
        except ValueError as e:
            entry.update(route="unreadable", status=400, why=str(e))
            self.answer(h, 400, error("invalid_request_error", "unreadable body: " + str(e)), entry)
            return
        route = (host, h.command, path)
        if h.command == "GET" and path == PROBE and host in (SIGNIN, API):
            # The driver's own check that each name reaches this fixture; not a case's request.
            entry.update(route="probe", status=200)
            self.answer(h, 200, {"fixture": host}, entry)
        elif route == (SIGNIN, "POST", "/v1/oauth/token"):
            self.token(h, body, entry)
        elif route == (API, "GET", "/api/oauth/usage") and self.policy.usage is not None:
            auth = h.headers.get("authorization", "")
            with self.lock:
                allowed = auth.lower().startswith("bearer ") and self.policy.access.get(auth[7:].strip()) == "ok"
                usage = self.policy.usage
            entry.update(route="usage", token=self.bearer_label(h), status=200 if allowed else 401)
            if allowed:
                entry["utilization"] = usage
                reset = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() + 3600))
                self.answer(h, 200, {"five_hour": {"utilization": usage, "resets_at": reset}, "seven_day": None}, entry)
            else:
                self.answer(h, 401, error("authentication_error", "OAuth access token has expired"), entry)
        elif route in ((API, "POST", "/v1/messages"), (API, "POST", "/v1/messages/count_tokens")):
            self.messages(h, body, entry, count=path.endswith("count_tokens"))
        else:
            entry.update(route="unexpected", status=404, auth=self.bearer_label(h))
            with self.lock:
                self.unexpected += 1
            self.answer(h, 404, error("not_found_error", "not served by the signin fixture"), entry)

    def bearer_label(self, h):
        a = h.headers.get("authorization") or ""
        tok = a[7:].strip() if a.lower().startswith("bearer ") else None
        lab = self.label(tok)
        if h.headers.get("x-api-key") is not None:
            lab += "+x-api-key"
        return lab

    def token(self, h, body, entry):
        form = parse_form(body, h.headers.get("content-type") or "")
        grant = form.get("grant_type")
        rt = form.get("refresh_token")
        with self.lock:
            rule = self.policy.refresh.get(rt) if rt is not None else None
        entry.update(route="token", grant_type=grant, refresh=self.label(rt),
                     fields=sorted(form), content_type=(h.headers.get("content-type") or "").split(";")[0])
        if grant != "refresh_token" or rule is None or rule == "refuse":
            entry["status"] = 400
            self.answer(h, 400, {"error": "invalid_grant", "error_description": "Refresh token expired"}, entry)
            return
        _, access, refresh, expires_in = rule
        entry.update(status=200, issued=self.label(access), issued_refresh=self.label(refresh))
        self.answer(h, 200, {"access_token": access, "refresh_token": refresh, "token_type": "Bearer",
                             "expires_in": expires_in,
                             "scope": "user:profile user:inference user:sessions:claude_code"}, entry)

    def messages(self, h, body, entry, count):
        tok_label = self.bearer_label(h)
        a = h.headers.get("authorization") or ""
        tok = a[7:].strip() if a.lower().startswith("bearer ") else None
        text = body.decode("utf-8", "replace")
        marks = {}
        for m in MARK.findall(text):
            marks[m] = marks.get(m, 0) + 1
        try:
            req = json.loads(text) if text else {}
        except ValueError:
            req = {}
        stream = bool(req.get("stream")) if isinstance(req, dict) else False
        model = req.get("model") if isinstance(req, dict) else None
        entry.update(route="count_tokens" if count else "messages", token=tok_label, marks=marks,
                     stream=stream, model=model if isinstance(model, str) else None,
                     beta=h.headers.get("anthropic-beta"))
        with self.lock:
            ok = tok is not None and self.policy.access.get(tok) == "ok"
            limit = self.policy.limit
            if limit is not None and limit[0] == "unified" and time.time() >= limit[1]:
                # The reset its headers named has come: the limit ends, as they said.
                self.policy.limit = limit = None
                entry["limit_lifted"] = True
        if not ok:
            entry["status"] = 401
            self.answer(h, 401, error("authentication_error", "OAuth access token has expired"), entry)
            return
        if count:
            entry["status"] = 200
            self.answer(h, 200, {"input_tokens": 11}, entry)
            return
        if limit is not None:
            entry["status"] = 429
            extra = {}
            if limit[0] == "plain":
                extra["retry-after"] = "1"
            else:
                extra.update({"anthropic-ratelimit-unified-status": "rejected",
                              "anthropic-ratelimit-unified-reset": str(limit[1]),
                              "anthropic-ratelimit-unified-representative-claim": limit[2]})
                entry["claim"] = limit[2]
            entry["limit"] = limit[0]
            self.answer(h, 429, error("rate_limit_error", "scripted limit"), entry, extra)
            return
        entry["status"] = 200
        with self.lock:
            n = sum(1 for e in self.log if e.get("route") == "messages" and e.get("status") == 200) + 1
        mid = f"msg_signin_{n:04d}"
        if stream:
            self.answer_sse(h, sse(mid, model or "claude"), entry)
        else:
            self.answer(h, 200, whole(mid, model or "claude"), entry)

    # --- answers -------------------------------------------------------------------------
    def answer(self, h, status, obj, entry, extra=None):
        data = json.dumps(obj).encode()
        self.send(h, status, "application/json", data, entry, extra)

    def answer_sse(self, h, data, entry):
        self.send(h, 200, "text/event-stream", data, entry, None)

    def send(self, h, status, ctype, data, entry, extra):
        with self.lock:
            self.log.append(entry)
        try:
            h.send_response(status)
            h.send_header("content-type", ctype)
            h.send_header("content-length", str(len(data)))
            h.send_header("request-id", "req_signin_fixture")
            for k, v in (extra or {}).items():
                h.send_header(k, v)
            h.end_headers()
            if h.command != "HEAD":
                h.wfile.write(data)
        except OSError:
            entry["write_failed"] = True


def error(kind, message):
    return {"type": "error", "error": {"type": kind, "message": message}}


def read_body(h):
    if (h.headers.get("transfer-encoding") or "").lower() == "chunked":
        out = b""
        while True:
            line = h.rfile.readline(1024).strip()
            n = int(line.split(b";")[0], 16)
            if n == 0:
                h.rfile.readline(1024)
                return out
            out += h.rfile.read(n)
            h.rfile.readline(4)
            if len(out) > MAX_BODY:
                raise ValueError("too large")
    n = int(h.headers.get("content-length") or 0)
    if n > MAX_BODY:
        raise ValueError("too large")
    return h.rfile.read(n) if n else b""


def parse_form(body, ctype):
    """The token request's fields: JSON, or a form (both are tried; the CLI's is not pinned)."""
    text = body.decode("utf-8", "replace")
    try:
        v = json.loads(text)
        if isinstance(v, dict):
            return {k: (x if isinstance(x, str) else json.dumps(x)) for k, x in v.items()}
    except ValueError:
        pass
    from urllib.parse import parse_qs
    return {k: v[0] for k, v in parse_qs(text).items()}


def sse(mid, model):
    """One message saying OK, as the API streams it (tests/claude/stream.rs `events`)."""
    events = [
        {"type": "message_start", "message": {"id": mid, "type": "message", "role": "assistant", "model": model,
                                              "content": [], "stop_reason": None, "stop_sequence": None,
                                              "usage": {"input_tokens": 11, "output_tokens": 1}}},
        {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
        {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "OK"}},
        {"type": "content_block_stop", "index": 0},
        {"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": None}, "usage": {"output_tokens": 7}},
        {"type": "message_stop"},
    ]
    return "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events).encode()


def whole(mid, model):
    return {"id": mid, "type": "message", "role": "assistant", "model": model,
            "content": [{"type": "text", "text": "OK"}], "stop_reason": "end_turn", "stop_sequence": None,
            "usage": {"input_tokens": 11, "output_tokens": 7}}
