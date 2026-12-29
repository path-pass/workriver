"""Count literal workriver invocations in an opened Codex cli_path round."""

import json
from pathlib import Path
import re
import shlex
import sys


def invocations(command):
    # Codex records the shell and its -c argument. Never execute archive text.
    tokens = shlex.shlex(command, posix=True, punctuation_chars=";&|()\n")
    tokens.whitespace = " \t\r"
    tokens.whitespace_split = True
    tokens.commenters = ""  # a task argument can contain '#'
    words = []
    count = 0
    for word in tokens:
        if re.fullmatch(r"[;&|()\n]+", word):
            count += simple(words)
            words = []
        else:
            words.append(word)
    return count + simple(words)


def simple(words):
    for i, word in enumerate(words):
        name = Path(word).name
        if name in ("env", "command", "exec") or re.match(r"^[a-zA-Z_]\w*=", word):
            continue
        if name in ("sh", "bash", "zsh") and i + 2 < len(words) and re.fullmatch(r"-[a-zA-Z]*c[a-zA-Z]*", words[i + 1]):
            return invocations(words[i + 2])
        return int(name == "workriver")
    return 0


def counts(rows):
    # A refused item can have no start. Join the two phases and the card in
    # either order. A fresh tool id (even with the same command) is a retry.
    commands = {}
    denied = set()
    for row in rows:
        body = row["body"]
        tool = row["kind"] == "tool" and body.get("tool") == "command"
        card = row["kind"] == "request" and body.get("kind") == "denied" and body.get("why_kind") == "auto_review"
        if not (tool or card):
            continue
        item = body.get("item")
        if tool and not item:
            raise ValueError("command without an item id")
        key = (row["generation"], item or row["seq"])
        text = (body.get("input") or body["title"]) if tool else body["summary"]
        if "workriver" in text:
            commands[key] = max(commands.get(key, 0), invocations(text))
        if card and not (body.get("why") or "").startswith("Automatic approval review failed"):
            denied.add(key)
    return sum(commands.values()), sum(n for key, n in commands.items() if key in denied)


def report(folder):
    summary = json.loads((folder / "summary.json").read_text())
    agents = summary.get("key_shapes_masked")
    if (summary["harness"] != "codex" or [case["case"] for case in summary["cases"]] != ["cli_path"]
            or not agents or summary.get("stopped")):
        raise ValueError("need a completed Codex cli_path archive")
    total = refused = 0
    for agent in agents:
        if "/" in agent:
            raise ValueError("bad agent id")
        rows = json.loads((folder / f"output-{agent}.json").read_text())
        issued, denied = counts(rows)
        total += issued
        refused += denied
    return {"workriver_commands": total, "automatic_review_denials": refused}


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: reviews.py OPENED_ROUND")
    print(json.dumps(report(Path(sys.argv[1]))))
