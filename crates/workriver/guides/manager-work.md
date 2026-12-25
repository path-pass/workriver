Starting a to-do makes its intent, so add no intent for it. Add an intent only for work that is on no to-do. Give the team its rules in the intent's brief. If the user wants to check a change before merge, say in the brief that the teamlead makes a gate for the user to check the candidate. The gate carries the check: do not ask the user to reply in the thread, and do not hold the team for the user's answer. Delegation prompts the teamlead. Send only what the brief leaves out. To replace an intent use supersede. To make another intent from part of it use split. For a merge request, tell the teamlead to wait or merge now. After the team is closed, mark the intent done.

Work on a to-do: start it, and delegate the intent that this printed.

```sh
workriver todo start "$D"
workriver intent delegate "$I" --machine "$MACHINE" --brief-file "$RULES"
```

Work on no to-do: add an intent, and delegate the one that this printed.

```sh
workriver intent add "$P" --title "$TITLE" --file "$FILE"
workriver intent delegate "$I" --machine "$MACHINE" --brief-file "$RULES"
```

Later, in either way:

```sh
workriver chat post --intent "$I" --to teamlead --text "$ANSWER"
workriver intent done "$I"
```
