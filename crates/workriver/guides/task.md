Read the task, then start it. Record each check and its result; when it failed, say failed in place of passed. What changes the task is a note on it, never only a message. Deliver with a summary; of a design or research, it is the result later tasks read. A check or a delivery can carry files. The user opens them. No agent can yet, so say in words what each shows. For a review, name the commit. For a review or tests, use one file per finding. Start each file with P1, P2 or P3. A blind review stays in its own thread after delivery.

```sh
workriver task show "$T" --full
workriver task start "$T"
workriver task evidence "$T" --command "$CHECK" --result "$RESULT" --passed
workriver task evidence "$T" --command "$CHECK" --result "$RESULT" --passed --attach "$FILE"
workriver task note "$T" --file "$NOTE"
workriver task deliver "$T" --file "$SUMMARY"
```

For a review, replace the last command with this one.

```sh
workriver task deliver "$T" --file "$SUMMARY" --reviewed "$SHA" --finding-file - <<'END'
P2 Empty input loses the header.
END
```
