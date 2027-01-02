# next: the product-path test case, in words

**Status: written as one Playwright spec, `frontend/web/case/`; it passes all 21 steps in
Chromium and in WebKit (2026-12-24, section 7).** The user's decision of 2026-12-13: one
fixed end-to-end case through the product's own entries, written down first; the work
follows the case, and progress is reported as the step it reaches. Every value below is
fixed; a value the designs do not give is an open point (section 6), never the implementer's
choice.

## 1. The rules of the case

1. **The product build only.** The release build of `workriver`, without the features
   `dev` and `testing`; no seed, no generated rows, no development daemon.
2. **The user acts on the page**, through Playwright, by a control's role and visible
   name; and once on a terminal, where the design puts the act (step 3, services.md 4.2).
3. **An agent acts only through the agents' command line** (agents-cli.md 2), run by the
   scripted harness under a real sidecar, started by the real machine service.
4. **The test never** calls an inner function, opens or writes the database, sends a
   request with an agent's token, or posts as an agent. It reads the page and, at step 20,
   its own git repository. No step needs a read of the API: the page shows all it checks.
5. **One test double: the harness executable.** The machine finds it as `claude`
   in step 5. Why only it: it is the one part that is not workriver's (sidecar.md 5B is
   the boundary the adapter reads); a real model is paid, slow and does not do the same
   thing twice, and the steps would stop being fixed; every part of workriver (page,
   page service, data service, machine service, sidecar, Claude adapter, command line)
   is the product's own and runs as shipped. A stand-in for a model behind the real
   `claude` (accept.md 3, dry mode) would also be fixed, but needs the pinned `claude`
   installed and tests the vendor's CLI, which Z1 does with real models.
6. **Ids are never written in the script.** The machine id comes from the file
   `init` writes in step 1. Other ids are read from what the product prints
   to the agent: the head of a message given to it (agents-cli.md 5.2), `workriver
   brief` (6) and the one line a write prints (3, rule 1). The page is checked by the
   display names a fresh database gives: `i1`, `i1#1`, `i1#2`, `i1#3` (page.md 3.4).
7. **Timeouts.** A page step: 10 s. A step that waits on an agent's turn: 60 s. The whole
   case: 10 min. A step's limit holds for the commands it runs too: at it they are ended. A
   step that fails stops the case; the report names its number. While a step waits for a
   fact of an agent's turn, an agent's line that says "stopped", or a start after the first,
   fails it at once, with which of the two it is and that line's text: workriver starts a
   stopped agent again, so the word may be gone before it is drawn; the count stays. The
   lines are read in a second browser of the user's, signed in on its own, with no
   conversation open: an open one would read the messages that steps 13 and 22 count.

## 2. The fixture

`T` is a new temporary directory of the test. Everything is inside it; `HOME` is `T/home`
for every process the test starts, its helper commands among them, each with no more of an
environment than `HOME`, `TMPDIR` (`T/tmp`), `PATH`, `SHELL` and what the command itself is
told (the commit's author and dates); nothing of the user's machine is read. The browser is
not one of them: Playwright starts it (section 7). `T` is made in step 1. At the end, also
of a case that failed there, all that was started is ended and `T` is removed; what cannot
be ended is named, and `T` kept.

| What | Value |
|---|---|
| Data directory | `T/data`, made by `workriver init` |
| `T/data/workriver.json` (O1–O3) | One JSON object as in services.md 10, with a fresh `machine_id`, `machine_name` `case-host`, `socket` the absolute path of `T/data/api.sock` and `page_port` the free port below. No ssh address or harness |
| Account (O4) | name `case`, password `river-case-2026` |
| The repository | `T/src/notes`, a git repository, branch `main`, one commit: file `notes.txt` = `one` and a line break; message `Start notes`; author and committer `Case <case@example.invalid>`, both dates `2026-01-01T00:00:00Z` |
| The harness | `T/bin/claude`, the stand-in of section 3, executable, with `T/bin` first on the login shell's `PATH` (the case's `SHELL`); `--version` prints `2.1.340 (Claude Code)` |
| The browser | Playwright's Chromium and its WebKit, the whole case in each; locale `en-US`, 1440 × 900. WebKit by the manager's ruling: the client's shell is the system's WebKit, so a fault only there is a fault of the client |
| Port | A free page port chosen for the run and given to `init` (O1) |

## 3. The scripted harness

**Its protocol** is Claude Code's in print mode as the adapter reads it (sidecar.md
5B.1): it answers `initialize` with success, `claude_code_version` `2.1.340` and a
`models` list with `default`; for each `user` frame it writes `command_lifecycle`
`started` with that frame's uuid, one text block (`content_block_start`, then its
`assistant` frame), and at the end one `result` `success` with the fields 5B.1 names.
It reports each command it runs as one `Bash` tool use and its result. It runs commands
itself, with the environment it was given (agents-cli.md 4), with `/bin/sh -c`.

**How it knows what to do.** At each prompt it first runs `workriver brief` and reads its
role from the first line (`the manager of`, `the teamlead of`, `a worker of`: O5). Then
it takes the first rule of its role whose *when* matches the prompt's head line. A prompt
that matches no rule (a handoff, a merge's result, a delivery's notice): it runs only
`brief` and ends the turn with the text `no rule`. It keeps nothing between turns: a
`$X` is read in the same turn, from the brief, the head or a line a command printed.
Every `git` command is run with `-c user.name=Case -c user.email=case@example.invalid`.
The one text block of a turn that matched a rule is the rule's name. A command that fails is
reported as an error result; the stand-in then writes the command and its output to stderr
and exits 1 (O16).

**Holds** (O15). Five states the page must show are ended by an agent's next command, so a
page that draws late could miss them. There the stand-in reads a named pipe under `T/holds`
and goes on when the test, having seen the state, writes to it. Only the test releases a
hold, never a time, and does not wait for the stand-in to be there. A state that does not
show fails its step by rule 7's limit, and the stand-in is ended with the run.

| Hold | Where | The state seen first | The product's deadline over it |
|---|---|---|---|
| `teamlead` | The teamlead's process, before it answers `initialize` | Step 10, "Waiting to start" | The launch's, 120 s (`agents/sidecars/mod.rs`, `launch`); step 10's 60 s ends first |
| `L1` | Before L1's first command | Step 10, "Under way" | None on a running turn; step 10's 60 s, then step 11's |
| `L3` | Before L3 asks the user | Step 15, no number: nothing waits for the user | As L1: step 15's 10 s, then step 15a's 60 s |
| `L3a` | Before L3a asks for the merge | Step 15a, no number: the answer stands | As L1: step 15a's 60 s, then step 16's |
| `M1` | Before M1's command | Step 18, "requested" | As L1: step 18's 60 s, then step 19's |
| `M2` | Before M2's first command | Step 20, "Finished, with the manager" | As L1: from step 20 to step 22, 60 s each |

The first test of `second-machine.case.ts` has no hold: its script runs its first command as soon as it has its
first message, so it also shows that a start is recorded before that ([sidecar.md](sidecar.md) 3.4).
It therefore waits for no state that an agent's next command ends ("Under way"): the first it asks
of the page is "Needs you", which only the user ends.

**Its second test is the code of two machines** ([machines.md](machines.md) 5; page.md 5.1b and
5.2), on the same start: one repository by an `ssh://` address and an intent on each machine, so
each team clones it. On one computer the address stands for a bare repository
(`url.<path>.insteadOf` in each machine's own home), and git there is given no ssh to run. Its
steps, each with rule 7's limit and none with a pause: the commits of both, in the code and on
their tasks; newer code while the page is read; the second machine cut off, a commit made
meanwhile, and back; a line merged and closed; the second machine's clone removed and made anew;
the second machine removed. The worker is led there by the user's messages, one commit for each
"Add FILE.", and `W2` holds it before that commit: what the page showed of the code before it is
seen first.

**Manager**

- **M1**, when the head has `about merge_request` (the request's message; O6): `workriver
  chat post --intent $I --thread $ROOT --to teamlead --text 'merge now'`.
  `$I` comes from the head's `--intent` and `$ROOT` is the request message's id.
  **Not yet in the case**: the scripted manager still posts to the channel.
- **M2**, when the text is `The team is closed: the intent can be done.`: `workriver
  intent done $I --text 'Second line merged.'`, then `workriver chat post --project $P
  --to human --text 'i1 is done: notes.txt has its second line.'`. `$P`: the brief's
  project id (O5).

**Teamlead**

- **L1**, when the text is `This intent is delegated to you.`: from the brief, `$I` (its
  intent), `$R` (the repository `"notes"`), `$BASE` and `$WT` (its base and worktrees
  places, agents-cli.md 6). Then, in order:
  1. `git -C $BASE worktree add $WT/second-line -b feat/second-line main`
  2. `workriver line add $I --title 'Second line' --repository $R --branch
     feat/second-line --base main --worktree $WT/second-line` → `$L` (`line ID open`)
  3. `workriver task add $I --kind implement --title 'Add the second line' --line $L
     --text 'Append the line two to notes.txt and commit it.'` → `$T1`
  4. `workriver task add $I --kind gate --title 'Read notes.txt' --line $L --after $T1
     --text 'Open notes.txt on the branch feat/second-line and pass if it ends with two.'`
     → `$T2`
  5. `workriver agent start $I w-impl --harness claude --dir $WT/second-line` → `$W`
  6. `workriver task assign $T1 $W`
- **L2**, when the head is `from agent $W (worker)` (its delivery note): `workriver agent
  close $W --generation $G`. `$G`: `workriver agent show $W`'s `generation G`
  (agents-cli.md 2.4).
- **L3**, when the head is from workriver about a gate task and `workriver task show` says it
  was answered done and names no commit (O6): `workriver chat post --intent $I --ask 'Keep the
  branch after the merge?' --option 'Keep it' --option 'Delete it'`.
- **L3a**, when the head is from the user and the text is that question, quoted, and `Delete it`: `$L`
  the brief's open line; `$S` = `git -C $WT/second-line rev-parse HEAD`; `workriver task add $I --kind gate --gate merge
  --title 'Add the second line' --line $L --commit $S --text 'notes.txt has its second line.'`
- **L4**, the same of a gate that names a commit, `$S`: `workriver line close $L --text
  'notes.txt has its second line.'`, unless the line is closed already; `workriver merge request
  $L --branch feat/second-line --sha $S`.
- **L5**, when the head is from the manager and the text is `merge now`: `$Q` and `$S`,
  the brief's requested merge request and its sha. `git -C $BASE merge --ff-only $S`;
  `workriver merge done $Q --sha $S --how fast_forward`; `git -C $BASE worktree remove
  $WT/second-line`; `workriver team finish $I --text 'notes.txt has its second line,
  merged by fast-forward.'`

**Worker**

- **W1**, when the head has `about task` and the first line of the text is `Assigned to you.`: `$T` from
  the head; it works in its own folder (`--dir`). `workriver task start $T`; `printf
  'two\n' >> notes.txt`; `git add notes.txt`; `git commit -m 'Add the second line'`; `workriver task evidence $T
  --command 'grep -c . notes.txt' --result 2 --passed`; `workriver task deliver $T --text 'Added
  the line two to notes.txt.'`

The repository is a local path (data.md 6.1, `repository`: its base is the path itself), because a remote
must be a URL whose scheme is not `file` (`projects/mod.rs`, `bad_source`) and one
computer has no ssh server; so nothing is pushed, and the merge is in `T/src/notes`.

## 4. The steps

Each step: **who** · the act · then visible · (a proof where the page cannot show it) ·
timeout · the unit that makes it pass (the cutover plan, with the coverage check's RX, Z0
and P8) · implementation notes. Section 7 gives the last step reached. A control named in
the design only in Chinese, or not at all, is marked [O8].

1. **Test** · makes `T`, the repository and the stand-in. Runs
   `workriver init --data T/data --name case-host --page-port <free port of the run>`
   · checks the file path and the next command, reads `machine_id` from the file
   · 10 s · L1.
2. **Test** · starts `workriver serve --data T/data` and `workriver machine --data T/data`
   in either order. Each reads the file. `serve` registers `case-host` once (services.md 10)
   · the page's address shows the sign-in form (page.md 11) · 10 s · L1 (the two services),
   C3 (the password form).
3. **User, on a terminal** · `workriver account password case --data T/data`,
   typing `river-case-2026` twice (services.md 4.2, O4) · exits 0 · 10 s · C3.
4. **User** · on the sign-in form types `case` and `river-case-2026` into the account's
   name and password and signs in (page.md 11; [O7]) · middle "Add your first project",
   right "Pick a project on the left." (page.md 11) · 10 s · C3, Z0.
5. **User** · opens "Add a project" on the empty screen, checks that the dialog
   says to add a harness on the machine first, and cancels. Opens the footer's
   "machines" (page.md 4, "机器" [O8]) · one card, `case-host`.
   No harness is named in a configuration file or registered at start. On that card the
   user opens "add harness" and ticks Claude Code, leaving Codex unticked. The
   machine finds and shows each ticked harness's path and version: `T/bin/claude`,
   `2.1.340`. The user confirms. Only then is the harness recorded and listed in the
   card's table (page.md 6.2) · 10 s · L1 (X13; the machine's own row, O13) · *today*: the
   data service makes its own machine's row at first start. The card's dialog
   (`machines/AddHarness.tsx`) checks and adds through W33.
6. **User** · "＋" of the project list ("添加项目" [O8]): title `Case notes`, manager's
   harness `claude`, teamlead's harness `claude`, no models (data.md 6.1; the form [O8]) ·
   checks that Add will start the manager, then chooses Add. The new project
   `Case notes` is selected. Level two shows the manager's line and "no intents
   started yet" (page.md 6.1) · 10 s · page W1.
7. **User** · the project's "⋯" → project settings → repositories → add (page.md 4, 10 W3; [O9]):
   name `notes`, a folder on `case-host`, `T/src/notes` · listed with its folder · 10 s ·
   page W3 · uses the local row made at step 2.
8. **workriver** · the manager started at step 6 is running (X12, O10) · its line, on level
   two's head and in "manager": "idle since …" (page.md 5.3 row 15) · 60 s · L1 (the start
   through the machine service), C2 slice 1 (its guide), RX (first launch).
9. **User** · the intent list's "＋" (page.md 4, W8; its name [O8]): title `Second line`,
   goal `Add the line two to notes.txt.`, size `S`, teamlead `claude` · a row `i1` `Second
   line` `S`, "Draft", "no machine yet" ("还没有机器" [O8]) · 10 s · page W8, P8 (size),
   W1 (the word from the service).
10. **User** · `i1`'s "⋯" → "delegate to a machine", `case-host`, confirmed once
    (page.md 4, 10 W12; [O8]) · on delegation workriver writes to the teamlead in
    `i1`'s channel: "This intent is delegated to you." (agents-cli.md 5.2), folded by default:
    the user turns on "Shown: agent → agent, workriver → agent", reads it and turns it off. The teamlead
    gets it at its first start. "Waiting to start", then "Under way", `case-host` at the
    line's right end (README 5.2; page.md 4) · 60 s · L1 (launch), RX (X1), R4 (notice), W1 (state).
    The consumer runs X1, X17 and X3.
11. **Teamlead** · rule L1 · `i1`'s flow: nodes `i1#1` "Add the second line" and `i1#2`
    "Read notes.txt" (a double frame), an edge between them, the gate and the edge each in
    its colours of before or after the delivery of step 12, and so the line key:
    `feat/second-line`, `notes`, working or already waiting (page.md 5.1); in the channel the
    card "i1#1 implement: Add the second line", "assigned to w-impl" (page.md 8.1) · 60 s ·
    C2 slices 2 to 4 on L3.
12. **Worker** · rule W1 · the card "i1#1 delivered by w-impl" with its note; `i1#1` in
    water (page.md 8.1, 5.1) · 60 s · C2 slice 4.
13. **workriver** · makes `i1#2` wait (X17) · `i1`: "Needs you" and the number 1, and 1 on
    `Case notes` on level one (page.md 4); `i1#2` violet, its line waiting; "needs you" lists
    the gate (page.md 7.2; opened before its own read has the row it says "1 new", which the user
    presses; so also in steps 16 and 22) · 60 s · RX (X17), W1.
14. **Teamlead** · rule L2 · in `i1`'s agents, `w-impl`: "closed by its teamlead"
    (page.md 5.3 row 6) · 60 s · C2 slice 4.
15. **User** · `i1#2`'s page, from its row: "OK" (page.md 5.1a, 5.4) · "answered: OK" (page.md 9); the
    numbers gone · 10 s · page W26.
15a. **Teamlead** · rule L3 · `i1`: "Needs you" and the number 1; "needs you": "teamlead asks" and the
    question (page.md 7.2). **User** · the row, which opens its page with the two options; "Delete it",
    "Answer" (page.md 5.4, 8.4) · the page has the answer; the row and the number gone. That the answer reached the teamlead is step 16: rule L3a starts from it · 60 s.
16. **Teamlead** · rule L3a · `i1`: "Needs you" and the number 1; "needs you": `i1#3`, "Merge",
    its commit; its page: `feat/second-line` into `main`, the whole commit, "the head of its
    branch, as last copied", "no review of this commit", and apart the teamlead's words
    (page.md 5.1a, 5.4, 7.2) · 60 s · C2 slice 4.
17. **User** · `i1#3`'s page: "Yes" (page.md 5.1a) · the answer "Yes"; the number gone ·
    10 s · page W26.
18. **Teamlead** · rule L4 · the project's "merges": one request, `notes`,
    `feat/second-line`, its commit, "no review of this commit"; then `i1`'s flow, opened
    again, the line key: closed, "requested" (page.md 6.1, 5.1) · 60 s · C2 slice 4.
19. **Manager** · rule M1 · in the merge request's thread the manager's "merge now" to the teamlead
    (page.md 7.1) · 60 s · C2 slices 3 and 5.
20. **Teamlead** · rule L5 · "merges": "merged <commit> (fast-forward)" (page.md 6.1; the
    page cuts the commit to 8 characters, O12); `i1`: "Finished, with the manager" (README
    5.2) · (`git -C T/src/notes log -1 --format=%s main` prints `Add the second line`;
    `notes.txt` is `one`, `two`) · 60 s · C2 slice 4, W1.
21. **workriver** · closes the finished team's teamlead (X3) · the teamlead's line
    "closed by workriver". Once the team is closed, workriver writes to the manager in
    `i1`'s channel: "The team is closed: the intent can be done." (agents-cli.md 5.2), read
    with the switch as in step 10 ·
    60 s · RX (X3), R4 (notice).
22. **Manager** · rule M2 · `i1` under "ended (1)", "Done" (page.md 4; README 5.2); the
    project channel has the manager's message to the user; `Case notes` shows 1 · 60 s ·
    C2 slice 5.
23. **User** · opens the project channel and reads the message (W24) · the number gone;
    in `i1`'s agents both closed, neither "processes are still running" (page.md 5.3 rows
    5, 6) · 10 s · page.

## 5. The rehearsal on three instances

The same steps and script (machines.md 12.2; the plan's Z1 (b)). What changes:

- **Machines.** `A`, always-on: the data service, its own machine service, the manager
  (U23). `B` and `C`, working machines: after step 5 the user adds each with "+ machine"
  (page.md 6.2, W7) and writes its three lines (machines.md 4); both cards say
  "connected". The user repeats step 5 on each card.
- **The repository** is a bare repository on `A`, an `ssh://` URL, with the same first
  commit: the teamlead clones its base and pushes (data.md 6.1; a sentence of the `plan`
  guide, O14). Rule L1 begins with `git clone <the URL> $BASE` when `$BASE` is empty;
  rule L5 adds `git -C $BASE push origin main` before `merge done`.
- **Who is where.** `i1` is delegated to `B`: its teamlead and `w-impl` run on `B`. A
  second intent `i2`, the same steps with `three` for `two` and `third-line` for
  `second-line`, is delegated to `C` (O11).
- **Added.** While `i2#1` runs, `C`'s machine service is stopped for 3 minutes: `i2`
  "Cut off", "needs you" a machine cut off (README 5.2; page.md 7.2); started again, `i2`
  goes on. `i2`'s push after `i1`'s merge is refused: its teamlead records `merge failed`,
  takes the new `main` in and asks the user about that commit, and then for its merge, again
  (README 5.6; O11).

## 6. Open points and decisions

O1–O3 and O13 follow the L1 plan the user confirmed on 2026-12-14.

| # | Question | Recommendation or decision |
|---|---|---|
| O1 | File and port | `init` writes the run's own port. The user chose 47820 for the product default (services.md 10) |
| O2 | Who supplies the id | `init` writes a new UUIDv7. Both services refuse a missing id and neither writes the file |
| O3 | That machine's name (data.md 6.1 `machine.name`) | `init --name case-host` sets `machine_name` in the file |
| O4 | `workriver account password`: how the name is given; services.md 4.2 asks "on that terminal", which a test has only through a pseudo-terminal | A name argument; the test drives it through a pseudo-terminal |
| O5 | The brief's first line for the manager and the worker; where it prints the project's id, a repository's base and worktrees, a merge request's id and commit (agents-cli.md 6 gives the teamlead's skeleton only) | C2 fixes the four first lines; the script reads them |
| O6 | What an agent is given for a merge request (its `about` kind's spelling), for a gate answered, and what `task show` prints of a gate's answer (agents-cli.md 5.2 fixes the notices of steps 10 and 19, not these details) | C2 slice 1 fixes the three sentences |
| O7 | The sign-in form's words (page.md 11: "the account's name and password") | “Account name”, “Password”, “Sign in” |
| O8 | English words the design gives only in Chinese or not at all: "添加项目", "机器", "还没有机器", the intent list's "＋", the row's "⋯", W12's confirmation, and the fields of W1 (none in page.md; data.md 6.1 needs a title and two harnesses) and of W8 | The en dictionary's words today: "Add a project" (Title, Manager, Teamlead, Harness, Model, "Add"), "Machines", "New intent", "Actions of i1", "Delegate", "Delegate" |
| O9 | The repository form's words and where a local path's machine is picked | Today's: "Add a repository", "A folder on a machine", "Machine", "Folder" |
| O10 | No unit names X12 for the product: RX is X1, X2, X17, X3 | It runs already; RX's acceptance includes step 8 |
| O11 | The rehearsal's second intent and its refused push are not in machines.md 12.2 | Added to Z1 (b) |
| O12 | Step 20's short commit: page.md 5.1 shows 7 characters ("merged a91e3b4"), the page draws 8 | The case reads the commit's first 8; page.md's example corrected |
| O13 | When the local row is made | In L1, at the first start of `serve`. Steps 5 and 7 use the row even before a machine joins over ssh |
| O14 | Nobody clones a remote repository's base (the coverage check, B.2) | C2's `plan` guide gets its sentence; the script clones |
| O15 | Steps 10, 15, 18 and 20 check states that an agent's next command ends | Decided by the manager, 2026-12-23, as recommended: the stand-in holds at `teamlead`, `M1` and `M2` until the test has seen the state (section 3, Holds). The fourth hold, `L1`, for step 10's "Under way", was added in writing the case and accepted by the manager, 2026-12-23: the same kind. The fifth, `L3`, for step 15's number gone, came with the merge gate |
| O16 | The text of a turn that matched a rule, and what a failed command does | Decided by the manager, 2026-12-23, as recommended: the rule's name; an error result, stderr and exit 1. With it, by the manager, the stop at a line that says "stopped" (rule 7). That a start after the first counts as a stop was added in writing the case and accepted by the manager, 2026-12-23; the failure says which of the two it is |
| O17 | Step 13's number. One waiting gate counted twice in the build: as the gate, and as its own card, an unread message to the user (`work/posts.rs` `gate_waits`, `views/needs.rs` `counts`); "needs you" listed it twice too. page.md 4 and 7.2 name both kinds and do not say whether a gate's own card is one | Decided by the manager, 2026-12-23: once, as the gate. The number is how many things wait for the user, and a gate's own card is not a second thing. The case expects 1, and the build counts 1 since the cards of a waiting gate and of a pending approval carry no recipient |

Decided by the manager, 2026-12-23, on step 8: it is written the simpler way, with nothing
less checked: the page on which the user's other browser signed in is itself the one that
watches the manager, and both checks of "idle" stay.

## 7. Step, unit, state today

**The case passes, as written, in Chromium and in WebKit**: its 23 steps on 2027-01-01, once in each; the
21 it had before the merge gate (steps 16 and 17) on 2026-12-24, on the release build of 191cb067 (the long-lived branch at ec2f3fcf merged in), five runs in a row in
each; and once more in each on that day, after workriver's messages to agents became folded by
default (steps 10 and 21 read theirs with the switch). The differences from the design listed here before (the size, the state words, the
number at a waiting gate, the answer's words) are gone.

How it is run, from `frontend/web` (the binary holds the built page):

```
pnpm build
cargo build --release -p workriver --bin workriver --no-default-features
pnpm exec playwright test -c case/case.config.ts
```

Playwright starts each browser with a new profile in a temporary folder, removed when it
ends, so none of the user's browser data is in it; the browser's process keeps the
environment the command is run in. The case is no part of `pnpm e2e`, whose tests
need the development build. CI's `product` job runs it, in both browsers and in the page tests' image,
on the file that `product.sh PATH` leaves once it has checked it (code.md section 6).

The three-agent restart with the product binary is an internal control. It
supplies records directly and does not count as step 8 or step 10.

| Step | Unit | State |
|---|---|---|
| 1 fixture, configuration | L1 | Passes |
| 2 the product's entries and sign-in form | L1, C3 | Passes |
| 3 account password | C3 | Passes |
| 4 sign in | C3, Z0 | Passes |
| 5 the machine and its harness | L1, O13 | Passes |
| 6 add a project | page W1 | Passes |
| 7 add the repository | page W3 | Passes |
| 8 the manager starts | L1, C2 s1, RX | Passes |
| 9 new intent | page W8, P8, W1 | Passes |
| 10 delegate, team starts | L1, RX, R4, W1 | Passes |
| 11 lines, tasks, a worker | C2 s2-4, L3 | Passes |
| 12 the worker delivers | C2 s4 | Passes |
| 13 the gate waits | RX (X17), W1 | Passes |
| 14 the worker closed | C2 s4 | Passes |
| 15 the gate answered, in its panel | page W26 | Passes |
| 15a a question asked and answered | page.md 8.4 | Passes |
| 16 the merge asked of the user | C2 s4 | Passes |
| 17 the user's yes, in its panel | page W26 | Passes |
| 18 line closed, merge asked | C2 s4 | Passes |
| 19 merge now | C2 s3, s5 | Passes for the channel post. The thread reply is not yet tested |
| 20 merged, team finished | C2 s4, W1 | Passes |
| 21 the teamlead closed, notice | RX, R4 | Passes |
| 22 intent done | C2 s5 | Passes |
| 23 read, all closed | page | Passes |
