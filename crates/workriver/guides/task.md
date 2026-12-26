Read the task, then start it. Record each check and its result; when it failed, say failed in place of passed. What changes the task is a note on it, never only a message. What you find out later about a finding of yours is a note on the finding. Deliver with a summary; of a design or research, it is the result later tasks read. A check or a delivery can carry files. The user opens them. No agent can yet, so say in words what each shows. For a review, name the commit. Findings of a review or tests are a JSON list. Each needs its severity (P1, P2 or P3), the problem, the impact if it is left, and where. Suggest accept, reject or defer if you can say why. Its attachments are a list of paths. Correct a delivery with --amend: what you give replaces what was there. Once a finding is decided, only add. A blind review stays in its own thread after delivery.

```sh
workriver task show "$T" --full
workriver task start "$T"
workriver task evidence "$T" --command "$CHECK" --result "$RESULT" --passed
workriver task evidence "$T" --command "$CHECK" --result "$RESULT" --passed --attach "$FILE"
workriver task note "$T" --file "$NOTE"
workriver finding note "$F" --file "$NOTE"
workriver task deliver "$T" --file "$SUMMARY"
```

After it, only what was wrong or missing.

```sh
workriver task deliver "$T" --amend --add-findings "$FILE"
workriver task evidence "$T" --command "$CHECK" --result "$RESULT" --passed --instead "$E"
```

For a review, replace the last command with this one.

```sh
workriver task deliver "$T" --file "$SUMMARY" --reviewed "$SHA" --findings - <<'END'
[{"severity": "P2", "problem": "Empty input loses the header.", "impact": "The export cannot be read back.",
  "where": ["src/export.rs:41"], "suggestion": {"decision": "accept", "reason": "One line fixes it."}}]
END
```
