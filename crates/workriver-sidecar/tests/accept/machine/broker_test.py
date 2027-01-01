#!/usr/bin/env python3
"""broker.py against a stand-in upstream on 127.0.0.1 (docs/design/next/accept-ec2.md, 2.2): no
real key, no AWS, no model, no host outside. Run by the test accept_machine (cargo test -p
workriver-sidecar --features rig-tests --test accept_machine), or by hand:

    python3 -I crates/workriver-sidecar/tests/accept/machine/broker_test.py

The stand-in speaks https with a certificate of a CA made here for this run (openssl), and the
broker is started as root starts it, its key on standard input, with only its upstream and its
TLS context replaced (module constants, not options of the broker). It checks: every
authorization header dropped and the key's added; the path, the method, the query, a missing
length, a body not JSON and another model refused, none of them reaching the upstream; the count
refused past MAX; the answer streamed back as the upstream sent it; nothing of a header or a body
in the broker's log; no key, no start.
"""

import http.client
import http.server
import json
import os
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
# Made-up values, each unique so the log's scan finds any of them.
KEY = "test-broker-key-made-up-0123456789"
PLACEHOLDER = "sk-ant-placeholder-of-the-rig"
MARK_HEADER = "header-mark-5f1c"
MARK_BODY = "body-mark-9e2d"
LIMIT = 4
# The broker's connection bound and read timeout, shortened here (module constants).
TIMEOUT = 2
ORG = "org-mark-6a7b"
# For the stand-in upstream alone: HTTPServer asks the resolver for the name of its address as it
# binds, and uses it for nothing here (35 s on GitHub's macOS). The broker itself must not ask.
socket.getfqdn = lambda name="": name


def fail(why):
    print("broker_test: FAIL:", why, file=sys.stderr)
    sys.exit(1)


def ok(what):
    print("broker_test: ok:", what)


def openssl(*args, cwd):
    subprocess.run(["openssl", *args], cwd=cwd, check=True, capture_output=True)


def certificates(d):
    """A CA and a leaf for 127.0.0.1 signed by it, with the extensions strict verification asks."""
    openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes",
            "-keyout", "ca.key", "-out", "ca.pem", "-days", "1", "-subj", "/CN=accept broker test CA",
            "-addext", "basicConstraints=critical,CA:TRUE", "-addext", "keyUsage=critical,keyCertSign,cRLSign", cwd=d)
    openssl("req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes",
            "-keyout", "leaf.key", "-out", "leaf.csr", "-subj", "/CN=127.0.0.1", cwd=d)
    with open(os.path.join(d, "leaf.ext"), "w") as f:
        f.write("basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\n"
                "extendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n"
                "authorityKeyIdentifier=keyid\nsubjectKeyIdentifier=hash\n")
    openssl("x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial",
            "-days", "1", "-out", "leaf.pem", "-extfile", "leaf.ext", cwd=d)


class Upstream:
    """The stand-in for api.anthropic.com: records what reaches it, answers in chunks."""

    def __init__(self, d):
        self.seen = []
        seen = self.seen

        class H(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def do_POST(self):
                body = self.rfile.read(int(self.headers["content-length"]))
                seen.append({"path": self.path, "headers": [(k.lower(), v) for k, v in self.headers.items()], "body": body})
                self.send_response(200)
                self.send_header("content-type", "text/event-stream")
                self.send_header("transfer-encoding", "chunked")
                # Of these, only request-id is one Claude Code needs back.
                self.send_header("request-id", "req_mark")
                self.send_header("anthropic-organization-id", ORG)
                self.send_header("x-other", "other")
                self.end_headers()
                for part in (b"event: one\ndata: {}\n\n", b"event: two\ndata: {}\n\n"):
                    self.wfile.write(b"%x\r\n%s\r\n" % (len(part), part))
                    self.wfile.flush()
                    time.sleep(0.05)
                self.wfile.write(b"0\r\n\r\n")

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(os.path.join(d, "leaf.pem"), os.path.join(d, "leaf.key"))
        self.server.socket = ctx.wrap_socket(self.server.socket, server_side=True)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


def held_slots(d, want, within=10):
    """Waits, at most `within` seconds, until the broker holds `want` connections' slots."""
    path = os.path.join(d, "slots")
    end = time.time() + within
    while time.time() < end:
        try:
            if int(open(path).read()) == want:
                return
        except (OSError, ValueError):
            pass
        time.sleep(0.02)
    fail("the broker did not come to hold %d connections' slots within %d s" % (want, within))


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


# Started as root starts it: the key on standard input, nothing of it in the arguments or the
# environment. Only the upstream, the CA and the timeout differ from the machine; and the
# connections' slots are watched: how many are held is written to a file of the test's own
# (SLOTS), so the test waits on what the broker holds, not on a fixed time.
BROKER = """
import os, socket, ssl, sys, threading

def looked_up(*_):
    raise RuntimeError("the broker looked up the name of an address")

# The broker binds as on the machine, and must ask no resolver: a slow one would keep it from
# listening for longer than run.sh waits.
socket.gethostbyaddr = looked_up
sys.path.insert(0, sys.argv[1])
import broker

class Watched:
    def __init__(self, n):
        self.slots = threading.BoundedSemaphore(n)
        self.lock = threading.Lock()
        self.held = 0

    def note(self, by):
        with self.lock:
            self.held += by
            with open(sys.argv[5] + ".new", "w") as f:
                f.write(str(self.held))
            os.replace(sys.argv[5] + ".new", sys.argv[5])

    def acquire(self, blocking=True):
        got = self.slots.acquire(blocking)
        if got:
            self.note(1)
        return got

    def release(self):
        self.note(-1)
        self.slots.release()

broker.UPSTREAM = ("127.0.0.1", int(sys.argv[2]))
broker.TIMEOUT = %d
broker.threading = type("T", (), {"Lock": threading.Lock, "BoundedSemaphore": Watched})
broker.serve(int(sys.argv[3]), %d, ssl.create_default_context(cafile=sys.argv[4]))
"""


def start_broker(d, up_port, port, key, log_path):
    code = BROKER % (TIMEOUT, LIMIT)
    log = open(log_path, "wb")
    p = subprocess.Popen([sys.executable, "-I", "-B", "-c", code, HERE, str(up_port), str(port), os.path.join(d, "ca.pem"),
                          os.path.join(d, "slots")],
                         stdin=subprocess.PIPE, stdout=log, stderr=subprocess.STDOUT, env={"PATH": "/usr/bin:/bin"})
    p.stdin.write(key)
    p.stdin.close()
    return p


class Whole(http.client.HTTPConnection):
    """Sends a request's head and body in one write. The broker refuses some before it has read the
    body and closes; a body written after that, by a slow machine, would meet a closed connection."""

    whole = b""

    def send(self, data):
        self.whole += data


def ask(port, method, path, body=None, headers=None, raw=None):
    """One request to the broker; (status, headers, body)."""
    if raw is not None:
        s = socket.create_connection(("127.0.0.1", port), timeout=10)
        s.sendall(raw)
        got = b""
        while True:
            b = s.recv(65536)
            if not b:
                break
            got += b
        s.close()
        head, _, rest = got.partition(b"\r\n\r\n")
        return int(head.split()[1]), head.decode("latin-1"), rest
    c = Whole("127.0.0.1", port, timeout=10)
    c.connect()
    c.request(method, path, body=body, headers=headers or {})
    c.sock.sendall(c.whole)
    r = c.getresponse()
    out = (r.status, dict((k.lower(), v) for k, v in r.getheaders()), r.read())
    c.close()
    return out


def messages(model="claude-haiku-5-5"):
    return json.dumps({"model": model, "max_tokens": 1, "messages": [{"role": "user", "content": MARK_BODY}]}).encode()


def main():
    with tempfile.TemporaryDirectory(prefix="broker_test.") as d:
        certificates(d)
        up = Upstream(d)
        port = free_port()
        log_path = os.path.join(d, "broker.log")

        # No key, no start: an empty standard input ends it at once.
        p = start_broker(d, up.port, free_port(), b"", os.path.join(d, "nokey.log"))
        if p.wait(timeout=10) == 0 or b"no key" not in open(os.path.join(d, "nokey.log"), "rb").read():
            fail("the broker started without a key")
        ok("no key on standard input: no start")

        p = start_broker(d, up.port, port, KEY.encode() + b"\n", log_path)
        try:
            for _ in range(100):
                if b"listening" in open(log_path, "rb").read():
                    break
                time.sleep(0.05)
            else:
                fail("the broker did not start: %r" % open(log_path, "rb").read())
            run(port, up, d)
            # A streamed response can reach the client before its byte counts are logged.
            held_slots(d, 0)
        finally:
            p.terminate()
            p.wait(timeout=10)

        text = open(log_path, "rb").read()
        for v in (KEY, PLACEHOLDER, MARK_HEADER, MARK_BODY, ORG, "anthropic-version", "x-api-key", "Bearer", "/v1/"):
            if v.encode() in text:
                fail("the broker's log holds %r:\n%s" % (v, text.decode()))
        for line in ("refused path", "refused method", "refused model", "refused no-length", "refused not-json",
                     "refused count", "refused busy", "refused timeout", "refused bad-request",
                     "forwarded n=1 path=messages status=200"):
            if line.encode() not in text:
                fail("the broker's log lacks %r:\n%s" % (line, text.decode()))
        ok("the log: reason codes and byte counts; no key, header, body or path")

        # Root's scan of the log (run.sh, scan.py): this one passes and is counted by reason; the
        # same with the key in it, or a key's shape, is refused.
        def scan(path):
            return subprocess.run([sys.executable, "-I", os.path.join(HERE, "scan.py"), "broker-log", path],
                                  env={"PATH": "/usr/bin:/bin", "KNOWN": KEY + "\nip-10-0-0-1"}, capture_output=True, text=True)
        r = scan(log_path)
        want = ("run: broker forwarded %d (status 200: %d); refused 22 (bad-request: 1, busy: 1, count: 1, method: 3, model: 3, "
                "no-length: 2, not-json: 6, path: 4, timeout: 1); upstream errors 0; other lines 0\n" % (LIMIT, LIMIT))
        if r.returncode != 0 or r.stdout != want:
            fail("root's scan of a clean log: %d %r %r" % (r.returncode, r.stdout, r.stderr))
        for planted in (KEY.encode(), b"sk-ant-api03-" + b"x" * 20, b"127.0.0.1"):
            bad = os.path.join(d, "planted.log")
            with open(bad, "wb") as f:
                f.write(text + b"12:00:00 refused " + planted + b"\n")
            r = scan(bad)
            if r.returncode == 0 or "refused: the broker's log holds" not in r.stderr or r.stdout:
                fail("root's scan let a planted value through: %r %r" % (r.stdout, r.stderr))
        os.symlink(log_path, os.path.join(d, "link.log"))
        if scan(os.path.join(d, "link.log")).returncode == 0:
            fail("root's scan followed a link")
        ok("root's scan: the clean log counted by reason; the key, a key's shape or a link refused")
    print("broker_test: all passed")


def run(port, up, d):
    hdrs = {
        "content-type": "application/json",
        "anthropic-version": "2023-06-01",
        "x-api-key": PLACEHOLDER,
        "authorization": "Bearer " + PLACEHOLDER,
        "proxy-authorization": "Basic " + MARK_HEADER,
        "cookie": "c=" + MARK_HEADER,
        "x-mark": MARK_HEADER,
        "connection": "keep-alive, x-hop",
        "x-hop": "hop-by-hop",
    }
    status, h, body = ask(port, "POST", "/v1/messages?beta=true", messages(), hdrs)
    if status != 200 or body != b"event: one\ndata: {}\n\nevent: two\ndata: {}\n\n":
        fail("the answer was not passed back whole: %d %r" % (status, body))
    if h.get("content-type") != "text/event-stream" or h.get("request-id") != "req_mark":
        fail("the answer's headers were not passed back: %r" % h)
    for k in ("anthropic-organization-id", "x-other"):
        if k in h:
            fail("the answer's header %s was passed back: only those Claude Code needs are" % k)
    got = up.seen[-1]
    names = [k for k, _ in got["headers"]]
    keys = [v for k, v in got["headers"] if k == "x-api-key"]
    if keys != [KEY]:
        fail("the upstream did not get the key's header alone: %r" % keys)
    for k in ("authorization", "proxy-authorization", "cookie", "x-hop"):
        if k in names:
            fail("%s reached the upstream" % k)
    # The upstream's own name (UPSTREAM[0]; here the stand-in's), never the broker's address.
    if dict(got["headers"]).get("host") != "127.0.0.1":
        fail("the upstream's host header is %r" % dict(got["headers"]).get("host"))
    if dict(got["headers"]).get("anthropic-version") != "2023-06-01" or dict(got["headers"]).get("x-mark") != MARK_HEADER:
        fail("a plain header was not passed on")
    if got["path"] != "/v1/messages?beta=true" or got["body"] != messages():
        fail("the path or the body changed on the way: %r" % got["path"])
    ok("forwarded: every authorization header dropped, the key's added, the answer streamed back with the headers Claude Code needs alone")

    status, _, _ = ask(port, "POST", "/v1/messages/count_tokens", messages(), {"content-type": "application/json"})
    if status != 200 or up.seen[-1]["path"] != "/v1/messages/count_tokens":
        fail("count_tokens was not forwarded: %d" % status)
    ok("count_tokens forwarded")

    before = len(up.seen)
    # Each refused request carries the marks too: a refusal logs its reason alone.
    m = {"x-mark": MARK_HEADER, "authorization": "Bearer " + PLACEHOLDER, "content-type": "application/json"}
    refusals = [
        ("GET /v1/models", ask(port, "GET", "/v1/models", None, m), 403, "method"),
        ("POST /v1/complete", ask(port, "POST", "/v1/complete", messages(), m), 403, "path"),
        ("POST /v1/messages/batches", ask(port, "POST", "/v1/messages/batches", messages(), m), 403, "path"),
        ("a query other than beta=true", ask(port, "POST", "/v1/messages?beta=false", messages(), m), 403, "path"),
        ("an absolute URI", ask(port, "POST", "http://api.anthropic.com/v1/messages", messages(), m), 403, "path"),
        ("another model", ask(port, "POST", "/v1/messages", messages("claude-opus-5-5"), m), 403, "model"),
        ("no model", ask(port, "POST", "/v1/messages", b'{"max_tokens": 1}', m), 403, "model"),
        ("a model in a list", ask(port, "POST", "/v1/messages", b'[{"model": "claude-haiku-5-5"}]', m), 403, "model"),
        ("a body not JSON", ask(port, "POST", "/v1/messages", b"model=claude-haiku-5-5", m), 400, "not-json"),
        # One reading only: a key repeated at any depth, a constant JSON does not have, bytes that
        # are not UTF-8, a byte-order mark. (Python keeps the last of two keys; another parser
        # may keep the first.)
        ("the model named twice", ask(port, "POST", "/v1/messages",
                                      b'{"model": "claude-opus-5-5", "model": "claude-haiku-5-5", "max_tokens": 1}', m), 400, "not-json"),
        ("a key named twice deeper", ask(port, "POST", "/v1/messages",
                                         b'{"model": "claude-haiku-5-5", "max_tokens": 1, "messages": [{"role": "user", "role": "assistant", "content": "x"}]}', m), 400, "not-json"),
        ("NaN", ask(port, "POST", "/v1/messages", b'{"model": "claude-haiku-5-5", "max_tokens": NaN}', m), 400, "not-json"),
        ("bytes not UTF-8", ask(port, "POST", "/v1/messages", b'{"model": "claude-haiku-5-5", "x": "\xe9"}', m), 400, "not-json"),
        ("a byte-order mark", ask(port, "POST", "/v1/messages", b"\xef\xbb\xbf" + messages(), m), 400, "not-json"),
        ("a chunked body", ask(port, "POST", "", raw=b"POST /v1/messages HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n"
                                                       b"5\r\nhello\r\n0\r\n\r\n"), 411, "no-length"),
        # Both framings: the length alone would be read; the chunked encoding refuses it.
        ("a chunked body with a length", ask(port, "POST", "", raw=b"POST /v1/messages HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n"
                                                                   b"Content-Length: %d\r\n\r\n%s" % (len(messages()), messages())), 411, "no-length"),
        ("TRACE", ask(port, "TRACE", "/v1/messages", None, m), 403, "method"),
        ("PROPFIND", ask(port, "PROPFIND", "/v1/messages", None, m), 403, "method"),
        ("a request line that is not one", ask(port, "", "", raw=b"NOT A REQUEST LINE AT ALL\r\n\r\n"), 400, "bad-request"),
    ]
    for what, (status, _, body), want, reason in refusals:
        if status != want:
            fail("%s: %d, %d expected" % (what, status, want))
        if ("Refused by the accept broker: " + reason).encode() not in body:
            fail("%s: not the broker's own refusal: %r" % (what, body))
    if len(up.seen) != before:
        fail("a refused request reached the upstream")
    ok("refused, none reaching the upstream: other paths, methods and queries, another or no model, a body not strict JSON, no length or both framings, no request line")

    # The bound before a body is read: MAX_CONNECTIONS at once, the next refused; a connection
    # that sends nothing more is closed after TIMEOUT.
    idle = []
    for _ in range(8):
        idle.append(socket.create_connection(("127.0.0.1", port), timeout=10))
    held_slots(d, 8)
    # Refused before anything is read, so nothing is sent.
    status, _, body = ask(port, "", "", raw=b"")
    if status != 503 or b"Refused by the accept broker: busy" not in body:
        fail("past the connections' bound: %d %r" % (status, body))
    for c in idle:
        c.close()
    held_slots(d, 0)
    slow = socket.create_connection(("127.0.0.1", port), timeout=TIMEOUT + 5)
    slow.sendall(b"POST /v1/messages HTTP/1.1\r\nHost: x\r\nContent-Length: 100\r\n\r\n{")
    started = time.time()
    try:
        rest = slow.recv(65536)
    except OSError:
        rest = b""
    took = time.time() - started
    slow.close()
    if b"200" in rest or took > TIMEOUT + 3:
        fail("a connection that stopped sending was not ended after its timeout: %.1f s, %r" % (took, rest))
    held_slots(d, 0)
    if len(up.seen) != before:
        fail("a refused request reached the upstream")
    ok("bounded before a body is read: 8 connections, the next refused busy; a stalled one ended after its timeout")

    for i in range(LIMIT - 2):
        status, _, _ = ask(port, "POST", "/v1/messages", messages(), {"content-type": "application/json"})
        if status != 200:
            fail("request %d within the count was refused: %d" % (i + 3, status))
    status, _, body = ask(port, "POST", "/v1/messages", messages(), {"content-type": "application/json"})
    if status != 403 or b"Refused by the accept broker: count" not in body:
        fail("past the count: %d %r" % (status, body))
    if len(up.seen) != LIMIT:
        fail("the upstream saw %d requests, the count is %d" % (len(up.seen), LIMIT))
    ok("the count: %d forwarded, the next refused" % LIMIT)


if __name__ == "__main__":
    main()
