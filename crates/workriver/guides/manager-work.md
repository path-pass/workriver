Start a to-do or create an intent. Give the team its rules in the intent's brief. Delegation prompts the teamlead. Send only what the brief leaves out. To replace an intent use supersede. To make another intent from part of it use split. For a merge request, tell the teamlead to wait or merge now. After the team is closed, mark the intent done.

```sh
workriver todo start "$D"
workriver intent delegate "$I" --machine "$MACHINE" --brief-file "$RULES"
workriver chat post --intent "$I" --to teamlead --text "$ANSWER"
workriver intent done "$I"
```
