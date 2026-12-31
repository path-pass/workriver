Name what is under review with --reviews: for code, the task; for a document, its version. Name the reviewer; without one it is a code review. For a blind review create a new worker with the assignment. Use a harness name from `workriver brief`. Read the delivered review with `workriver task show "$REVIEW" --full`. A chat reply does not count. Accept, reject or defer each finding, or say how it is to be fixed with revise; each needs its reason. A decision is made once: only the user changes it, and you are told in the review's thread. Then stop or adjust what was already handed out for it, and tell its agents. A deferred one waits until the user picks it: you are told which to do together, and they lead to work. Link a fix to an accepted or revised finding; one task may answer several: repeat --cause. What the fix must also meet is a note on the finding: whoever works on it is told. For the user's check of a change, make a gate after the review.

```sh
workriver task add "$I" --line "$L" --kind review --reviewer security-review --reviews "$T" --blind --title "$TITLE" --file "$JOB"
workriver task assign "$REVIEW" --new "$NAME" --harness "$HARNESS_NAME" --dir "$DIR"
workriver task show "$REVIEW" --full
workriver finding decide "$F" accept --text "$NOTE"
workriver finding decide "$F" revise --file "$NOTE"
workriver finding note "$F" --file "$NOTE"
workriver task add "$I" --line "$L" --kind implement --after "$REVIEW" --cause "$F" --title "$TITLE" --file "$FIX"
```
