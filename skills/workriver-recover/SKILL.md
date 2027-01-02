---
name: workriver-recover
description: Help a user of the rewritten workriver when the page says the data is older than what machines have applied, a machine's record is older, or an agent's file is older. Explain what can be kept and what only the user can do. Also to go back to the version before an upgrade that changed the format of the data, with the copy made before it.
---

# When workriver's records disagree

For an agent the user starts by hand. Read the reason with the user.
Explain what each choice costs. Leave any decision to close an agent,
remove a machine or replace data to the user.

**Move nothing and end nothing by hand**, except as (b), (c) and the last part,
"Go back to the version before an upgrade", say. Ctrl+C in a terminal that runs
workriver leaves the agents running; stopping the Linux services ends them too.
A dev server, watcher or background build an agent left running can keep
changing project files. Workriver's sweep can find such a command only by the
marker in its environment. If the marker is gone or unreadable, the sweep
cannot find it. Moving the directory takes away the records the sweep needs.

## Which record is older?

- **One machine's commands.** A different command table under the same
  machine id is refused at connection. The opening does not compare
  command numbers. On sending, a gap or a different mark at the same
  number stops this machine's queue. Later commands stay on it, even
  after restart. Other machines and the page can still write. Read the
  machine log. An affected agent can check its own pending request with
  `workriver kept N`. A missing answer can mean the write already took
  effect. Do not repeat it. No machine is given a new table under the same
  id. Another computer is removed and joins again, see (b). The always-on
  machine cannot be removed, see (a) and (c).
- **One agent's file.** Only that agent's present start is refused. The user
  closes it. A manager or a teamlead can be started again with the same
  file; a message that file still holds to do may then be done twice. A
  worker's teamlead starts another worker, and what waited for the closed
  one is not done. There is no reason to replace the machine for this.
- **The data service's records.** The page says “This data is older than
  what machines have applied” and names the machine and what the data lacks.
  “Work assignments are paused, but you can still read everything.”
  The data service stops taking writes of work. Running turns can continue.
  Output can still be copied. Commands stay on the machine until work
  resumes. A disconnect does not clear the pause.
  A restart can hide it until the machine reports again.

## When work assignments are paused

**On one computer with no other copy, (a) and (b) are unavailable today.**
Whoever has a copy from before an upgrade: see the last part. Keep the
directory as it is. The user can still read everything and copy
out work they cannot afford to lose. They can run `git push` in their own
terminal. For a remote URL, push from the agent's worktree under the data
directory's `repos/<project id>/`. For a local path, push from the repository
at that path. This needs nothing from workriver.

Explain these choices in order. Workriver offers no procedure here
for restoring files, except in the last part, or for moving a machine.

### (a) Put back the newer files

To lose nothing, the user needs the newest complete, consistent copy.
It must include everything the machines
applied and the user's own actions on the page since then. If no warning
appears afterwards, that proves nothing. Workriver makes no backup.

### (b) Keep the older data

Without a newer copy, this keeps the records that remain. Missing records
stay missing. This choice is unavailable for the always-on machine.

**A removed machine never comes back under its old id.** The same computer
joins again as a new machine, with a new and empty data directory. These steps,
and those of (c), are for a workriver its installer put in. First step 1 for
every machine that gave proof, then the others for each:

1. In **Machines** the user opens the menu of its card, clicks **Remove** and
   reads what it says. Its agents are marked closed, running turns are lost
   and pending starts fail. When the last machine that gave proof is removed,
   work can be assigned again. Until then no machine can be added.
2. The removal ends nothing on that computer. There the user stops workriver,
   OLD being its data directory:
   - Linux services: `systemctl --user disable --now workriver-machine`.
   - In a terminal: Ctrl+C in the window of `machine`. They start it once more
     with OLD and stop it again: that ends the agents.
   - Then `~/workriver/bin/workriver check-data --data OLD --stopped` must end
     with status 0. If it does not, **stop here**: an agent may still run. The
     user restarts the computer and it is asked again. 0.2.0 and 0.2.1 lack
     the command (`unrecognized subcommand`): there the restart takes its
     place.
3. The user clicks **＋ machine**, enters a name and the ssh name, clicks
   **Add** and **Copy the command that joins it**. They paste it on that
   computer with ` --data /a/new/directory` at its end: an absolute path that
   does not exist yet, in a folder that does. In a command that begins with
   `workriver init` the new path replaces the one after its `--data`. If it
   prints a command to start, they run that.
4. The new card says **connected**. The user clicks **Add harness** on it.

The old directory stays where it is, and nobody deletes it: its `repos/` holds
the work not pushed. A mirror can keep code whose line the older data no
longer knows.

Nothing of the old machine starts by itself on the new one:

- An intent under way there: the user or the manager supersedes it and
  delegates its successor. If its team had finished, the user clicks
  **Reopen** on the page and picks another machine. The manager's command for
  it is `workriver intent start-again INTENT --reopen --machine MACHINE`.
- A manager that ran there: in **Project settings** the user clicks **Change
  machine** and, if the page says so, starts the manager again.

### (c) Start with new data

Only if the user accepts losing **every record**. The old directories stay:
their `repos/` hold the work not pushed.

1. The user stops workriver everywhere, the data service first, so that it
   starts no agent again. It is on the always-on machine, or the one Mac,
   alone: `systemctl --user disable --now workriver-data`, or Ctrl+C in the
   window of `serve`. Then `machine` on every computer, this one too, with the
   check of its old directory, all as in step 2 of (b). New data neither end
   nor show an agent that still runs.
2. Where the data service was, they run the installed version's installer with
   a directory that does not exist yet, in a folder that does:
   `~/workriver/VERSION/install.sh --data /a/new/directory`. If it prints
   commands to start, they run those.
3. They set the page's password: the installer asks for it, or prints the
   `account password` command for it. Then they sign in.
4. They join every other machine again, as in step 3 of (b), each with a new
   directory too, and add the harnesses and every project.

## Go back to the version before an upgrade

Only with a copy that the installer's command made: `DATA-database-N-TIME`
beside the data directory DATA, with `data` in it. **Only for a workriver on
one computer.** If machines have joined it, say so, change nothing and let the
user decide. Say first that a mended newer version, if one is near, loses
nothing.

**Lost is** all that was recorded after the copy: messages, tasks, decisions,
agents. Code stays in `COPY/aside`; the user first pushes what they need, as
above. **The user decides** whether to go back, when the agents may end, and
later what is deleted. You delete nothing.

### First: which copy, and which versions

**Before anything else**, `echo "agent: ${WORKRIVER_AGENT:-none}"` must say
`none`. If it does not, workriver started you, and the steps would end you
halfway: stop. The user starts an agent in an ordinary terminal.

Then look for the note of a going back that was cut, DATA written out in full
and without a slash at its end: `ls -d 'DATA'-database-*/going-back`. DATA may
be moved away just now. Its name is known all the same: from the user, on
Linux from `--data` in `~/.config/systemd/user/workriver-machine.service`, on a
Mac from the command that starts `serve`. `No such file or directory`, in zsh
`no matches found`, is the answer that there is none.

Read each note. **It counts only if the DATA or the SPELLING in it is the
directory meant.** Pass over any other: beside `data`, the note of a directory
`data-database-team` is in the list too.

**If one counts**, COPY is its folder, and it names the rest. Take all from it
and go to the steps: what `~/workriver/bin` names, and which versions are
there, can be different by now. If two count, stop.

**If none counts**, find these out:

- COPY: the copy's folder. The user confirms it by the date of its
  `data/workriver.sqlite`.
- DATA: COPY without `-database-N-TIME`. It is a directory and no link
  itself: workriver takes none there. A link above it is no matter.
- SPELLING: the same directory as workriver was set up with it, which
  `serve` compares: `socket` in `COPY/data/workriver.json` without
  `/api.sock`. `[ SPELLING -ef DATA ]` must succeed.
- NEW: the program to leave, `workriver` in the folder that
  `readlink ~/workriver/bin` names.
- OLD: the program to go back to, `~/workriver/VERSION/BUILD/workriver`,
  BUILD as in NEW. `NEW check-data --data COPY/data` says at its end
  `last used by workriver VERSION`; if it does not, ask the user. Another
  version that fits is not it. The user confirms it. If it is not in
  `~/workriver` any more, they unpack its package there again, without running
  it.

Write the note before anything else. Here and below write every name out in
full, in single quotes, and `'\''` for a `'` in it:

```sh
printf '%s\n' 'DATA=…' 'SPELLING=…' 'NEW=…' 'OLD=…' >'COPY/note' && mv 'COPY/note' 'COPY/going-back'
```

**OLD fits X** when `workriver.json`, `workriver.sqlite` and `output.sqlite`
are files in X, `OLD check-data --data X` ends with status 0, and it says
`version N` of both databases. The status alone is not enough: it is 0 for
`none yet` too, and where no data is.

A release that lacks the command (status 2, `unrecognized subcommand`) knows
version 1 alone: 0.2.0, 0.2.1 and each mend of them. It fits when the three
files are there and `NEW check-data --data X` says `version 1` of both.
Any other failure of `OLD check-data` proves nothing: stop.

### The steps

Look: `ls -la PARENT COPY; readlink ~/workriver/bin`, PARENT being the folder
that holds DATA. **Begin at 4 or 5 if all that stands before it is so, else at
1.** If a command fails, or you see anything but what stands here, stop and say
what is where. An `aside` that is there when a step does not expect it is from
another time: never move anything into it, and never clear it.

1. **Stop all.**
   - Before: COPY has `data` and no `aside`, DATA is there.
   - Linux: `systemctl --user disable --now workriver-machine workriver-data`.
     Mac: the user presses Ctrl+C in the windows of `serve` and `machine`,
     starts `machine` alone once more and stops it, which ends the agents.
     Nothing is started before step 5 is done: the new version would change
     the old data too.
   - After: `NEW check-data --data DATA --stopped` ends with status 0. If it
     goes on naming something, the user restarts the computer. On Linux
     `systemctl --user is-enabled UNIT` says `disabled` of each of the two,
     asked one by one.
2. **Copy the copy.** If COPY has `ready` already, go on at 3.
   - `[ -d COPY/data ] && [ ! -L COPY/data ] && mkdir COPY/part-TIME && cp -cRp COPY/data COPY/part-TIME/data && [ ! -e COPY/ready ] && [ ! -L COPY/ready ] && mv COPY/part-TIME/data COPY/ready`,
     on Linux with `-Rp`. TIME is now. What a cut left in a `part-` stays and
     does not count; if the name is taken, take a later time.
   - After: OLD fits `COPY/ready`.
3. **Put the present data aside.**
   - Before: COPY has `ready` and no `aside`, and OLD fits `COPY/ready`.
   - `[ -d COPY/ready ] && [ ! -L COPY/ready ] && [ -d DATA ] && [ ! -L DATA ] && [ ! -e COPY/aside ] && [ ! -L COPY/aside ] && mv DATA COPY/aside`
   - After: COPY has `ready` and `aside`, and DATA is not there.
4. **Put the old data in place.**
   - Before: as after 3, and OLD fits `COPY/ready`.
     `NEW check-data --data COPY/aside --stopped` ends with status 0.
   - `[ -d COPY/ready ] && [ ! -L COPY/ready ] && [ -d COPY/aside ] && [ ! -L COPY/aside ] && [ ! -e DATA ] && [ ! -L DATA ] && mv COPY/ready DATA`
   - After: COPY has `aside` and no `ready`, and OLD fits DATA.
5. **Install the old version.**
   - Before: as after 4. `~/workriver/bin` names OLD's folder already, or
     `NEW check-data --data DATA --stopped` ends with status 0.
   - `~/workriver/VERSION/install.sh --data SPELLING </dev/null`, VERSION
     being OLD's. It is done already if what stands after it is so.
   - After: `~/workriver/bin` names OLD's folder. On Linux
     `systemctl --user is-enabled UNIT` says `enabled` and
     `systemctl --user is-active UNIT` says `active`, of each of
     `workriver-data` and `workriver-machine`, asked one by one: asked
     together, one that is so is enough for success.
6. **Start.** Linux has done it. On a Mac the user runs, each in its window,
   `~/workriver/bin/workriver serve --data SPELLING` and
   `~/workriver/bin/workriver machine --data SPELLING`.
   - With the user: the page shows what was there at the copy, the machine's
     card the old version. An agent may still speak of work that is gone.
   - Then `mv COPY/going-back COPY/went-back`. COPY stays, with all that is in
     it, until the user has worked with the old version and deletes it.
