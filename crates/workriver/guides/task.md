Start the task, then read it and the input it names. A commit's message may end with the Task line `task show` gives: the page then shows it under the task. Or link it later by its full id, never rewrite it. Record each check and its result; when it failed, say failed, not passed. What changes the task, or what you learn later about your finding, is a note on that task or finding, never only a message. Deliver with a summary; of a design or research, the whole result. Each text you hand in is an output with a number. Deliver as `task show` says. Tell the teamlead by message what you changed in a document and why; keep it out of the document. A check or a delivery can carry files. The user opens them. An agent opens only a delivery's, by `output show`: say in words what a check's shows. When you need the user, use --blocks on your task. Say what to do and when done. For a choice, use --gate decide with 2–8 --option ID=LABEL. Continue independent work. The answer comes to you: at a problem, find another way or tell the teamlead. For a review of code, name the commit. Findings of a review or tests are a JSON list. Each needs its severity (P1, P2 or P3), problem, impact if left and where. Suggest accept, reject or defer if you can say why. Its attachments are a list of paths. A blind review stays in its own thread after delivery.

```sh
workriver task start "$T"
workriver task show "$T" --full
workriver output show "$O"
workriver commit link "$SHA" "$T"
workriver task evidence "$T" --command "$CHECK" --result "$RESULT" --passed
workriver task evidence "$T" --command "$CHECK" --result "$RESULT" --passed --attach "$FILE"
workriver task note "$T" --file "$NOTE"
workriver task add "$I" --kind gate --gate test --title "$TITLE" --blocks "$T" --file "$CHECK"
workriver finding note "$F" --file "$NOTE"
workriver task deliver "$T" --file "$SUMMARY"
```

For a review, replace the last command with this one; of a document, without --reviewed.

```sh
workriver task deliver "$T" --file "$SUMMARY" --reviewed "$SHA" --findings - <<'END'
[{"severity": "P2", "problem": "Empty input loses the header.", "impact": "The export cannot be read back.",
  "where": ["src/export.rs:41"], "suggestion": {"decision": "accept", "reason": "One line fixes it."}}]
END
```
