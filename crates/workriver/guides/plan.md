Read the base and worktrees paths from `workriver brief`. Clone a remote repository at its base if it is empty. Every task is on a line, research, design and a gate too: add the line first, with a branch name. If the project has no repository, ask the user to add one: only the user can. Use feat/, fix/, chore/ or spike/ (unmerged work like research). Create the branch and worktree with git worktree add from its base; line add only records them. When adding a task, use --after to name each task whose result it builds on, even if already delivered, because you cannot set the order later. Name the versions a task works from with --input; find them with `output list`. Ask the user to run a command only in a gate with the command in a code block with full paths; a message to the user does not ask for that. When a task under way needs the user, its worker or you put that gate before it with --blocks, and the answer goes to the worker. What changes a task goes on it as a task note (`workriver guide task`), never only in a message. Assign every implement task to a worker you start. Use a harness name from `workriver brief`. An idle worker uses memory. Stop a turn with its generation and turn, close a start with its generation, or resume a stopped worker. A closed worker cannot be resumed.

Kinds of task: implement changes code. research answers a question. design says how it will be done. tests checks work and can write findings. review reads a commit or a document and writes findings; its reviewer is code-review, security-review or architecture-review. A gate is the user's: deploy is a step, test a try, decide confirms a design or another choice. When a decide gate asks which, give it two to eight --option ID=LABEL, and --require-note ID for one that needs a reason; workriver adds Other. Add what follows after the answer. To change a document, add a task with --revises naming the version to change. To review one, name its version with --reviews; it takes no commit. With code, --reviews names the task. Make a gate about a document once it is delivered. The user's answer is an output too. While the gate is open, the user may discuss the document with its worker: keep that worker.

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
