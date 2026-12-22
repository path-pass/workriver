---
name: workriver-recover
description: Help a user of the rewritten workriver when the page says the data is older than what machines have applied, a machine's record is older, or an agent's file is older. Explain what can be kept and what only the user can do.
---

# When workriver's records disagree

For an agent the user starts by hand. Read the reason with the user.
Explain what each choice costs. Leave any decision to close an agent,
remove a machine or replace data to the user.

**Move nothing and end nothing by hand.** Stopping the services leaves agents
running. A dev server, watcher or background build an agent left running can
keep changing project files. Workriver's sweep can find such a command only
by the marker in its environment. If the marker is gone or unreadable, the
sweep cannot find it. Moving the directory takes away the records the sweep
needs.

## Which record is older?

- **One machine's commands.** A different command table under the same
  machine id is refused at connection. The opening does not compare
  command numbers. On sending, a gap or a different mark at the same
  number stops this machine's queue. Later commands stay on it, even
  after restart. Other machines and the page can still write. Read the
  machine log. An affected agent can check its own pending request with
  `workriver kept N`. A missing answer can mean the write already took
  effect. Do not repeat it. The always-on machine cannot be removed or
  given a new table under the same id. See (a) and (c).
- **One agent's file.** Only that agent is refused. The user closes it and
  starts a new agent with a new file. Work still waiting in the old file
  will not be done. There is no reason to replace the machine for this.
- **The data service's records.** The page says “This data is older than
  what machines have applied” and names the machine and what the data lacks.
  “Work assignments are paused, but you can still read everything.”
  The data service stops taking writes of work. Running turns can continue.
  Output can still be copied. Commands stay on the machine until work
  resumes. A disconnect does not clear the pause.
  A restart can hide it until the machine reports again.

## When work assignments are paused

**On one computer with no other copy, (a) and (b) are unavailable today.**
Keep the directory as it is. The user can still read everything and copy
out work they cannot afford to lose. They can run `git push` in their own
terminal. For a remote URL, push from the agent's worktree under the data
directory's `repos/<project id>/`. For a local path, push from the repository
at that path. This needs nothing from workriver.

Explain these choices in order. Workriver offers no procedure here
for restoring files or moving a machine.

### (a) Put back the newer files

To lose nothing, the user needs the newest complete, consistent copy.
It must include everything the machines
applied and the user's own actions on the page since then. If no warning
appears afterwards, that proves nothing. Workriver makes no backup.

### (b) Keep the older data

Without a newer copy, this keeps the records that remain. Missing records
stay missing. This choice is unavailable for the always-on machine.
Removal and rejoining are still to come.
- **Other computers (L4 and L7).** The user removes each machine that gave
  proof and joins it again with a new id. Its agents close, running turns
  end and pending starts fail. Its intents must be superseded and delegated
  again. Unpushed work stays on that computer. A mirror can keep code whose
  line the older data no longer knows.

### (c) Start with new data

Only if the user accepts losing **every record**. The first step will be
to end the old agents through workriver. Until then, services started on
another directory leave the old agents running and unseen. Keep the old
directory. With separate service directories a fresh start needs two
new directories. The old machine's `repos/` holds the agents' unpushed work. The user must
register every project and join every machine again. This cannot get the
user back to work yet. Password sign-in comes in C3.
