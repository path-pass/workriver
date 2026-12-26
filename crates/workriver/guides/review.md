Name the task under review and the reviewer; without one it is a code review. For a blind review create a new worker with the assignment. Use a harness name from `workriver brief`. Read the delivered review with `workriver task show "$REVIEW" --full`. A chat reply does not count. Accept, reject or defer each finding, or say how it is to be fixed with revise. Link a fix to an accepted or revised finding. What the fix must also meet is a note on the finding: whoever works on it is told. For the user's check of a change, make a gate after the review.

```sh
workriver task add "$I" --kind review --reviewer security-review --reviews "$T" --blind --title "$TITLE" --file "$JOB"
workriver task assign "$REVIEW" --new "$NAME" --harness "$HARNESS_NAME" --dir "$DIR"
workriver task show "$REVIEW" --full
workriver finding decide "$F" accept
workriver finding decide "$F" revise --file "$NOTE"
workriver finding note "$F" --file "$NOTE"
workriver task add "$I" --kind implement --cause "$F" --title "$TITLE" --file "$FIX"
```
