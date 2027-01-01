# A project's rules

Status: a design for the user to confirm. Nothing of it is built. When it is, its rules move
into the files section 12 names and this file goes.

A project gets one text of standing rules: how the user wants its work run. The user writes
it on the page. Every manager and every teamlead reads the newest in its brief, whoever
started it and however, and is told when it changes. The manager may suggest a change; it
counts once the user accepts it.

Why: a manager can be replaced, and then what the user once told it is gone with its
conversation. And today a team knows the rules only from the brief the manager writes for
one intent: a team the user delegates on the page, with no word of the manager's, gets none.

Not in this version: what a replaced manager leaves to the next (the replies it owes, what
it waits for, its next step).

## 1. What was chosen

| Question | Chosen | Turned down, and why |
|---|---|---|
| Where the text is | The main database, a table of `projects` | **A `CLAUDE.md` or `AGENTS.md` that workriver writes** into the folders agents start in. A harness would load it by itself, and again after a compaction. But any agent can write that file, so it would not be the user's alone; the folder above the worktrees is read by one harness and not by the other; a blind reviewer would be given it; and it must be kept in step on every machine. **A column on `project`**: a suggestion needs a second text and a state |
| How an agent gets it | The brief, read at each start and whenever a message says so | **The start guide in the system prompt**: it is fixed for a session, and a resumed Claude session keeps the old one ([sidecar.md](sidecar.md) 5A.3, item 17) |
| Who passes it to a team | The service, from the record | The manager, in the brief of each intent: that is what fails today |
| What a running agent is told | One fixed sentence that says to read the brief, as for a changed goal | The whole text in the message: a second copy, which is old after the next change |
| How long it may be | What the brief shows whole. Longer is refused when it is saved | A cut when it is read: a rule would be lost in silence |
| Workers | Not given it. The teamlead puts what bears on a task in its text | Section 5 |

Kiro Crew and Devin let an agent suggest a change that the person applies; Crew refuses to
apply one when the text it replaces has changed meanwhile. Orca tells a running conversation
when its standing instructions changed. This design takes those three.

## 2. The record

A new table, `project_rules`, of the module `projects`. A row is one text, and its text never
changes after it is written.

| Column | |
|---|---|
| `id`, `created_at`, `updated_at` | As everywhere |
| `project_id` | |
| `no` | 1, 2, 3 … in the project, over all its rows. The version number people and agents see |
| `text` | May be empty: the user took the rules away |
| `state` | `proposed`, `in_force`, `past`, `declined`, `outdated` |
| `agent_id?` | The manager that suggested it; none for a text the user wrote |
| `message_id?` | The message that carries the suggestion; set exactly when `agent_id` is |

```
the user saves:       (new) ------------> in_force --> past       (by the next one in force)
the manager suggests: (new) --> proposed --> in_force             (the user accepts)
                                         --> declined             (the user declines)
                                         --> outdated             (another text came in force, or a newer suggestion)
```

The table holds: `no` is unique in a project; at most one row of a project is `in_force`, at
most one `proposed` (two partial unique indexes); the five states; `agent_id` and
`message_id` both there or neither. With no row `in_force` the project has no rules, and its
version is 0.

So the history of the rules is kept. The page does not show it in this version.

**Length.** A text is taken when the brief can show it whole: at most 16 KiB as JSON, quotes
and escapes included, the bound a body in a brief has today ([agents-cli.md](agents-cli.md)
section 6). That is about 5,000 Chinese characters or 16,000 English ones. Both use one
constant. The page warns as it gets close.

**Normal form**, before it is measured or compared: line ends become `\n`, white space at the
end goes, and a text that shows nothing is the empty text.

## 3. The operations

| Row | Operation | Who | State and refusals |
|---|---|---|---|
| W2b | Save the rules: the project, `on` (the version the user started from), the text | user | Project open. `on` is the version in force, else `projects.rules_changed` and nothing is written. The same text as in force writes nothing and tells nobody |
| W2c | `rules propose`: the project, `on`, the text, why | the project's manager | As W2b. Refused when the text is the one in force. An open suggestion becomes `outdated` |
| W2d | Answer a suggestion: accept or decline, by its id | user | Project open; the row `proposed`, else refused: answered or outdated |
| R2b | A project's rules: the version in force, its text, since when; the open suggestion with its text, its agent, its message | user | |
| R18 | The brief | manager, teamlead | Gains the rules. To a manager also that a suggestion waits, by its message |

Each write is one transaction: it resolves the project, authorizes, checks the state, writes
the rows and the messages of section 4. So nobody can read a version whose notices are not
written.

**Why `on` is asked of both.** Two windows of the page, or a manager that read its brief
before the user's last edit, would otherwise put an old text back without a word.

**Accepting names the row, not a text.** A row's text never changes and a newer suggestion
outdates it, so what comes in force is what the user was shown.

W2b and W2d have routes on the page's service alone. An agent's credential is refused by
`authorize`, as for the other rows of the user. W2c joins the writes a machine service passes
on, and is kept while the machine is cut off as any command is: if the rules changed before
it arrives, its `on` refuses it and the manager is told.

## 4. Who is told

| When | To | The sentence (fixed; it quotes nobody) |
|---|---|---|
| A suggestion is made | The user, in the project's channel: the manager's own message, its text the "why", its record the suggestion | The manager's words |
| A text comes in force by the user's save | The manager, in the project's channel | ``The user changed this project's rules: they are version 5 now. Run `workriver brief` to read them. The teamleads at work are told too.`` If a suggestion was open, also: `Your suggestion was not answered and no longer stands.` |
| The user accepts | The manager, in the suggestion's thread | ``The user accepted your change: the project's rules are version 5 now. Run `workriver brief` to read them. The teamleads at work are told too.`` |
| The user declines | The manager, in the suggestion's thread | `The user declined your change. The project's rules stay as they were.` |
| A text comes in force, either way | Every teamlead whose intent is delegated and whose team is not finished, in the intent's channel | ``The user changed this project's rules: they are version 5 now. Run `workriver brief` to read them. They hold for what you do from now on. Tell your workers, by a note on the task, what changes for work under way.`` |

- **When it arrives.** As any message: between turns. An agent in a turn goes on under the old
  text until that turn ends. Who needs it sooner stops the turn, as today.
- **An agent that is stopped** finds the message when it runs again, as with a changed goal.
- **A team that finished** is told nothing. If its intent is opened again, that message now
  always says to run `workriver brief` first, because the goal and the rules may have changed
  (today it says so only to one that does not remember).
- **A draft** needs nothing: its teamlead reads the brief when it starts.
- **Finished work is not done again** because of a change. The user says so in the channel
  when it should be.
- The record kind is new: `rules`.

The cost is one turn of the manager and of each teamlead at work for each change. An edit
of the rules is rare; a team that works on by old ones is worse.

## 5. What each agent reads

**A manager** (the brief of a new one and of one that runs are the same):

```
Project rules version 4, written by the user:
  workriver gives them to every teamlead, and tells it when they change: do not repeat them in an intent's brief. Only the user changes them. To suggest a change, hand in the whole new text: workriver rules propose PROJECT --on 4 --file FILE --why TEXT
  | …
```

`PROJECT` is printed as the project's id. With no rules it is
`Project rules: none`, with the same last sentence and `--on 0`. With a suggestion open there
is one line more: `A suggested change waits for the user: message ID`.

**A teamlead**:

```
Project rules version 4, written by the user:
  They hold for every intent of this project, over the intent's brief, and over a repository's agent instructions where the two differ. What the user tells you holds over them. Workers do not see them: put what bears on a task in its text.
  | …
Goal:
  | …
Brief (for this intent):
  | …
```

With no rules the section is left out. `Brief (the project's rules)`, today's label, becomes
`Brief (for this intent)`.

**Which wins**, in this order: what the user says now; the project's rules; the intent's goal
and brief; a repository's agent instructions. The rules and what the user says are the same
person's words, the later and narrower one first. A manager's brief cannot loosen a rule.

**A worker** is not given the rules, and has no read of them. Much of such a text is for who
runs the work (ask before a merge, who reviews what). A worker that read "merge by pull
request, ask the user first" might open one or ask itself. What every coder must keep to has
a place workers read already: the repository's agent instructions. The cost is that a
teamlead can forget to pass something on. Its brief says it must, each time it reads the
rules.

**A blind worker** gets nothing new, and no refusal tells it that rules exist.

The rules are the first body in a manager's brief: its bound goes from 592 to 608 KiB. They
are never cut, so no command to read the rest is needed.

**Known limits**

- After a compaction an agent keeps to the rules only as far as its summary holds them, or it
  runs `workriver brief`, as its start guide says to do "whenever you forget your work".
  Whether a session does so after a compaction is not measured ([sidecar.md](sidecar.md)
  5A.5). The data service is already told of each compaction. If rules are seen to be lost
  that way, the next step is one fixed sentence to a manager or teamlead at that moment.
- A program older than this one on another machine prints a brief without the rules, because
  a field it does not know is ignored ([services.md](services.md) 4.1). Upgrade every machine;
  the release's text says so.

## 6. The page

- **Project rules** is an entry of its own in the project's menu, above Settings. It opens a
  window wider than the settings', for the text is long.
- It shows the version and since when, the text in a field, how much room is left once less
  than a tenth is, and Save. One line says who gets it: "Every manager and teamlead of this
  project reads this. Those at work are told when you save."
- **When a suggestion is open** it stands above the field: who suggested it, a link to its
  message, and the whole change line by line against the text in force, with Accept, Decline
  and Edit. Edit puts the suggested text into the field; saving that is the user's own save.
  The change is never folded or cut: Accept stands below its end.
- In the project's channel the manager's message has a card: "Suggests a change to the
  project's rules", its state (waits for you, accepted, declined, no longer stands), and a
  button that opens the window. There is no Accept in the card, in "needs you" or in a
  notification: the user accepts where the whole change is shown.
- "Needs you" gets no new kind. The suggestion is a message to the user, and its row is there
  as for any unread message.
- Saved from another window meanwhile: the save is refused, the line says so, the user's text
  stays in the field, and "show the present text" puts the two side by side by the same
  line-by-line view.
- The lines are compared by `diff`, a dependency the page has; the colours are those of the
  code view. All text goes through `visible`, so a hidden or reordering character shows.
- Every string is in English, Chinese and Japanese.

## 7. The command

```
workriver rules propose PROJECT --on VERSION --file FILE --why TEXT
```

`--file -` reads standard input; `--why` is required. It prints the message's id, or the
refusal with the version in force. There is no `rules show`: the brief has the text whole. A
teamlead or worker that wants a change tells the manager or the user.

## 8. The guides

With the change to the guides now in review they hold 2,700 words of 2,700, and
`manager-work` 398 of 400. So how to suggest a change is in the manager's brief, where it
costs the guides nothing, and the guides change in four places:

| Guide | Now | Then | Words |
|---|---|---|---|
| `manager` | The team knows only your brief's and repositories' rules. | The team knows only the project's, your brief's and repositories' rules. | +2 |
| `manager-work` | Give the team its rules in the intent's brief. | The intent's brief holds what only this intent needs. | 0 |
| `manager-work` | A gate is a task the user answers on the page, and workriver gives the answer to the teamlead. | The user answers a gate on the page, and workriver tells the teamlead. | −6 |
| `manager-work` | `--brief-file "$RULES"`, twice | `--brief-file "$BRIEF"` | 0 |

Two decisions change with it. "Where long-term rules are kept" is no longer among what a
guide must not say, and the answer to question 2 in [agents-cli.md](agents-cli.md) 10.2
(«No», of the user's own memory tool) is replaced: the rules are kept in workriver.

## 9. The database's first change

0.2.0 froze version 1 of the main file. This table is version 2, by the four steps of
[data.md](data.md) section 5. No row of version 1 is changed or read. If another feature
brings a version 2 to `main` first, this one is the next number.

An older program refuses a newer file (`SchemaTooNew`), so after the upgrade there is no way
back to 0.2.0 with the same data. workriver makes no backup («备份先不做»), and data.md says
to ask the user again at the first change. **Proposed: one copy, made by the program before it
changes the file.**

- At start, when the file is at an older version: SQLite's `VACUUM INTO` writes the whole of
  it to a temporary name beside it, readable by this account alone as the database is; it is
  flushed to disk, then named `workriver.sqlite.version-1`. Only then does the change run.
- If the copy cannot be made, the service does not start and says why. Nothing is changed.
- A copy that is there already is kept, never written over: it is from before the change.
- It is not removed by workriver. It is not a backup of the day: to go back to it loses what
  was recorded since.
- The file with the agents' output does not change and is not copied.

Without the copy the change itself is still safe (one transaction: all of it or none); what
is missing is only the way back.

## 10. Security

| What could go wrong | What holds it |
|---|---|
| An agent changes the rules | W2b and W2d are the user's rows alone, by the credential. There is no file an agent could write instead. (An agent that writes the database itself is outside what workriver defends against: permissions.md section 1) |
| A manager misled by something it read suggests a harmful rule | It counts only once the user accepts it; the whole change is shown, hidden characters too; its message names the manager as its author |
| The user accepts another text than the one shown | The answer names a row whose text never changes; a newer one outdates it |
| A text that imitates workriver's lines in a brief | It is printed as every body: each line behind `  \| ` |
| The manager floods the user | One open suggestion a project |
| The rules are read where they must not be | R2b is the user's; the brief gives them to the project's own manager and teamleads. A worker, a blind worker and another project's agents have no read that returns them or says there are any |
| A rule gives an agent a right it has not | The text gives no right: what an agent may do is decided by `authorize`, as before |
| The rules hold something private and an agent puts it in a public repository | The text is for agents, and the page says so beside the field: no password or token |

## 11. The tests

- **Records, through the API**: save, save from an old version, the same text, a text at the
  bound and one byte over, an empty one; suggest, accept, decline; a second suggestion and a
  save each outdate an open one; an answer to an outdated one; an archived project.
- **Who**: each row of section 3 in `tests/inventory.rs` and the command's table, allowed and
  refused, the teamlead, the worker, the blind worker and another project's manager among the
  refused.
- **The brief**: the user delegates on the page with no brief, and the teamlead's brief has
  the rules; a second manager on another harness has the newest; a text at the bound prints
  whole; a text with lines like a section's and a message's head; no worker's answer holds the
  text.
- **Notices**: in one project a team at work, one stopped, one finished and a draft: the first
  two are told, once each, in the write that changed the rules. An intent opened again says to
  read the brief.
- **The database**: a version 1 file made from the frozen SQL, filled, opened: every row as it
  was, the new table there, the copy opens at version 1 with the same rows; a copy that cannot
  be written leaves the file as it was; a second start makes no second copy. A new directory
  makes none.
- **The guides**: their counts, and every command in them and in the brief's line parses.
- **The page**: the window and the card in Vitest; one browser case in Chromium and WebKit:
  write, suggest, read the change, accept, and the save refused from a second window.
- **The whole path** (`whole_path_dry`) gains a rule written before the delegation and changed
  once while the team works.

An estimate, nothing counted: 500 lines of Rust, 300 of the page, 800 of tests.

## 12. Order of work, and where the rules go

One branch and one pull request, after the three now under way that change the page and the
guides are in `main`:

1. The store's version 2 with the copy; the records and operations; the notices.
2. The brief, the command, the guides.
3. The page.

Each is a commit that passes its tests. Before the merge this file's rules move to
[data.md](data.md) 5 and 6.1, [permissions.md](permissions.md) 3 and 6,
[agents-cli.md](agents-cli.md) 2, 5.2, 6, 7 and 10.2, [chat.md](chat.md) 7,
[page.md](page.md) 4 and 8.1, [services.md](services.md) U19's row, `docs/security.md`, and
the documents for people in both languages.
