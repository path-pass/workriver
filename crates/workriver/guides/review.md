Name the task under review. For a blind review create a new worker with the assignment. Read the findings, then accept, reject or defer each one. Link a fix to an accepted finding. Ask the user in the thread or make a gate.

```sh
workriver task add "$I" --kind review --reviews "$T" --blind --title "$TITLE" --file "$JOB"
workriver task assign "$REVIEW" --new "$NAME" --harness "$H" --dir "$DIR"
workriver task show "$REVIEW" --full
workriver finding decide "$F" accept
workriver task add "$I" --kind implement --cause "$F" --title "$TITLE" --file "$FIX"
```
