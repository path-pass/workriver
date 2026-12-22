Use the place and recipient on the reply line. For a new thread, use the first message's id. Use human for the user, manager or teamlead for a role, agent:ID for one agent, or nobody to prompt no one.

A blind reviewer can post only in its task thread, to its teamlead or to nobody.

```sh
workriver chat post --project "$P" --thread "$ROOT" --to human --file - <<'END'
I received your message.
END
```

Send files with the message.

```sh
workriver chat post --intent "$I" --thread "$ROOT" --to teamlead --attach "$FILE" --file - <<'END'
The sample is attached.
END
```
