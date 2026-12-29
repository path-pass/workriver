Use the place and recipient on the reply line. When it names no thread, the thread is that message's id. A new topic has no --thread. When it names no recipient, and for a new topic, choose --to: human for the user, manager or teamlead for a role, agent:ID for one agent, or nobody to prompt no one. A blind reviewer can write only in the review thread, to the teamlead or to nobody. Send files with the message. Show a message to get your own copies of its files, each with its path; run it again for one that could not be fetched.

```sh
workriver chat post --project "$P" --thread "$ROOT" --to human --file - <<'END'
I received your message.
END
```

```sh
workriver chat read --intent "$I" --thread "$ROOT"
workriver chat show "$M"
workriver chat post --intent "$I" --thread "$ROOT" --to teamlead --attach "$FILE" --file - <<'END'
The sample is attached.
END
```
