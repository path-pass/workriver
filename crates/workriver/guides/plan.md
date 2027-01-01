Read the base and worktrees paths from `workriver brief`. Clone a remote repository at an empty base. Every task is on a line, research, design and a gate too. If the project has no repository, ask the user to add one: only the user can. Add the line first. Branch prefixes are feat/, fix/, chore/ or spike/ (never merge, e.g. research). Create the branch and worktree with git worktree add from its base; line add only records them.

When adding a task, use --after to name each task whose result it builds on, even if already delivered, because you cannot set the order later. --after sets order only, giving workers nothing to read. Use --input to give workers the versions they need from `output list`. If a task under way must wait for another, drop it with a reason and add it again with --after (and --input for the document it follows) — the same worker may take it and the commits stay on the branch. When a task under way needs the user, or a question bears on it, you or its worker put the gate before it with --blocks, and --option if asking which. The worker gets the answer.

Ask the user to run a command only in a gate with the command in a code block with full paths. Record task changes as notes (`workriver guide task`), never by message alone. Assign every implement task to a worker you start. Choose harnesses from `workriver brief`. Idle workers use memory. Stop a turn with generation and turn, close with generation. Resume stopped workers, never closed ones.

Task kinds: implement changes code. research answers a question. design describes the approach. tests checks work and can write findings. review reads a commit or a document and writes findings; its reviewer is code-review, security-review or architecture-review. A gate is the user's: deploy is a step, test a try, decide confirms a design or another choice. For a decide gate asking which, give 2–8 --option ID=LABEL. Mark options needing reasons with --require-note ID. workriver adds Other. Add what follows after the answer. To change a document, name its version with --revises on the new task. For --reviews, name the document version (no commit) or the code task. Make a document's gate only after delivery. The user's answer is an output too. While the gate is open, the user may discuss the document with its worker: keep that worker.

```sh
workriver line add "$I" --title "$TITLE" --purpose "$PURPOSE" --repository "$R" --branch "$B" --base "$BASE_BRANCH" --worktree "$DIR"
workriver task add "$I" --line "$L" --kind implement --title "$TITLE" --file "$JOB"
workriver agent start "$I" "$NAME" --harness "$HARNESS_NAME" --dir "$DIR"
workriver task assign "$T" "$A"
workriver task add "$I" --line "$L" --kind design --title "$TITLE" --file "$JOB"
workriver output list "$I"
workriver task add "$I" --line "$L" --kind gate --gate decide --title "$TITLE" --input "$O" --file "$CHECK"
workriver task add "$I" --line "$L" --kind gate --gate decide --title "$TITLE" --file "$CHECK" --option now=Release --option wait=Wait --require-note wait
workriver task add "$I" --line "$L" --kind gate --gate test --title "$TITLE" --after "$REVIEW" --file "$CHECK"
workriver agent show "$A"
workriver agent stop "$A" --generation "$G" --turn "$N"
workriver agent close "$A" --generation "$G"
workriver agent resume "$A"
```
