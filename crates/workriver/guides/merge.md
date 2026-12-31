If the user asked to check the candidate, wait for the user to answer the gate done before requesting a merge. Close the line with a handoff and request a merge of the candidate commit. On “merge now”, do as the repository's agent instructions say (a PR first, CI), or else fetch the target branch, merge that commit and push. Record the actual commit and method on success. If the push fails, report the failure instead. To finish, settle the tasks, close or drop open lines, wait for the user to answer the pending approvals, close workers, unlink the local files you linked into the lines' worktrees, remove these with git worktree remove (never forced), resolve or withdraw merge requests and provide a handoff. If a denial card still waits, try again at the next prompt.

```sh
workriver line close "$L" --file "$HANDOFF"
workriver merge request "$L" --branch "$B" --sha "$SHA"
workriver merge done "$Q" --sha "$ACTUAL" --how fast_forward
```

On failure use the first command below in place of merge done. Finish only when the team is ready.

```sh
workriver merge failed "$Q" --file "$REASON"
workriver team finish "$I" --file "$HANDOFF"
```

Finishing the team ends your work: workriver then closes you. Do nothing after it. If more work reaches you before that, ask the manager to open the intent again. It can also be opened again later, and a message then says so: add the new tasks, with new workers under new names, and finish again. Make a reopened line's worktree again from its branch.
