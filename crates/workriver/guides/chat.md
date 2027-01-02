Use the place and recipient on the reply line. A new topic is one matter and has no --thread. Without a recipient there, and for a new topic, --to is human (the user), manager, teamlead, agent:ID or nobody. Ask the user with --ask: one matter, in one line; the text is its background. It waits until answered. Settle it once answered in words or no longer needed. A go-ahead (merge, release, money) is a gate, never --ask. A blind reviewer can write only in the review thread, to the teamlead or to nobody. Send files with the message. Show a message to get your own copies of its files.

A manager and a teamlead find what was said by its words: `workriver chat find WORDS` (--help has the filters).

```sh
workriver chat post --intent "$I" --ask "$QUESTION" --option "$CHOICE" --option "$OTHER_CHOICE" --file "$FILE"
workriver chat settle "$M"
```

```sh
workriver chat read --intent "$I" --thread "$ROOT"
workriver chat show "$M"
workriver chat post --intent "$I" --thread "$ROOT" --to teamlead --attach "$FILE" --file - <<'END'
The sample is attached.
END
```
