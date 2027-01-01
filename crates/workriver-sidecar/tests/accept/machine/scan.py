#!/usr/bin/env python3
"""Root's scan of what leaves the throwaway machine (docs/design/next/accept-ec2.md, section 3),
one set of rules for both things it reads: the rig's archive and the key broker's log. Each byte
and name is scanned for the scrub's shapes (an account id, an Anthropic or Bedrock key, an access
key id, an EC2 id, a bearer) and for what root knows by value (KNOWN, one value a line: the key,
the account and instance ids, the host name). Run by run.sh as root:

    KNOWN=... scan.py archive SRC DST TOP   the rig's archive at SRC, opened without following a
                                            link, as a regular file, copied to DST (made
                                            exclusively), its members checked (plain files and
                                            folders under TOP) and scanned there; refused, DST is
                                            removed
    KNOWN=... scan.py path SRC DST TOP LOG  also check the raw archive and both child streams
                                            before returning a fixed verdict
    KNOWN=... scan.py broker-log FILE       the broker's log scanned whole; then one line of what
                                            it did, counted by its reason codes (no other word of
                                            the log leaves)

Exit 0 clean, 1 refused (said on standard error).
"""

import io
import json
import os
import re
import stat
import sys
import tarfile

LOCAL_IPV4 = r"\b(?:(?:127|10)\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01])|192\.168|169\.254)(?:\.\d{1,3}){2}\b"
SHAPES = [re.compile(p) for p in (
    LOCAL_IPV4.encode(),
    rb"(?<![0-9])[0-9]{12}(?![0-9])", rb"sk-ant-[A-Za-z0-9_\-]{6,}", rb"ABSK[A-Za-z0-9+/=]{16,}",
    rb"bedrock-api-key-[A-Za-z0-9+/=_\-]{8,}", rb"\b(AKIA|ASIA)[A-Z0-9]{16}\b",
    rb"\b(i|vol|eni|sg|subnet|vpc|snap|ami|r)-(?:[0-9a-f]{17}|[0-9a-f]{8})\b",
    rb"Bearer\s+[A-Za-z0-9._~+/=\-]{8,}")]


def known():
    return [v.encode() for v in os.environ["KNOWN"].split("\n") if len(v) >= 6]


def bad(b, values):
    for v in values:
        if v in b:
            return "a value root knows"
    for s in SHAPES:
        if s.search(b):
            return "a shape: " + s.pattern.decode()[:24]
    return None


def read_plain(path, limit):
    """A regular file's bytes, opened without following a link."""
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    except OSError as e:
        sys.exit(f"refused: cannot open ({e.strerror})")
    st = os.fstat(fd)
    if not stat.S_ISREG(st.st_mode) or st.st_size > limit:
        os.close(fd)
        sys.exit(f"refused: not a regular file of at most {limit >> 20} MiB")
    data = b""
    while chunk := os.read(fd, 1 << 20):
        data += chunk
    os.close(fd)
    return data


def archive(src, dst, top, log=None):
    values = known()
    data = read_plain(src, 64 << 20)
    if log is not None:
        output = read_plain(log, 64 << 20)
        if any(v in data or v in output for v in values):
            sys.exit("refused: archive bytes or output")
    line = None
    try:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as t:
            for m in t.getmembers():
                n = m.name
                if not (m.isreg() or m.isdir()) or n.startswith("/") or ".." in n.split("/") or not (n + "/").startswith(top):
                    raise SystemExit("a member that is not a plain file under " + top)
                why = bad(n.encode(), values)
                if why:
                    raise SystemExit("a member's name holds " + why)
                if m.isreg():
                    contents = t.extractfile(m).read()
                    why = bad(contents, values)
                    if why:
                        raise SystemExit("a member holds " + why)
                    if log is not None and n == top + "summary.json":
                        if line is not None:
                            raise ValueError("duplicate summary")
                        summary = json.loads(contents)
                        reason = summary.get("stopped")
                        if summary["cases"] == [] and isinstance(reason, str) and reason.strip():
                            line = "run: stopped cli_path before verdict"
                        else:
                            case, = summary["cases"]
                            verdict = case["verdict"]
                            if case["case"] != "cli_path" or verdict not in ("PASS", "FAIL", "INVALID"):
                                raise ValueError("invalid verdict")
                            line = "run: verdict cli_path " + verdict
        if log is not None and line is None:
            raise ValueError("missing summary")
    except BaseException:
        sys.exit("refused: archive")
    # Only publish the same bytes that passed all checks.
    with os.fdopen(os.open(dst, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb") as out:
        out.write(data)
    if line:
        print(line)


# The broker's lines (broker.py): "HH:MM:SS forwarded n=N path=P status=S ...", "HH:MM:SS refused
# REASON", "HH:MM:SS error n=N upstream TYPE ...", "HH:MM:SS listening ...".
LINE = re.compile(rb"^\d\d:\d\d:\d\d (?:(forwarded) n=\d+ path=(?:messages|count_tokens) status=(\d{3}) |(refused) ([a-z-]{1,20})$|(error) n=\d+ upstream |(listening) )")


def broker_log(path):
    data = read_plain(path, 16 << 20)
    why = bad(data, known())
    if why:
        sys.exit("refused: the broker's log holds " + why)
    statuses, reasons, errors, other = {}, {}, 0, 0
    for line in data.splitlines():
        m = LINE.match(line)
        if not m:
            other += 1
        elif m.group(1):
            s = m.group(2).decode()
            statuses[s] = statuses.get(s, 0) + 1
        elif m.group(3):
            r = m.group(4).decode()
            reasons[r] = reasons.get(r, 0) + 1
        elif m.group(5):
            errors += 1
    fwd = sum(statuses.values())
    print("run: broker forwarded %d (%s); refused %d (%s); upstream errors %d; other lines %d" % (
        fwd, ", ".join(f"status {k}: {v}" for k, v in sorted(statuses.items())) or "none",
        sum(reasons.values()), ", ".join(f"{k}: {v}" for k, v in sorted(reasons.items())) or "none", errors, other))


def main():
    if sys.argv[1:2] == ["archive"] and len(sys.argv) == 5:
        archive(*sys.argv[2:5])
    elif sys.argv[1:2] == ["path"] and len(sys.argv) == 6:
        archive(*sys.argv[2:6])
    elif sys.argv[1:2] == ["broker-log"] and len(sys.argv) == 3:
        broker_log(sys.argv[2])
    else:
        sys.exit("usage: scan.py archive SRC DST TOP | scan.py broker-log FILE")


if __name__ == "__main__":
    main()
