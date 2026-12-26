Name the task under review and the reviewer; without one it is a code review. For a blind review create a new worker with the assignment. Use a harness name from `workriver brief`. Read the delivered review with `workriver task show "$REVIEW" --full`. A chat reply does not count. Accept, reject or defer each finding. Link a fix to an accepted finding. For the user's check of a change, make a gate after the review.

```sh
workriver task add "$I" --kind review --reviewer security-review --reviews "$T" --blind --title "$TITLE" --file "$JOB"
workriver task assign "$REVIEW" --new "$NAME" --harness "$HARNESS_NAME" --dir "$DIR"
workriver task show "$REVIEW" --full
workriver finding decide "$F" accept
workriver task add "$I" --kind implement --cause "$F" --title "$TITLE" --file "$FIX"
```
