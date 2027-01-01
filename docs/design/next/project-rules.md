# A project's rules

Status: a design for the user to confirm. Nothing of it is built. When it is, its rules move
into the files section 12 names and this file goes.

A project gets three texts of standing rules: how the user wants its work run. The user writes
them on the page. Each is for certain readers:

| Text | In the API | Who reads it | What belongs in it |
|---|---|---|---|
| Rules for everyone | `everyone` | The manager, the teamleads, their ordinary workers | What holds for whoever writes, runs or commits something: what may not be in a public repository, how to compile, what tests may touch |
| Rules for running the work | `leads` | The manager, the teamleads | Branches, reviews, merges, when the user is asked |
| Rules for the manager | `manager` | The manager | What comes first, what it may decide, how it reports |

An agent reads the newest of its texts in its brief, whoever started it and however. Those at
work are told when one changes. The manager may suggest a change to any of the three; it counts
once the user accepts it. "The rules" below are the three together.

Why: a manager can be replaced, and then what the user once told it is gone with its
conversation. And today a team knows the rules only from the brief the manager writes for
one intent: a team the user delegates on the page, with no word of the manager's, gets none.

Not in this version: what a replaced manager leaves to the next (the replies it owes, what
it waits for, its next step), and notes an agent keeps for itself. The rules are the user's
text; notes an agent writes would be another thing, with another owner.

## 1. What was chosen

| Question | Chosen | Turned down, and why |
|---|---|---|
| One text or several | Three, by who reads them | **One**: it was the first draft. Workers could not be given it, for much of it is for who runs the work; so a teamlead had to pass on what every coder must keep to, and could forget. **Any number, each with a description, of which an agent picks**: a wrong pick loses a rule in silence. A text for one repository or one intent has its place: the repository's agent instructions, the intent's goal and brief |
| Where they are | The main database, a table of `projects` | **A `CLAUDE.md` or `AGENTS.md` that workriver writes** into the folders agents start in. A harness would load it by itself, and again after a compaction. But any agent can write that file, so it would not be the user's alone; the folder above the worktrees is read by one harness and not by the other; a blind reviewer would be given it; and it must be kept in step on every machine. **Columns on `project`**: a suggestion needs a second text and a state. The page shows the three as files are shown, one tab each |
| How an agent gets it | The brief, read at each start and whenever a message says so | **The start guide in the system prompt**: it is given when the process starts, so it cannot follow an edit of the rules, and a resumed Claude session goes on with its old one until a compaction (section 5) |
| Who passes them to a team | The service, from the record | The manager, in the brief of each intent: that is what fails today |
| What a running agent is told | One fixed sentence that says to read the brief, as for a changed goal | The whole text in the message: a second copy, which is old after the next change |
| How long it may be | What the brief shows whole. Longer is refused when it is saved | A cut when it is read: a rule would be lost in silence |
| Workers | Given the rules for everyone in their brief. A blind worker is given none | **The other two as well**: a worker that read "merge by pull request, ask the user first" might open one or ask itself |
| After a compaction | One fixed sentence that says to run `workriver brief`, put into the turn that goes on by each harness's own means, as a reminder (section 5) | **With the next message**: an automatic compaction comes in a turn, often a worker's only one, and that turn would go on without it. **A message of the service**: it waits for the turn's end too, and is a turn and a row in the channel for each compaction. **The rules themselves**: the process that holds the agent knows no records, and would have to keep a second copy. **A hook for Codex as for Claude**: Codex skips a hook the user has not trusted, also one given for one process |
| A copy of the database before its first change | None by the program | **A copy of the main file at the upgrade**: section 9 |

What other tools do, and what was taken from it:

- **Kiro Crew's bots** have permanent rules only the owner writes, apart from the bot's focus and
  from the notes it keeps itself; its conductor has one rules file for itself and others for its
  workers. They are given again at the next turn after a change and after a compaction. A text
  that is too long is refused, not cut. All of that is taken, but for a bot's own notes.
- **Kiro Crew and Devin** let an agent suggest a change to what it is given, which the person
  applies. Crew refuses to apply one when the text it replaces has changed meanwhile. Taken.
- **Orca** tells a running conversation when its standing instructions changed. Taken. Its bot
  keeps who it is and what it remembers in two files.

## 2. The record

A new table, `project_rules`, of the module `projects`. A row is one version of one of the three
texts, and what it holds never changes after it is written.

| Column | |
|---|---|
| `id`, `created_at`, `updated_at` | As everywhere |
| `project_id` | |
| `audience` | `everyone`, `leads` or `manager`: which of the three it is |
| `no` | 1, 2, 3 … for that text of the project, over all its rows, suggestions included. The version number people and agents see, so the versions in force can skip one |
| `text` | May be empty: the user took the rules away. That is a version as any other |
| `state` | `proposed`, `in_force`, `past`, `declined`, `outdated` |
| `agent_id?` | The manager that suggested it; none for a text the user wrote |
| `message_id?` | The message that carries the suggestion; set exactly when `agent_id` is |

```
the user saves:       (new) ------------> in_force --> past       (by the next one in force)
the manager suggests: (new) --> proposed --> in_force             (the user accepts)
                                         --> declined             (the user declines)
                                         --> outdated             (another text came in force, or a newer suggestion)
```

**The three are apart.** Each has its own numbers, its own version in force and its own open
suggestion. A change is to one text. To move a rule from one to another is two changes, and two
suggestions when the manager makes them: each says so in its "why", and the user answers each.

The table holds: `no` is unique in a project and audience; at most one row of the two is
`in_force`, at most one `proposed` (two partial unique indexes); the three audiences; the five
states; `agent_id` and `message_id` both there or neither. The row in force is ended before the
next one takes its place. It is in force since its `updated_at`.

**Version 0** means that this text was never in force, and nothing else. A text the user emptied
keeps its real number, so that an old window or an old command cannot pass for a fresh one.

So the history of the rules is kept. The page does not show it in this version.

**Length.** A text is taken when the brief can show it whole: each at most 16 KiB as JSON, quotes
and escapes included, the bound a body in a brief has today ([agents-cli.md](agents-cli.md)
section 6). That is about 5,000 Chinese characters or 16,000 English ones. Both use one
constant. The page warns as it gets close.

**One normal form**, for a saved and for a suggested text, before it is compared and measured:

- line ends, and the separators U+0085, U+2028 and U+2029, become `\n`;
- other control characters go, but for the tab;
- the characters that hide or reorder text go, by the function that takes them out of every
  chat message (`clean` of the chat crate), not by a second list;
- white space at the end goes, and a text that shows nothing is the empty text.

So the stored text, the one the user reads on the page and the one a brief prints are the same.
Such a character is removed and not refused: it comes with a text pasted from elsewhere, and
nobody can look for what does not show. The user reads the result: in the suggested change
before accepting, in the field after saving. What that function leaves, the joiners that emoji
and some scripts need and a few rare ones, the page marks. The suggested change is drawn by
`visibleStrict`, which marks every one, inside an emoji too, as for the command in an approval:
a rule can hold a path or a command, and two that differ must not look the same. What is
stored, edited and saved is the text without the marks.

## 3. The operations

| Row | Operation | Who | State and refusals |
|---|---|---|---|
| W2b | Save one text: the project, the audience, `on` (the version the user started from), the text | user | Project open. `on` is that text's version in force, else `projects.rules_changed` and nothing is written. The same text as in force writes nothing, tells nobody and leaves an open suggestion open |
| W2c | `rules propose`: the project, the audience, `after` (the newest number of that text the manager knows of, suggestions included), the text, why | the project's manager | Project open. `after` is the highest `no` of that text, 0 with no row, else `projects.rules_changed` with the highest one. Refused when the text is the one in force. An open suggestion for the same audience becomes `outdated` |
| W2d | Answer a suggestion: accept or decline, by its id | user | Project open; the row `proposed`, else refused: answered or outdated |
| R2b | A project's rules: of each of the three, the version in force, its text, since when; the open suggestion with its text, its agent, its message. Of a message that carries a suggestion, open or past: which text it is for | user | |
| R18 | The brief | manager, teamlead, worker; a blind worker as before | Gains the caller's texts: three, two, one; a blind worker's gains nothing. To a manager also each suggestion that waits, by its message |

Each write is one transaction: it resolves the project, authorizes, checks the state, then the
text's number, and writes the rows and the messages of section 4. So nobody can read a version whose
notices are not written, and a refusal by role or scope is the same answer whether the project
has rules or not, for a kept command too. Only the user's and the project's own manager's
refusal names a number.

**Why a number is asked of both.** Two windows of the page, or a manager that read its brief
before the user's last edit, would otherwise put an old text back without a word. The manager
is asked for more than the user is: the newest suggestion as well. A command kept on a machine
the manager has since left would otherwise arrive late and push aside what was suggested
since; and a manager that repeats a command whose answer it lost would suggest twice.

**What the number does not hold off.** It says that no text exists which the sender has not
seen. An answer of the user's makes no new text. So a corrected text handed in after
suggestion 5 is taken also when the user accepted or declined 5 before it arrived. It waits as
any suggestion, its whole change drawn against the text now in force, and nothing holds until
the user accepts it. The manager would hand in the same after reading the answer.

**A newer suggestion replaces the open one**, with no Decline first: the user answers a
suggestion with "change the third line" in the conversation, and the manager hands in the
corrected text.

**Accepting names the row, not a text.** A row's text never changes and a newer suggestion
outdates it. So what comes in force is what that row held; that it is also what the user was
looking at is the window's part (section 6). The row has its audience, so an answer names none.

**`projects` posts through a small port**, as W18a does (`TodoStarts`): `work` implements it,
chooses the teamleads and posts in the same transaction. `projects` does not call `work` and
posts nothing itself.

W2b and W2d have routes on the page's service alone. An agent's credential is refused by
`authorize`, as for the other rows of the user. W2c joins the writes a machine service passes
on, and is kept while the machine is cut off as any command is: if a newer text was saved or
suggested before it arrives, its `after` refuses it, and the manager is told as of any kept
command that was refused.

## 4. Who is told

The sentences are fixed and quote nobody. `RULES` in them is "rules for everyone", "rules for
running the work" or "rules for the manager", and 5 the version.

| When | To | The sentence |
|---|---|---|
| A suggestion is made | The user, in the project's channel: the manager's own message, its text the "why", its record the suggestion | The manager's words |
| A text comes in force by the user's save | The manager, in the project's channel | ``The user changed this project's RULES: they are version 5 now. Run `workriver brief` to read them.`` But for the manager's own text, also: `The teamleads at work are told too.` If a suggestion for it was open, also: `Your suggestion was not answered and no longer stands.` |
| The user accepts | The manager, in the suggestion's thread | ``The user accepted your change: this project's RULES are version 5 now. Run `workriver brief` to read them.`` and the line on the teamleads as above |
| The user declines | The manager, in the suggestion's thread | `The user declined your change. This project's RULES stay as they were.` |
| The text for everyone comes in force, either way | Every teamlead whose intent takes work (`takes_work`: delegated, its team not finished or stopped for good) on a machine that is not removed, in the intent's channel | ``The user changed this project's rules for everyone: they are version 5 now. Run `workriver brief` to read them. They hold for what you do from now on. Tell your workers at work, by a note on the task, to run it too. A blind worker does not see them: note what changes for its task.`` |
| The text for running the work comes in force, either way | The same teamleads | ``The user changed this project's rules for running the work: they are version 5 now. Run `workriver brief` to read them. They hold for what you do from now on. Your workers do not see them: note on a task what changes for it.`` |
| The manager's text comes in force | No teamlead | |

- **When it arrives.** As any message: between turns. An agent in a turn goes on under the text it
  read, unless it runs `workriver brief` by itself, which gives the newest at any time. Who needs
  it sooner stops the turn, as today.
- **An agent that is stopped**, or whose start failed, finds the message when it runs again, as
  with a changed goal. After two changes it finds two, and each says to read the newest.
- **A delegation at the same moment** misses nothing: a change written first is in the brief the
  teamlead reads at its start; one written after the delegation is told it, also when its team
  has not started yet.
- **A team that finished** is told nothing. If its intent is opened again, that message now
  always says to run `workriver brief` first, because the goal and the rules may have changed
  (today it says so only to one that does not remember).
- **A team on a removed machine** is told nothing: it can never start again there. The intent
  that supersedes it reads the newest rules in its brief.
- **A draft** needs nothing: its teamlead reads the brief when it starts.
- **Finished work is not done again** because of a change. The user says so in the channel
  when it should be.
- The record kind is new: `rules`, by the id of the row.
- **Workers are told by their teamlead**, not by the service. A worker mostly does its task in one
  turn, and a message waits for that turn's end: it would come when the task is delivered. The
  teamlead knows which work a change touches, and can stop a turn. A worker started later, or
  again, reads the newest in its brief.
- **Who else can read the notice.** It stands in the intent's channel, which the intent's
  ordinary workers may read (R14). So they can learn that the rules for running the work changed
  and their version. It holds nothing of the text.

The cost is one turn of the manager and of each teamlead at work for each change, and what the
teamlead passes on. An edit of the rules is rare; a team that works on by old ones is worse.

## 5. What each agent reads

**A manager** reads all three (the brief of a new one and of one that runs are the same):

```
Project rules, written by the user:
  workriver gives the first to every teamlead and worker, but a blind one, and the second to every teamlead, and tells the teamleads when they change: do not repeat them in an intent's brief. Only the user changes them. To suggest a change, hand in the whole new text of one, with the words its line below gives: workriver rules propose PROJECT --for AUDIENCE --after NUMBER --file FILE --why TEXT
  For everyone, version 3 (--for everyone --after 4):
  | …
  For running the work, version 2 (--for leads --after 2):
  | …
  For the manager: none yet (--for manager --after 0)
```

`PROJECT` is printed as the project's id. The number after each `--after` is that text's highest,
which is above the version in force when a suggestion is open or was declined. Under a text with
a suggestion open there is one line more: `A suggested change waits for the user: message ID. A
new one replaces it.`

**A teamlead** reads the first two:

```
Project rules, written by the user:
  They hold for every intent of this project. This intent's goal and brief add to them and loosen none; only the user's own word to you does, not another agent's report of it. A repository's agent instructions hold as well: keep to whichever asks for more, and where you cannot keep both, ask the user first.
  For everyone, version 3. Your workers read these too, but a blind one does not: put what bears on its task in the task's text.
  | …
  For running the work, version 2. Your workers do not see these: put what bears on a task in its text.
  | …
Goal:
  | …
Brief (for this intent):
  | …
```

`Brief (the project's rules)`, today's label, becomes `Brief (for this intent)`.

**A worker** reads the first, before its tasks:

```
Project rules for everyone, version 3, written by the user:
  They hold for all you do here. Your task adds to them and loosens none; only the user's own word to you does. A repository's agent instructions hold as well: keep to whichever asks for more. Where you cannot keep both, or your task asks for what one of them forbids, ask your teamlead before you act.
  | …
```

It is not given the other two and has no read of them: they are for who runs the work.

**A blind worker** gets nothing new: it reads its task and its thread alone, where no notice
comes, and no refusal tells it whether rules exist. What it must keep to, its teamlead puts in
the task, as the teamlead's brief says each time it is read.

**With no text**, by why there is none:

| | The manager reads | The teamlead and the worker read |
|---|---|---|
| Never any in force | The text's line with `none yet` | No line; with none of its texts ever in force, no section |
| The user took it away | `For everyone, version 6: none. The user took the earlier text away.` and its `--after` | The same line, so that one at work knows the earlier text ended |

**What holds when two texts differ.** There is no list of which text beats which: a manager may
edit an intent's goal and brief (W9), and a rank above a repository's instructions would let it
drop a check that repository asks for.

- The project's rules and a repository's agent instructions both hold. An approval, a check, a
  review or a limit that one of them asks for is not dropped because the other does not name it.
- An intent's goal and brief add to both and loosen neither.
- Only the user's own word loosens one. A manager's message that the user agreed is not that
  word: the teamlead asks the user, by a gate.
- Two that cannot both be kept: the teamlead asks the user before it acts.
- None of them gives a right. What an agent may do is decided by `authorize` and by its
  harness, as before.

The texts are the first bodies in a manager's brief: its bound goes from 592 to 640 KiB. A
worker's has at most 31 bodies then and a teamlead's 35, far within the 1,922 KiB that bound any
answer. The rules are never cut, so no command to read the rest is needed.

**After a compaction** a session goes on with a summary, and holds of its brief only what the
summary does. So the process that holds the agent has this sentence put into the turn that goes
on:

```
Your context was compacted. Before you go on, run `workriver brief`: what it says holds now, not what the summary kept of it.
```

With the brief come the newest rules. The sentence is one constant, the same for every role. It
names no rules, so a blind worker learns nothing by it.

| Harness | How | Measured, with the real harness and a scripted model |
|---|---|---|
| Claude Code 2.1.354 | A `SessionStart` hook for `compact` that prints the sentence, given as `--settings` at each start and resume. Claude's own document names this use of it | The text is in the next request of the same turn, for a compaction at the turn's start and for one between two tool calls, after a start and after a resume. A hook of the user's or the project's own for the same event runs as well |
| Codex 0.179.0 | `turn/steer` with the sentence, naming the turn, when that turn's `contextCompaction` item completes | The same two cases: it is in a later request of the same turn, **not always in the first after the compaction**. That one may be under way when the sentence is written: with 50 to 250 ms of delay a command ran, or a short answer ended the turn, before the model saw it. Once the turn has ended Codex refuses it («no active turn to steer»), so it starts no turn |

- **It is a reminder and no more.** Codex's comes as soon as it can, and nothing is built on its
  coming before the agent's next act. It is not written again into a later turn.
- **The start guide** is in Codex's requests after a compaction as before it, and in those of a
  Claude session that was started. In a resumed Claude session it is gone from them as long
  as the guide is an argument of the start alone, as today, with the hook and without it: what a
  resume keeps of it is lost at the compaction. So **the guide is an argument of Claude's resume
  too**. Measured:
  until the compaction the session goes on with the guide of its start, after it with the one the
  resume gave. Before it, the guide of a newer program still goes before the next message
  ([sidecar.md](sidecar.md) 5.1).
- It is no delivery: no entry, no message in a channel, no turn of its own, no evidence of a
  message's effect. Codex's echo of it carries no id of ours and is passed over, as one without an
  id is today. What a harness says of it is recorded as all its output is: Claude's hook frames in
  the agent's output, Codex's echo as a raw frame. It is the second thing workriver puts into a
  running turn, after the answer an agent asked for ([delivery.md](delivery.md) N3).
- Codex's other threads, those of sub-agents, get none: the thread must be the session's own.

**Known limits**

- No reminder comes when hooks are switched off (`disableAllHooks`, or a managed setting), when
  Codex compacts with no turn running, or when its turn ends before the sentence is written. The
  start guide still says to run `workriver brief` "whenever you forget your work".
- A scripted model shows that the sentence arrives, not that a model then runs the brief. The
  trial before the merge looks at that once with each harness.
- A teamlead can forget to tell a worker at work, or to put in a task's text what a worker does
  not read. Its brief and each notice say that it must.
- A program older than this one on another machine prints a brief without the rules, because
  a field it does not know is ignored ([services.md](services.md) 4.1). Upgrade every machine;
  the release's text says so. The other way round, a brief with no such field prints no section
  and no command to suggest.

## 6. The page

- **Project rules** is an entry of its own in the project's menu, above Settings. It opens a
  window wider than the settings', for the text is long.
- **Three tabs, as three files**: Everyone, Running the work, The manager. Each shows one line on
  who reads it and what belongs there; the version and since when; the text in a field; how much
  room is left once less than a tenth is; and Save, for that text alone. A tab whose suggestion is
  open has a mark, and the window opens on the tab it was asked for, else on the first.
- Each tab has its own draft, and a tab with an unsaved one says so. The page keeps them while it
  is open, by project and audience, each the version it was started from and the text, as the
  gate's form keeps its own. So neither another tab nor closing the window loses one. An emptied
  text is a draft too, which is why `lib/text-drafts` does not serve: it drops an empty text and
  holds no version.
- **When a suggestion is open** it stands above its text's field: who suggested it, a link to its
  message, and the whole change line by line against the text in force, with Accept, Decline
  and Edit. Edit puts the suggested text into the field; saving that is the user's own save.
  The change is never folded or cut: Accept stands below its end.
- **Each tab keeps the suggestion it opened with**: its id, the version it is compared with
  and the drawn change, together. When a live read brings another suggestion, or another text
  in force, the drawn change stays where it is, a line says that it no longer stands, Accept and
  Decline are off, and a button opens the present one. So no press answers what the user has
  not read.
- In the project's channel the manager's message has a card: "Suggests a change to the project's
  rules for everyone" (or to one of the other two), and a button that opens the window on that
  tab. Which of the three it is comes with the user's read of the message, from the row itself, so
  an old card says it too. The card says "waits for you" while the open suggestion of R2b for that
  text is this one, and keeps no history: how it ended is said in its thread. There is no Accept
  in the card, in "needs you" or in a notification: the user accepts where the whole change is
  shown.
- "Needs you" gets no new kind. The suggestion is a message to the user, and its row is there
  as for any unread message.
- Saved from another window meanwhile: the save is refused, the line says so, the user's text
  stays in the field, and "show the present text" puts the two side by side by the same
  line-by-line view.
- The lines are compared by `diff`, a dependency the page has; the colours are those of the
  code view. Both sides of a change are drawn by `visibleStrict` (section 2).
- Every string is in English, Chinese and Japanese.

## 7. The command

```
workriver rules propose PROJECT --for AUDIENCE --after NUMBER --file FILE --why TEXT
```

`--for` is required and names one text: `everyone`, `leads` or `manager`. `--file -` reads
standard input; `--why` is required. It prints the message's id, or why it was refused. When the
number is why, that names the text's newest one and says to run `workriver brief` first. There is
no `rules show`: the brief has the texts whole. A teamlead that wants a change tells the manager
or the user, a worker its teamlead.

## 8. The guides

With the change to the guides now in review they hold 2,700 words of 2,700, `manager-work`
398 of 400, and `manager` with the common start 240 of 240. So how to suggest a change is in
the manager's brief, where it costs the guides nothing, and the guides change in four places:

| Guide | Now | Then | Words |
|---|---|---|---|
| `manager` | The team knows only your brief's and repositories' rules. | Teams know project, intent and repository rules only. | −1 |
| `manager-work` | Give the team its rules in the intent's brief. | The intent's brief holds what only this intent needs. | 0 |
| `manager-work` | A gate is a task the user answers on the page, and workriver gives the answer to the teamlead. | The user answers a gate on the page, and workriver tells the teamlead. | −6 |
| `manager-work` | `--brief-file "$RULES"`, twice | `--brief-file "$BRIEF"` | 0 |

That is 2,693 words, `manager` 239 and `manager-work` 392. They are counted again when the
change is made. `tests/entry/guides.rs` changes with them: the sentence it looks for, and
`BRIEF` among the placeholders it knows.

Two decisions change with it. "Where long-term rules are kept" is no longer among what a
guide must not say, and the answer to question 2 in [agents-cli.md](agents-cli.md) 10.2
(«No», of the user's own memory tool) is replaced: the rules are kept in workriver.

## 9. The database's first change

0.2.0 froze version 1 of the main file. This table is version 2, by the four steps of
[data.md](data.md) section 5. No row of version 1 is changed or read. If another feature
brings a version 2 to `main` first, this one is the next number.

The step adds one empty table, in one transaction: all of it or none. A step that fails leaves
the file at version 1, and the next start runs it again.

**There is no way back by the program.** An older program refuses a newer file
(`SchemaTooNew`). workriver makes no backup («备份先不做»), and data.md says to ask the user
again at the first change. **Proposed: still none.** A copy of the main file, made by the
program before the change, was looked at and turned down. It could be put back only until the
first work after the upgrade: once a machine has started an agent or taken a command, an older
main file is behind what that machine has recorded, and the service pauses work or refuses
that machine's commands ([machines.md](machines.md) 7.3). So it would promise more than it
holds, for a change that touches no existing row.

**What the release's text says.** Who wants a way back stops workriver and its agents and
copies the data directory before upgrading. That copy serves to go back at once, before
anything works under the new program. Later it does not: the other machines and the harnesses'
own sessions are ahead of it, and putting it over the directory would take away work that was
not pushed. For that there is no procedure, as decided before. A backup of everything at one
moment, and putting it back, would be a feature of its own.

## 10. Security

| What could go wrong | What holds it |
|---|---|
| An agent changes the rules | W2b and W2d are the user's rows alone, by the credential. There is no file an agent could write instead. (An agent that writes the database itself is outside what workriver defends against: permissions.md section 1) |
| A manager misled by something it read suggests a harmful rule | It counts only once the user accepts it; the whole change is shown; its message names the manager as its author |
| The user accepts another text than the one shown | The answer names a row whose text never changes; a newer one outdates it; the window answers only for the suggestion it has drawn |
| The page shows one text and the agents read another | One normal form before anything is stored (section 2) |
| A text that imitates workriver's lines in a brief | It is printed as every body: each line behind `  \| ` |
| A command kept on another machine arrives late and pushes aside a newer suggestion | Its `after` is not the newest number |
| A text is read where it must not be | R2b is the user's. The brief gives each role its own texts, chosen in one place from the caller's role, never from the request: the project's own manager three, its teamleads two, their ordinary workers one. No read, notice or refusal gives a worker the other two, a teamlead the manager's, a blind worker or another project's agents any, or anyone but the user and the manager a suggestion |
| The user takes the audience for a secret | It says whom workriver hands a text to, and is no secrecy: a teamlead puts what bears on a task into its text, for a blind worker too, so a rule can reach any worker that way. The page says so beside the field |
| Someone learns that there are rules | The intent's ordinary workers can learn that those for running the work changed: the notice to their teamlead says so, with the version (section 4). A blind worker learns of none but what its task says, another project's agents of none at all: a refusal is the same with rules and without, and the sentence after a compaction names none |
| A manager's brief, a task or the rules are used to get around a repository's checks or the user's word | Section 5: none of these texts loosens another; only the user's own word does. This is an instruction to agents, not a lock: what a shell does in a repository workriver does not enforce |
| A rule gives an agent a right it has not | The text gives no right: what an agent may do is decided by `authorize`, as before |
| The manager floods the user | One suggestion for each text waits at a time, but each new one is a message. That is the same as with any message of a manager's to the user, and no more is done about it |
| The rules hold something private and an agent puts it in a public repository | The texts are for agents and can reach any worker of any harness; the page says beside the field: no password or token |
| An agent goes on without the rules after its context was compacted | The reminder sends it to its brief, if it comes in time; the start guide says the same (section 5). Neither is a lock |
| The hook given to Claude runs something else | Its command prints one constant; nothing of a record, a path or a message goes into it. It adds to the user's and the project's hooks and changes none |

## 11. The tests

- **Records, through the API**, for each of the three: save, save from an old version, the same
  text (an open suggestion stays open), a text at the bound and one byte over, with quotes,
  escapes and Chinese; suggest, accept, decline; a second suggestion and a save each outdate an
  open one; an answer to an outdated one; an archived project.
- **The three are apart**: a save or a suggestion of one leaves the version, the numbers and the
  open suggestion of the other two; three suggestions wait at once; an `after` of one text is
  refused for another that has a different number.
- **Taken away**: save, clear, suggest after the cleared version, accept; a suggestion after 0
  is refused; the briefs of its readers say the earlier text ended.
- **Numbers**: a suggestion kept on a first machine arrives after the manager moved to a second
  and suggested again: it is refused and the newer one stands. A command repeated after a lost
  answer makes no second suggestion. One that crosses an acceptance, and one that crosses a
  refusal, arrives and waits, its change against the text then in force.
- **One text**: a text with each line end and separator, a control character, a direction mark,
  a zero width space and an emoji with a joiner, saved and suggested: the row, the field and
  the three printed briefs hold the same. In the suggested change a joiner between two pictographs
  that make no emoji shows its mark, and Edit puts none into the field.
- **Who**: each row of section 3 in `tests/inventory.rs` and the command's table, allowed and
  refused, the teamlead, the worker, the blind worker and another project's manager among the
  refused; each refusal compared with and without rules, also of a kept command. With a word of
  its own in each of the three texts and in a suggestion for each: the manager's brief holds the
  three in force, the teamlead's two, the worker's one, the blind worker's none, and no
  suggestion is in any. The channel and the notices an ordinary worker can read hold none; a
  blind worker cannot read them.
- **The brief**: the user delegates on the page with no brief, and the teamlead's brief has
  the rules; a second manager on another harness has the newest; a text at the bound prints
  whole, three of them in a manager's; a text with lines like a section's and a message's head; an
  answer with no such field prints no section.
- **Notices**: by text, who is told and the sentence: no teamlead for the manager's. In one
  project a team at work, one stopped, one whose start failed, one
  delegated and not started, one on a machine that is cut off; and one on a removed machine, one
  finished and a draft. The last three are not told, the others once each, in the write that
  changed the rules. A delegation and a change in both orders. When the last
  notice fails, neither the rules nor the earlier notices are written. An intent opened again
  says to read the brief.
- **After a compaction**: Claude's arguments at a start and at a resume hold the hook and the
  guide; the command, run by a shell, prints the sentence and nothing else. Codex's adapter writes
  one `turn/steer` for a compaction of its own thread, none for another thread's and one for the
  two forms of one compaction; a refusal of it changes nothing and writes nothing again; the echo
  ends no message and is no evidence, and its frame is kept.
  With each real harness and a scripted model: Claude's first request after the compaction holds
  the sentence and the guide, after a start and after a resume; Codex's turn holds the sentence,
  with the first request after the compaction told apart from a later one and no order claimed;
  and a Codex turn that ends first goes on to the next message as if nothing was written. In the
  trial before the merge, one session of each harness with a real model: it runs `workriver brief`
  after a compaction.
- **The database**: a version 1 file made from the frozen SQL, filled, opened: every row as it
  was, the new table there. A step that fails leaves a version 1 file that opens, and the next
  start runs the step. A new directory runs both steps.
- **The guides**: their counts; every command in them and in the brief's line parses, with each of
  the three audiences (the number's field has a name of its own, for the check of the guides takes
  `after` for a task); the goal and the brief of one example are two files.
- **The page**: the window and the card in Vitest, with a suggestion replaced while it is read and
  between the press and the answer, by pointer and by keyboard; an old card, not of the first tab,
  after a later save and a reload. One browser case in Chromium and WebKit: write, suggest, read
  the change, accept, a draft kept in another tab, an emptied text kept through closing and a save
  elsewhere, and the save refused from a second window.
- **The whole path** (`whole_path_dry`) gains a rule written before the delegation and changed
  once while the team works.

An estimate, nothing counted: 550 lines of Rust, 350 of the page, 1,100 of tests.

## 12. Order of work, and where the rules go

One branch and one pull request, after the three now under way that change the page and the
guides are in `main`:

1. The store's version 2; the records and operations; the notices.
2. The brief, the command, the guides.
3. The sentence after a compaction, and Claude's guide at a resume.
4. The page.

Each is a commit that passes its tests. Before the merge this file's rules move to
[data.md](data.md) 5 and 6.1, [permissions.md](permissions.md) 3 and 6,
[agents-cli.md](agents-cli.md) 2, 5.2, 5.3, 6, 7, 10.1 and 10.2, [chat.md](chat.md) 7,
[sidecar.md](sidecar.md) 5.1, 5.3, 5A and 5B.1, [runtime.md](runtime.md) 7 and 8,
[delivery.md](delivery.md) N3, [page.md](page.md) 4 and 8.1, [services.md](services.md) U19's row,
`docs/security.md`, and the documents for people in both languages.
