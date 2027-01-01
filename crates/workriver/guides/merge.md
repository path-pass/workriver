If the user asked to check the candidate, wait for the user to answer the gate done before requesting a merge. Close the line with a handoff and request a merge of the candidate commit. On “merge now”, do as the repository's agent instructions say (a PR first, CI), or else fetch the target branch, merge that commit and push. Record the actual commit and method on success.

```sh
workriver line close "$L" --file "$HANDOFF"
workriver merge request "$L" --branch "$B" --sha "$SHA"
workriver merge done "$Q" --sha "$ACTUAL" --how fast_forward
```

On failure, of the push too, use this instead of merge done:

```sh
workriver merge failed "$Q" --file "$REASON"
```

Before waiting for or checking anything after a merge (a deployment, the live site), add a task for yourself with --after the merged change's last gate, else its last task. Start, do and deliver it; only then finish. Steps of seconds (a push, opening a PR) get no task.

```sh
workriver task add "$I" --line "$L" --kind tests --after "$GATE_OR_TASK" --title "$TITLE" --file "$CHECK"
workriver task start "$T"
workriver task deliver "$T" --file "$SUMMARY"
```

To finish, settle the tasks, close or drop open lines, wait for the user to answer the pending approvals, close workers and, once told they are closed, remove the lines' worktrees (git worktree remove, never forced; `workriver brief` says what to save first), resolve or withdraw merge requests and provide a handoff naming any worktree left. If a denial card still waits, try again at the next prompt.

```sh
workriver team finish "$I" --file "$HANDOFF"
```

Finishing the team ends your work: workriver then closes you. Do nothing after it. If more work reaches you before that, ask the manager to open the intent again. Once a message says it is open, add the new tasks, with new workers under new names, and finish again. Reuse a reopened line's worktree, or remake it from its branch.
