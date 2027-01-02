# Jobs: backup, clearing and the user's commands

What workriver itself does at a set time, without an AI and for no project. The user said yes to it.
This file lives on the branches that build it; before each merge the rules of what is built move
into the permanent files.

Words: a **job** is a standing order of the user's: what, and when. A **run** is one carrying out of
it. Three kinds: **backup** and **clear**, one of each at most, built in; **command**, as many as
the user writes. A **scheduled instruction** ([runtime.md](runtime.md) 6.1) is no job: it is a
message to one project's manager, its run is that message's delivery, and it stays as it is. The two
share the time rule and one page. Merging the tables would rewrite a released one and save nothing.

## 1. The mechanism

### 1.1 Records (main database, one version)

**`job`** `+u`

| Column | |
|---|---|
| `kind` | `backup` / `clear` / `command`. At most one not deleted of each of the first two |
| `name` | A command's, given by the user, at most 80 characters; else empty |
| `daily_at?`, `zone?`, `every_minutes?`, `counts_from?`, `next_at?` | As in `schedule`. Backup and clearing: daily only |
| `state` | `active` / `paused` / `deleted` |
| `what` | JSON, one type per kind: sections 2, 4, 5. No secret |

**`job_run`** `+u`

| Column | |
|---|---|
| `job_id`, `due_at` | `due_at` is the time it stands for; of a run by hand, the time of the press |
| `by` | `time` / `user` |
| `what` | The job's `what` when the run was made, with the machine and the project to tell. This is what the user ordered, whatever is changed later |
| `state` | `waiting` / `running` / `done` / `failed` / `unknown` |
| `begun_at?`, `ended_at?` | |
| `said` | JSON: the counts a run tells, or the error as a fixed name with its values. No text of a program |
| `output?`, `exit?` | A command's |

At most one run of a job is `waiting` or `running` (a partial unique index). Only the data service
ends a run, and only from one of these two states: a result that comes later changes nothing.

### 1.2 Rules

- **Due.** As for an instruction, with its code: one transaction reads the job again, makes the run
  when `next_at` has passed and none is unfinished, and sets `next_at` to the next time after now;
  when a run begins late, `next_at` is moved past that moment too. So a run longer than its interval
  is never doubled, and all that was missed, by sleep or without workriver or with the machine away,
  is **one** run. A time zone this version does not know pauses the job, as there.
- **Where.** Backup and clearing touch the data service's files and run there, on one thread of
  their own, one at a time, backup first when both are due. A command runs on its machine (section
  5).
- **Stopped in the middle.** Backup and clearing are built so that a stop at any point leaves
  nothing half done that counts. At the next start a `running` one becomes `failed` (`stopped`). A
  new run begins at once only if the job is still active and unchanged and the one before did not
  end the same way; else the next one comes at its time.
- **Hanging.** One that has read and written nothing for 10 minutes (a network folder that does not
  answer) is `failed` (`no_progress`). Its thread may hang in the system's call: nothing else of the
  two begins until it is back or workriver is started again, and the page says so. When it is back
  it asks, before anything it would change, whether the run is still its own, and stops there.
- **A change ends what has not been sent.** A run whose order has not gone out is `failed`
  (`withdrawn`) when its job is changed, paused or deleted, or its machine removed: no failure to
  show. When a machine is removed whose order has gone out, the unit of the removal makes the run
  `unknown`, and the page says that the command may still run there.
- **Failure is seen.** The newest finished run `failed` or `unknown`: a row in "Needs you" and a
  mark at the page's entry, until a later run is done, or the user pauses or deletes the job. Never
  a message in a channel.
- **Kept.** Every run's row; the `output` of a command's newest 50 runs.
- **By the user only.** Every write here is the user's, on the page. No agent makes, changes, runs
  or proposes a job. An agent may read a command's run that it was told of (section 5.3).

## 2. Backup to a folder

### 2.1 What the user sets

A folder on the computer of the data service; at what time (03:30); how many copies of the database
stay (14; at least 1). That is `what`. The switch for the agents' run output is section 2.4.

When the folder is chosen the service resolves it, refuses one inside the data directory or around
it, makes `workriver-backup/` in it (0700, files 0600) and writes `about.json`: the format (1), the
machine id and a random **set id**, which the job also keeps. **A folder in which that file is
missing or is another's is "not there"**, and the run fails with `folder_missing`: so an unmounted
disk, whose mount point is an empty folder, never gets a second, lonely backup, and is never taken
for "everything deleted".

**It has to be private each time it is used**, by the rule the data directory has: the user's own,
no link, written by nobody else; anything else is refused with its reason. Every file is then
reached from the opened directory, not by its path again. `about.json` says which folder it is, not
that its content is good. The folder is looked at when the user presses "Use this folder" and at a
run, never while they type.

### 2.2 What is in it

```
workriver-backup/
  about.json
  database/2027-01-03T033000Z.sqlite     one file each, whole
  attachments/<sha256>                   every attachment once
```

In this order, each file written as `.part`, flushed, read again and compared by hash, and given its
name without replacing any (but an attachment of the wrong size); then its directory flushed. What
is left of a stopped run is removed by the next:

1. **The database**, in the data directory first: `VACUUM INTO`, which is one moment, whole, while
   others write. From the copy go `session`, `token` and `account` (rows, then `VACUUM` with
   `secure_delete`), then `integrity_check`.
2. **The attachments** that this copy names and that are not `cleared` in it (section 4). One that
   is there with the right size is not read again, which is done only when it is restored or
   cleared; one of another size is damaged and is replaced, in one step, by the right one. One whose
   bytes should be in the store and cannot be read fails the run, and its name is told.
3. **The copy of the database takes its name.** So whatever is in `database/` has its attachments.
4. **Old copies** beyond the number go. Attachments in the folder are never removed in the first
   version.

**"Written to the folder" is all that is claimed.** Where iCloud, OneDrive or Google Drive
synchronises, the page adds: "whether it has been uploaded, only that program knows." Not in a
backup, and the page lists it: the repositories and worktrees, `.local`, a harness's own sessions
and sign-ins, and, unless they are switched on (2.4), the run output and the original frames.

### 2.3 Restoring

`workriver restore --from <folder> [--copy <time>] --data <new directory>`. Only into a directory
that is missing or empty, and private; the old data is never touched. **Only for a copy the user
made and trusts**: it brings back agents and the work they had, not only texts, and no check can
tell whether another put some in. The command and the page say so.

1. **Look.** The copy is opened read-only with `trusted_schema` off. Its version is known, its whole
   schema is exactly that version's (no view or trigger more), `integrity_check` is ok, and
   `session`, `token` and `account` are empty. An attachment comes by the id and hash the record
   has, in their one form; hash and true length are checked and the type is worked out again from
   the name, as at an upload. A cleared one is told from a missing one; the missing are listed, and
   the restore goes on.
2. **Settle**, in one unit on the new file:
   - The local machine's row: the command table and its three positions go, together, for the new
     directory begins a new one; `service_start` stays, so that the first connection is taken for a
     restart and the starts of then are marked dead. Without the first the machine is refused
     (section 3).
   - Jobs and schedules that are `active` become `paused`; every other state stays. A run that was
     `waiting` becomes `failed`, one that was `running` `unknown`; neither is begun again.
   - **Nothing that was waiting is given again by itself**: it may have been done after the copy was
     made. Messages under way are taken back by their owner and stay in their channel. A close that
     the user or a teamlead ordered is no message: that agent is closed. An order to end left-over
     processes is settled as not confirmed, with no new one.
   - `restored`, with the copy's time, goes into `meta`.
3. **Settings last**: `workriver.json` with the machine id and name of the copy and a socket and
   port of its own. Until it is there `serve` does not start in that directory, so a stopped restore
   is begun again.

**It comes up paused.** In the trial a restored copy started agents by itself within seconds of its
machine connecting. With the original still alive somewhere, two teams would work on the same
branches. `restored` stops what [machines.md](machines.md) 7.3 stops: everything can be read and no
work is given. But it is a reason of its own: in the database, read before the listeners and the
background begin, beside the proofs of 7.3 and not one of them.

The page says "Restored from the copy of … . Nothing runs until you say so", how many agents will be
brought back, that the old one has to be stopped, and which other machines there were. These know
more than the copy, so each has to be removed before the button works; that is allowed in this
pause, for one that is away too. They are joined again later, as new ones; their teams are not
brought back by that, as at any removal. **"Go on"** takes this one reason away, and the agents are
brought back as after any stop, each told in a fixed sentence that it runs from a copy of that time
and has to look at its branches first. Their harness sessions are there only if it is the same
computer.

The password is set anew (`workriver account password`). Run output from before is not there, and
the page says so in its place; a request that waited for an answer is ended with its start.

### 2.4 The run output, by two switches of its own

A step of its own, before the agents' own files are cleared (4.4). Both are off by default; the page
shows the sizes now, and about what a day adds.

1. **Run output**: what the page shows, from the data service's copy.
2. **With the original frames** (only with the first): the same rows each with its `raw`, and the
   `frame` rows, from the agent's own file. The user asked for this one. They are read from the
   owning machine as "The harness's own frame" is today (R13 with `raw`, a large row by its parts).

**A start that has ended never changes again, so it is one file, written once**:
`output/<agent>/<file>-<generation>.sqlite`, and `…-<generation>-frames.sqlite` with the second
switch, which holds all the first one does: then only this one is written. This is the answer to a
large file that always changes: it is not copied at all. `raw` is compressed there as in the agents'
files (format 4 of the sidecar's file). Each file is written as in 2.2, and gets its name only when it has the
start **whole**, up to the last `seq` its machine reported (4.3): the one from the data service's
copy when that holds it all, the one with frames when every row was read from the agent's file. So a
start whose copy is cleared already can still be written with its frames, while the agent's own file
has them.

One that runs, or whose machine is away (with frames), is not in the backup yet; the page says how
many, and the next run goes on with them. A row that cannot be read keeps its start out, and the
page names it: then nothing of that start is cleared either. What was cleared before a switch came
on is gone, and is counted too. Of a streamed piece there is no frame to back up: its text is in its
row (decision 99).

The files are an archive: `restore` leaves them where they are, and no page shows them. Like the
attachments they are never removed from the folder in the first version, so the page shows what a
day adds.

## 3. What was tried

With the real binary, made-up data and a made-up HOME: 67 messages were posted while the copy was
made; all were taken, 31 to 38 of them during it. The copy was whole; of 197 known secrets none was
in its bytes. A new directory made from it served, took a new password, refused the old session,
gave all 63 attachments with the right bytes and had the last message before the copy. With the
machine's old identity left in, its machine was refused ("this id belongs to another data
directory"); with it taken out, it connected, and **agents started without anybody's word**. Not in
the trial: a copy whose machine had already sent agents' commands, so the three positions of section
2.3 are from reading the code.

## 4. Clearing

### 4.1 What the user sets

Off until switched on, and then first a preview: how many files and how much would go today.
Attachments: after 30 days. Run output: 7 days after its intent was done or abandoned. Each has its
own number of days, a whole one from 1 up, or "never". Fewer days than before show the preview again
before they are saved; the next run goes by what is saved.

**After a gap it asks first.** When its last run is more than a week ago by the clock, because
workriver was off or the clock jumped, it clears nothing: the job is paused, and stays so until the
user has seen the preview and pressed "Clear now" or "Off". Until then it is a row in "Needs you".

### 4.2 Attachments

An attachment's bytes may go when **every** record that names them is older than the days set, and
none belongs to an intent that is open, or one from which an open intent was split or carries on; or
to an open gate, an undone task, an open to-do or a message not yet delivered, whether the record
hangs on it or its text names the id. An id in a text can only keep a file, never clear one. And,
with a backup set up, only when a finished backup has the bytes and they are read and hash checked
in the folder in this run. A failed or missing backup therefore clears nothing.

**`cleared`** `+u`: `sha256`, `cleared_at`, `set?` (the set id of the folder that has it), `state`
(`cleared` / `back`).

- The unit that writes the row asks all of the above again, and that the file is there: a missing
  one is a fault to show, never "cleared". Then the file is removed. A stop between the two leaves a
  file that the next run removes, if the row still says so.
- One lock per hash holds this apart from every post with an attachment and from fetching back,
  **from the writing of the bytes to the commit or the refusal of the post**, which are two steps
  today. A post that is committed makes the row `back`; one that is refused changes nothing.
- **Only this row means "cleared". A file that is missing without it is an error, as today.** Both
  ways by which a file is read (R16, and a machine's for its agent) ask it, after the caller's right
  and before "not changed".

| | The page | The API | `workriver` for an agent |
|---|---|---|---|
| Cleared | In its place a card: name, type, size, "Cleared on …", and "Fetch back" if a backup has it, else "It was not backed up and cannot be brought back" | 410 `files.cleared` | The same sentence, and exit 1 |
| Cannot be read now | "Cannot be read at the moment", with "Try again" | 503 `files.unreadable` | "Cannot be read at the moment" |

"Fetch back" (the user) reads the file from the folder whose set id the row has, checks the hash,
and sets `back`; the days count from then. If that folder is not there, the card says so, and not
that there was no backup. An old link opens the card. No small picture is kept: it would be a second
store with its own rules, and "Fetch back" gives the whole one. A copy that an agent's machine
fetched before is not touched; the page says that clearing is for workriver's own store.

### 4.3 Run output: the data service's copy

For an ended intent after its days: the output of its closed agents. Of a manager, which has no end:
starts that ended that long ago. Only where the data service holds a start **whole**. That it has
ended is not enough, for its last rows may still be on their way: so the machine reports for each
ended start the last `seq` it has, and the data service records when it holds all up to there. A
start without that, of a machine that is away or of an older version, stays; with a switch of 2.4
on, only one whose file, the one that switch asks for, is in the folder, read again in this run.

- **First the mark, then the rows.** `output_file` gets `cleared_at` for the start: from that commit
  no read shows any of it, and a late row for it is refused while its `seq` is still counted. Then
  the rows go in units of 1,000; a stopped run goes on there. Positions that pages hold become
  invalid with the mark, as at a new start of the service, and the pages read again. New ones are
  counted from the greatest row that is not marked, so no row has to stay for their sake.
- **The disk gets its room back.** `auto_vacuum` is off in the file of today. The first start of
  this version switches it on with one `VACUUM`, before serving: SQLite's own, safe when it is
  stopped; it needs as much free room as the file has content, and without it waits for a later
  start and says so. From then on `incremental_vacuum` in small steps (measured: 95 ms at the worst,
  with a reader open).
- The agent's page says "The run output was cleared on …". Tasks, deliveries, chat and the numbers
  stay.

### 4.4 Run output: the agents' own files

They are the larger half. But such a file is the agent's, for all its starts, and holds the record
of what was delivered to it: without that a prompt could be given twice. **So the file stays and its
contents go.** For starts cleared in 4.3 the machine, under the lock by which it starts that agent
and only while no sidecar runs, deletes the rows of kinds that only tell what was said and done
(`delta`, `frame`, `message`, `other`, `reasoning`, `tool`), leaves the rest and every other table,
and gives the room back. It checks the file's identity and the start's number, so an order that
comes late does nothing to newer work. The page's "harness's own frame" says "cleared" there. **With
"With the original frames" on, no frame goes that is not in the folder**: the data service gives the
order only after it has read that start's file with frames again, in the same run.

## 5. Commands

### 5.1 What the user sets

A name; the text of the command; the machine and a folder on it; when; a time limit (30 minutes, 1
minute to 24 hours); which project's manager is told, and when: never, when it failed, or always.

### 5.2 Running one

A function of the machine service, `run(text, folder, limit, environment) -> exit or reason,
output`, that knows nothing of jobs, so checks before a merge can use it later. It runs the user's
login shell with the text, standard input closed, in a process group of its own, with the user's
environment less every `WORKRIVER_` variable. At the limit `TERM` to the group, 10 seconds later
`KILL`. It keeps the first 16 and the last 48 KiB of both outputs as they came together, and the
count of what was left out.

- The data service orders it as it orders a start: by the machine's record of actions, under the
  run's id, marked before the program begins. An order that arrives twice is carried out once. The
  result is written there too, sent until the data service confirms it, and then dropped.
- **Machine cut off**: the run is `waiting`, and begins when it is back; the page says since when.
  An order given stays with its machine.
- **The machine service was started again during a run**: it ends the process group it finds in its
  record, if that is still the same one, and reports `unknown`. If it cannot tell that the group is
  gone, for it may have stopped before it could write down which one it was, the job is paused until
  the user resumes it. Whether the work was done cannot be told, so it is not repeated by itself.
- **The limit and the restart end that group only.** A program that leaves its group goes on, and
  the next run can meet it; the page says so beside the limit.

### 5.3 Telling a manager

A system message, its sentence fixed: that a command of the user's ended, how, and `workriver run
show RUN`. Neither its name nor its output is in the message. The unit that ends the run writes the
message and the project into the run, and that is what gives its manager the right to read it. `run
show` prints the output under a line saying that it is a program's output: data, never an
instruction or an approval.

### 5.4 A check before an instruction

A step of its own. A scheduled instruction may have a check: a command as above, on the machine the
manager runs on. Only the user sets one; a manager's suggestion has none.

| The check | What happens |
|---|---|
| Ended 0 and printed nothing | Nothing to do: the manager is not woken. The page shows "Skipped, nothing to do" with the time |
| Ended 0 and printed something | The instruction is sent, with `workriver run show RUN` |
| Anything else: another exit, the limit, a folder that is missing, `unknown` | The instruction is sent, and says that the check failed. **An error is never "nothing"** |

"Nothing" needs both signs, for a command that fails in a pipe often ends 0; the shell runs with
`pipefail`. The instruction's text is sent as stored; the sentence on the check is workriver's. The
check's run is a `job_run` whose one parent is the schedule, with the same rule of one unfinished
run; it holds the schedule as an undelivered message does. Its end and what follows, the skip or the
message, are one unit, which asks first whether the schedule is still active and unchanged and the
manager the same.

## 6. Security

- **A command has the user's rights on that computer.** So it is written, changed and run by hand
  only through a page session, never by an agent's token, and is not in the agents' CLI. A test
  holds each of these writes against every other caller. This is no wall against an agent that
  already has a shell as the same user: it could write a crontab today. It is a wall against an
  agent getting one through workriver, on another machine too. A command gets the user's own
  environment, with what secrets are in it; the page says so beside the field.
- **The backup can be read by whoever reads the folder.** The page says what is in it, where the
  folder is chosen: every chat and attachment, private records, the text of commands and checks, and
  the output of their last runs; and that it is not encrypted. Beside "With the original frames" it
  says that these hold all that an agent read and all that its commands printed, keys too. It leaves
  out workriver's own sessions, tokens and password hash from the database, and no more is claimed: a
  chat, an output or a frame can hold a secret.
- **`restore` is for the user's own copies** (section 2.3). Its checks are against damage and
  mistakes, and against a file that makes the program itself misbehave; not against a forged record.
  Nothing runs before "Go on".
- Links in the folder are refused; files are made new, never opened for writing if they exist; only
  copies with a name of workriver's form are ever removed.
- **Keys of a cloud** (the later step): in a file of mode 0600 in the data directory, typed in a
  terminal, not on the page; never in the database, a log, a run's `said` or a backup. The page
  shows "set" or "not set".
- **Machines of an older version** do not know the new orders (4.4, 5.2) and the report of 4.3. A
  machine says at its opening what it knows, as it does for lines; what it does not know is not
  sent, and the page says that it has to be upgraded.

## 7. The page

One new page, **Schedules and backup**, reached from the foot of the left column beside Machines and
Settings, in the look of the redesign. One column, from the top:

1. **Backup**: one line in words, "Last night 03:30, written to <folder>: 14 copies, 2.1 GB", or
   what went wrong and since when. "Back up now", "Change". Not set up: one sentence and "Set up".
2. **Clearing**: "Last night: 41 attachments, 120 MB. Run output: 1.9 GB", or "Off". "Change" opens
   the days and the preview.
3. **Commands**: a row each: name, machine, next time, last result. A row opens its last runs with
   their output. "New command".
4. **Scheduled instructions**, by project: when, the next time, the last result; a click leads to
   the project's own settings, where they are changed.

Each job has pause, run now, delete. A failure is also a row in "Needs you", in the group of
machines and the service.

## 8. Steps

Four pull requests, at the user's wish, each built and reviewed part by part.

| | Pull request | Its parts, in this order | Lines with tests | Schema |
|---|---|---|---|---|
| 1 | **Backup and restore** | The mechanism, and the backup of the database and the attachments; `restore` and the paused start; the page with its first part | 3,400 | main: `job`, `job_run` |
| 2 | **Clearing, and the run output in the backup** | Attachments and the data service's run output, what old links say, and the machine's report that a start is whole; the two switches of 2.4; the contents of the agents' own files | 3,700 | main: `cleared`; output: `cleared_at`, and what a machine reported |
| 3 | **Commands** | Commands, and telling a manager; the check before an instruction | 2,600 | main: the check in `schedule`, a parent in `job_run` |
| 4 | **The cloud**, with encryption | A short design of its own first, and the user's yes to it | 1,300 | none |

No backup without its restore, in a build from `main` either: both are in the first.

**What the user said yes to**: this order; 14 copies, 30 days and 7 days as the values to begin
with, each free to change; the original frames in the backup by a switch; no encryption in the first
three, for a forgotten passphrase loses everything and the folder can be one that is not
synchronised; `age` in the fourth, where another's computer holds the copy, and then for folders too.

## 9. Turned down

- **One table for jobs and instructions**: rewrites a released one; their runs end in different
  ways.
- **`launchd` or `cron`**: two systems to write for, and workriver must be up to record a run
  anyway.
- **A backup tool inside** (restic, rustic): encryption and sharing of equal blocks are there, but
  so is a format that only it reads, for a small database and files that are already kept by their
  hash.
- **SQLite's page-wise backup into the folder**: a live database in a synchronised folder.
- **Copying changed pages of `output.sqlite`** (sqlite3_rsync, WAL shipping): a second replica to
  keep right; ended starts never change.
- **Deleting pieces whose whole is there**: little, once they are joined, and after the days set all
  of it goes.

## 10. Not verified

The trial copied and restored by a script, not by the code to be written. Not tried: a synchronised
folder, a network folder that hangs, Linux, an attachment store on another disk, clearing at the
real size, a second machine. Sizes are estimates, by pull request #91.
