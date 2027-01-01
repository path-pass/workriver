Starting a to-do makes its intent, so add no intent for it. Add an intent only for work that is on no to-do. Give the team its rules in the intent's brief. If the user wants to check a change before merge, say in the brief that the teamlead makes a gate for the user to check the candidate. The gate carries the check: do not ask the user to reply in the thread, and do not hold the team for the user's answer. A gate is a task the user answers on the page, and workriver gives the answer to the teamlead. Do not have the teamlead report to you in its place. Delegation prompts the teamlead. Send only what the brief leaves out. To replace an intent use supersede. To make another intent from part of it use split. For a merge request, tell the teamlead in its thread to wait or merge now. When a team has finished, workriver closes its teamlead by itself. Do not press the teamlead to end, and do not ask the user to close it. Wait for the message that the team is closed, then mark the intent done. For more work in a finished or done intent, start it again with --reopen and post the work to its teamlead: it goes on in the same intent and, unless its harness changed, the same conversation. With --machine as well it runs on another machine, in a new conversation; its workers and unpushed work do not move. An abandoned intent cannot be opened again. To change a running teamlead's harness or model, ask the user to close it, set them in the intent's menu and start it again there. Set them yourself with intent lead for a draft, a stopped teamlead or a finished team.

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
workriver chat post --intent "$I" --thread "$ROOT" --to teamlead --text "$ANSWER"
workriver intent done "$I"
```

More work in an intent that has finished or is done:

```sh
workriver intent start-again "$I" --reopen
```
