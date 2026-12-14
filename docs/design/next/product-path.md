# next: the product-path test case, in words

**Status: the case in words; no spec is written yet.** The user's decision of 2026-12-13:
one fixed end-to-end case through the product's own entries, written down first; the
work follows the case, and progress is reported as the step it reaches. It becomes one
Playwright spec when its steps can pass. Every value below is fixed; a value the designs
do not give is an open point (section 6), never the implementer's choice.

## 1. The rules of the case

1. **The product build only.** The release build of `workriver`, without the features
   `dev` and `testing`; no seed, no generated rows, no development daemon.
2. **The user acts on the page**, through Playwright, by a control's role and visible
   name; and once on a terminal, where the design puts the act (step 3, services.md 4.2).
3. **An agent acts only through the agents' command line** (agents-cli.md 2), run by the
   scripted harness under a real sidecar, started by the real machine service.
4. **The test never** calls an inner function, opens or writes the database, sends a
   request with an agent's token, or posts as an agent. It reads the page and, at step 18,
   its own git repository. No step needs a read of the API: the page shows all it checks.
5. **One test double: the harness executable.** The machine finds it as `claude`
   in step 5. Why only it: it is the one part that is not workriver's (sidecar.md 5B is
   the boundary the adapter reads); a real model is paid, slow and does not do the same
   thing twice, and the steps would stop being fixed; every part of workriver (page,
   page service, data service, machine service, sidecar, Claude adapter, command line)
   is the product's own and runs as shipped. A stand-in for a model behind the real
   `claude` (accept.md 3, dry mode) would also be fixed, but needs the pinned `claude`
   installed and tests the vendor's CLI, which Z1 does with real models.
6. **Ids are never written in the script.** Every id is read from what the product prints
   to the agent: the head of a message given to it (agents-cli.md 5.2), `workriver
   brief` (6) and the one line a write prints (3, rule 1). The page is checked by the
   display names a fresh database gives: `i1`, `i1#1`, `i1#2` (page.md 3.4).
7. **Timeouts.** A page step: 10 s. A step that waits on an agent's turn: 60 s. The whole
   case: 10 min. A step that fails stops the case; the report names its number.

## 2. The fixture

`T` is a new temporary directory of the test. Everything is inside it; `HOME` is `T/home`
for every process the test starts; nothing of the user's machine is read.

| What | Value |
|---|---|
| Data directory | `T/data`, empty, made by the test |
| `T/data/workriver.json` (O1–O3) | One JSON object as in services.md 10, with `machine_id` `01939f5a-0000-7000-8000-00000000c0de`, `machine_name` `case-host`, `socket` the absolute path of `T/data/api.sock` and `page_port` the free port below. No ssh address or harness |
| Account (O4) | name `case`, password `river-case-2026` |
| The repository | `T/src/notes`, a git repository, branch `main`, one commit: file `notes.txt` = `one` and a line break; message `Start notes`; author and committer `Case <case@example.invalid>`, both dates `2026-01-01T00:00:00Z` |
| The harness | `T/bin/claude`, the stand-in of section 3, executable, with `T/bin` first on the machine service's `PATH`; `--version` prints `2.1.340 (Claude Code)` |
| The browser | Playwright's Chromium, locale `en-US`, 1440 × 900 |
| Port | The page service's, a free port the test writes in the file (O1) |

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

**Manager**

- **M1**, when the head has `about merge_request` (the request's message; O6): `workriver
  chat post --intent $I --to teamlead --text 'merge now'`. `$I`: the head's `reply:
  --intent`.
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
- **L3**, when the head is from workriver about the brief's gate task `$T2` and `workriver
  task show $T2` says it was answered pass (O6): `$L` the brief's open line; `$S` =
  `git -C $WT/second-line rev-parse HEAD`; `workriver line close $L --text 'notes.txt has
  its second line.'`; `workriver merge request $L --branch feat/second-line --sha $S`.
- **L4**, when the head is from the manager and the text is `merge now`: `$Q` and `$S`,
  the brief's requested merge request and its sha. `git -C $BASE merge --ff-only $S`;
  `workriver merge done $Q --sha $S --how fast_forward`; `git -C $BASE worktree remove
  $WT/second-line`; `workriver team finish $I --text 'notes.txt has its second line,
  merged by fast-forward.'`

**Worker**

- **W1**, when the head has `about task` and the text is `Assigned to you.`: `$T` from
  the head; it works in its own folder (`--dir`). `workriver task start $T`; `printf
  'two\n' >> notes.txt`; `git add notes.txt`; `git commit -m 'Add the second line'`; `workriver task evidence $T
  --command 'grep -c . notes.txt' --result 2`; `workriver task deliver $T --text 'Added
  the line two to notes.txt.'`

The repository is a local path (data.md 6.1, `repository`: its base is the path itself), because a remote
must be a URL whose scheme is not `file` (`projects/mod.rs`, `bad_source`) and one
computer has no ssh server; so nothing is pushed, and the merge is in `T/src/notes`.

## 4. The steps

Each step: **who** · the act · then visible · (a proof where the page cannot show it) ·
timeout · the unit that makes it pass (the cutover plan, with the coverage check's RX, Z0
and P8) · *today* on `next` at `7a26ddcd`, read in the code, not run. A control named in
the design only in Chinese, or not at all, is marked [O8].

1. **Test** · makes `T`, the repository, the configuration file, the stand-in · — · — ·
   10 s · L1 (the test writes all four settings before either service starts) · *today*: nothing reads a configuration file;
   the machine's id is a file the one process writes at its first claim (`dev/mod.rs:79`).
2. **Test** · starts `workriver serve --data T/data` and `workriver machine --data T/data`
   in either order. Each reads the file. `serve` registers `case-host` once (services.md 10)
   · the page's address shows the sign-in form (page.md 11) · 10 s · L1 (the two services),
   C3 (the form) · *today*: **fails here.** No product binary:
   the one executable is `workriver-next`, built only with `dev` (`Cargo.toml:94`,
   `bin/workriver-next.rs:2`); no `serve`, `machine` or `account` entry of the product.
3. **User, on a terminal** · `workriver account password`, given `case` and
   `river-case-2026` (services.md 4.2; O4) · exits 0 · 10 s · C3 · *today*: no password
   anywhere; sign-in takes a one-time code (`http/session.rs:164`).
4. **User** · on the sign-in form types `case` and `river-case-2026` into the account's
   name and password and signs in (page.md 11; [O7]) · middle "Add your first project",
   right "pick a project" (page.md 11) · 10 s · C3, Z0 · *today*: the page shows only the
   command `workriver open` (`SignInPage.tsx:38`).
5. **User** · the footer's "machines" (page.md 4, "机器" [O8]) · one card, `case-host`.
   No harness is named in a configuration file or registered at start. On that card the
   user opens "add harness" and ticks Claude Code, leaving Codex unticked. The
   machine finds and shows each ticked harness's path and version: `T/bin/claude`,
   `2.1.340`. The user confirms. Only then is the harness recorded and listed in the
   card's table (page.md 6.2) · 10 s · L1 (X13; the machine's own row, O13) · *today*: the
   data service makes its own machine's row at first start. The card's dialog
   (`machines/AddHarness.tsx`) checks and adds through W33. The browser test uses
   scripted programs. It does not establish this case with the real Claude Code.
6. **User** · "＋" of the project list ("添加项目" [O8]): title `Case notes`, manager's
   harness `claude`, teamlead's harness `claude`, no models (data.md 6.1; the form [O8]) ·
   level one: one row `Case notes`; clicked, level two and "no intents started yet"
   (page.md 6.1) · 10 s · page W1 · *today*: built ("Add a project", `Column.tsx:117`).
7. **User** · the project's "⋯" → settings → repositories → add (page.md 4, 10 W3; [O9]):
   name `notes`, a folder on `case-host`, `T/src/notes` · listed with its folder · 10 s ·
   page W3 · *today*: built (`ProjectSettings.tsx:139`), but refused while `case-host`
   has no row (`projects/mod.rs:217`).
8. **workriver** · starts the manager (X12, no start ever claimed; O10) · its line, on level
   two's head and in "manager": "idle since …" (page.md 5.3 row 15) · 60 s · L1 (the start
   through the machine service), C2 slice 1 (its guide) · *today*: X12 runs
   (`agents/mod.rs:1149`); the launch's guide is always empty (`sidecars/files.rs:141`).
9. **User** · the intent list's "＋" (page.md 4, W8; its name [O8]): title `Second line`,
   goal `Add the line two to notes.txt.`, size `S`, teamlead `claude` · a row `i1` `Second
   line` `S`, "Draft", "no machine yet" ("还没有机器" [O8]) · 10 s · page W8, P8 (size),
   W1 (the word from the service) · *today*: the form has no size (`acts.tsx:78`); the
   page maps the row's state alone (`projects/words.ts:21`).
10. **User** · `i1`'s "⋯" → "delegate to a machine", `case-host`, confirmed once
    (page.md 4, 10 W12; [O8]) · on delegation workriver writes to the teamlead in
    `i1`'s channel: "This intent is delegated to you." (agents-cli.md 5.2). The teamlead
    gets it at its first start. "Waiting to start", then "Under way", `case-host` at the
    line's right end (README 5.2; page.md 4) · 60 s · RX (X1), L1, W1 · *today*:
    delegation built (`acts.tsx:126`); X1 runs only
    in the seed (`work/mod.rs:645`, `dev/seed/mod.rs:661`); no notice; no 5.2 word.
11. **Teamlead** · rule L1 · `i1`'s flow: nodes `i1#1` "Add the second line" and `i1#2`
    "Read notes.txt" (a double frame), an edge between them; the line key
    `feat/second-line`, `notes`, open (page.md 5.1); in the channel the card "i1#1
    implement: Add the second line", "assigned to w-impl" (page.md 8.1) · 60 s · C2 slices
    2 to 4 on L3 · *today*: no agents' command line and no `GET /api/brief`; the routes
    exist (`http/team.rs:33`).
12. **Worker** · rule W1 · the card "i1#1 delivered by w-impl" with its note; `i1#1` in
    water (page.md 8.1, 5.1) · 60 s · C2 slice 4 · *today*: as step 11.
13. **workriver** · makes `i1#2` wait (X17) · `i1`: "Needs you" and the number 1, and 1
    on `Case notes` on level one (page.md 4); `i1#2` violet; "needs you" lists the gate
    (page.md 7.2) · 60 s · RX (X17), W1 · *today*: X17 runs only in the seed
    (`work/mod.rs:1266`).
14. **Teamlead** · rule L2 · in `i1`'s agents, `w-impl`: "closed by its teamlead"
    (page.md 5.3 row 6) · 60 s · C2 slice 4 · *today*: the route exists (`team.rs:55`).
15. **User** · `i1#2`'s card: "pass" (page.md 8.2) · "answered: pass" (page.md 9); the
    numbers gone · 10 s · page W26 · *today*: built (`chat/Gate.tsx`, `http/inputs.rs:72`).
16. **Teamlead** · rule L3 · the line key: closed, "requested"; the project's "merges": one
    request, `notes`, `feat/second-line`, its commit, "no review of this commit" (page.md
    5.1, 6.1) · 60 s · C2 slice 4 · *today*: routes exist (`team.rs:36`, `:49`).
17. **Manager** · rule M1 · in `i1`'s channel the manager's "merge now" to the teamlead
    (page.md 7.1) · 60 s · C2 slices 3 and 5 · *today*: the route exists (`chat.rs:43`).
18. **Teamlead** · rule L4 · "merges": "merged <commit> (fast-forward)" (page.md 6.1; the
    page cuts the commit to 8 characters, O12); `i1`: "Finished, with the manager" (README
    5.2) · (`git -C T/src/notes log -1 --format=%s main` prints `Add the second line`;
    `notes.txt` is `one`, `two`) · 60 s · C2 slice 4, W1 · *today*: the merges view is
    built (`Merges.tsx:74`); the routes exist (`team.rs:51`, `:33`).
19. **workriver** · closes the finished team's teamlead (X3) · the teamlead's line
    "closed by workriver". Once the team is closed, workriver writes to the manager in
    `i1`'s channel: "The team is closed: the intent can be done." (agents-cli.md 5.2) ·
    60 s · RX (X3 and the notice) · *today*: X3 has no code, only an
    inventory row (`access/inventory.rs:597`); `intent done` is refused while the
    teamlead runs (`work/mod.rs:616`).
20. **Manager** · rule M2 · `i1` under "ended (1)", "Done" (page.md 4; README 5.2); the
    project channel has the manager's message to the user; `Case notes` shows 1 · 60 s ·
    C2 slice 5 · *today*: the route and the fold are built (`intents.rs:39`,
    `Column.tsx:341`).
21. **User** · opens the project channel and reads the message (W24) · the number gone;
    in `i1`'s agents both closed, neither "processes are still running" (page.md 5.3 rows
    5, 6) · 10 s · page · *today*: built.

## 5. The rehearsal on three instances

The same steps and script (machines.md 12.2; the plan's Z1 (b)). What changes:

- **Machines.** `A`, always-on: the data service, its own machine service, the manager
  (U23). `B` and `C`, working machines: after step 5 the user adds each with "+ machine"
  (page.md 6.2, W7) and writes its three lines (machines.md 4); both cards say
  "connected". The user repeats step 5 on each card.
- **The repository** is a bare repository on `A`, an `ssh://` URL, with the same first
  commit: the teamlead clones its base and pushes (data.md 6.1; a sentence of the `plan`
  guide, O14). Rule L1 begins with `git clone <the URL> $BASE` when `$BASE` is empty;
  rule L4 adds `git -C $BASE push origin main` before `merge done`.
- **Who is where.** `i1` is delegated to `B`: its teamlead and `w-impl` run on `B`. A
  second intent `i2`, the same steps with `three` for `two` and `third-line` for
  `second-line`, is delegated to `C` (O11).
- **Added.** While `i2#1` runs, `C`'s machine service is stopped for 3 minutes: `i2`
  "Cut off", "needs you" a machine cut off (README 5.2; page.md 7.2); started again, `i2`
  goes on. `i2`'s push after `i1`'s merge is refused: its teamlead records `merge failed`,
  takes the new `main` in and asks again (README 5.6; O11).

## 6. Open points and decisions

O1–O3 and O13 follow the L1 plan the user confirmed on 2026-12-14.

| # | Question | Recommendation or decision |
|---|---|---|
| O1 | File and port | Decided in section 2 and services.md 10 |
| O2 | Who supplies the id | Whoever prepares the file writes the UUID first. Both services refuse a missing id and neither writes the file |
| O3 | That machine's name (data.md 6.1 `machine.name`) | `machine_name` in the file |
| O4 | `workriver account password`: how the name is given; services.md 4.2 asks "on that terminal", which a test has only through a pseudo-terminal | A name argument; the test drives it through a pseudo-terminal |
| O5 | The brief's first line for the manager and the worker; where it prints the project's id, a repository's base and worktrees, a merge request's id and commit (agents-cli.md 6 gives the teamlead's skeleton only) | C2 fixes the four first lines; the script reads them |
| O6 | What an agent is given for a merge request (its `about` kind's spelling), for a gate answered, and what `task show` prints of a gate's answer (agents-cli.md 5.2 fixes the notices of steps 10 and 19, not these details) | C2 slice 1 fixes the three sentences |
| O7 | The sign-in form's words (page.md 11: "the account's name and password") | C3 |
| O8 | English words the design gives only in Chinese or not at all: "添加项目", "机器", "还没有机器", the intent list's "＋", the row's "⋯", W12's confirmation, and the fields of W1 (none in page.md; data.md 6.1 needs a title and two harnesses) and of W8 | The en dictionary's words today: "Add a project" (Title, Manager, Teamlead, Harness, Model, "Add"), "Machines", "New intent", "Actions of i1", "Delegate…", "Delegate" |
| O9 | The repository form's words and where a local path's machine is picked | Today's: "Add a repository", "A folder on a machine", "Machine", "Folder" |
| O10 | No unit names X12 for the product: RX is X1, X2, X17, X3 | It runs already; RX's acceptance includes step 8 |
| O11 | The rehearsal's second intent and its refused push are not in machines.md 12.2 | Added to Z1 (b) |
| O12 | Step 18's short commit: page.md 5.1 shows 7 characters ("merged a91e3b4"), the page draws 8 | The case reads the commit's first 8; page.md's example corrected |
| O13 | When the local row is made | In L1, at the first start of `serve`. Steps 5 and 7 use the row even before a machine joins over ssh |
| O14 | Nobody clones a remote repository's base (the coverage check, B.2) | C2's `plan` guide gets its sentence; the script clones |

## 7. Step, unit, state today

| Step | Unit | Baseline on `next` at `7a26ddcd` |
|---|---|---|
| 1 fixture, configuration | L1 | Not built |
| **2 the product's entries and sign-in form** | **L1, C3** | **Not built: the case stops here** |
| 3 account password | C3 | Not built |
| 4 sign in | C3, Z0 | Not built (a code) |
| 5 the machine and its harness | L1, O13 | Card built; no product record, no row |
| 6 add a project | page W1 | Built |
| 7 add the repository | page W3 | Built; refused without the machine's row |
| 8 the manager starts | L1, C2 s1 | X12 runs; no guide |
| 9 new intent | page W8, P8, W1 | Built but size; state word from the row |
| 10 delegate, team starts | RX (X1, notice), L1, W1 | Delegation built; X1 not run |
| 11 lines, tasks, a worker | C2 s2-4, L3 | No command line, no brief; routes exist |
| 12 the worker delivers | C2 s4 | As 11 |
| 13 the gate waits | RX (X17), W1 | X17 not run |
| 14 the worker closed | C2 s4 | Route exists |
| 15 the gate passed | page W26 | Built |
| 16 line closed, merge asked | C2 s4 | Routes exist |
| 17 merge now | C2 s3, s5 | Route exists |
| 18 merged, team finished | C2 s4, W1 | Routes and view exist; no 5.2 word |
| 19 the teamlead closed, notice | RX (X3, notice) | Not built |
| 20 intent done | C2 s5 | Route and fold built |
| 21 read, all closed | page | Built |

**Reading it:** the case first fails at step 2 and would next stop at steps 3 and 4 (C3),
5 and 7 (the machine's own row), 10 (X1), 11 (the command line), 13 (X17) and 19 (X3).
With L1 (its own row included), C3 and Z0 it reaches step 9; P8 passes 9; RX with W1's
words passes 10; L3 and C2 slices 1 to 5 take it on to the end, with RX's X17 at 13 and
X3 at 19. Steps 6, 15 and 21 need nothing new.
