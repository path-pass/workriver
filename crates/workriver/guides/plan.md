Read the base and worktrees paths from `workriver brief`. Clone a remote repository at its base if it is empty. Use feat/, fix/, chore/ or spike/ for a branch. Make a line's branch and worktree yourself with git worktree add from its base; line add only records them. A spike cannot be merged. Use --after for a dependency. A gate is for the user. Ask the user to run a command only in a gate with the command in a code block with full paths; a message to the user does not ask for that. What changes a task goes on it as a task note (`workriver guide task`), never only in a message. Assign every implement task to a worker you start. Use a harness name from `workriver brief`. An idle worker uses memory. Stop a turn with its generation and turn, close a start with its generation, or resume a stopped worker. Choose the action that fits. A closed worker cannot be resumed.

```sh
workriver line add "$I" --title "$TITLE" --repository "$R" --branch "$B" --base "$BASE_BRANCH" --worktree "$DIR"
workriver task add "$I" --line "$L" --kind implement --title "$TITLE" --file "$JOB"
workriver agent start "$I" "$NAME" --harness "$HARNESS_NAME" --dir "$DIR"
workriver task assign "$T" "$A"
workriver task add "$I" --kind gate --gate test --title "$TITLE" --after "$REVIEW" --file "$CHECK"
workriver agent show "$A"
workriver agent stop "$A" --generation "$G" --turn "$N"
workriver agent close "$A" --generation "$G"
workriver agent resume "$A"
```
