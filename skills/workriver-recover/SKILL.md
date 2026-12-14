---
name: workriver-recover
description: Help a user of the rewritten workriver when the page says the data is older than what machines have applied, a machine's record is older, or an agent's file is older. Explain what can be kept and what only the user can do.
---

# When workriver's records disagree

For an agent the user starts by hand. Read the reason on the page with the
user. Explain what each choice costs. Only the user may close an agent,
remove a machine, start its record again or replace data.

**Move nothing and end nothing by hand.** Stopping the services leaves agents
running. A dev server, watcher or background build an agent left running can
keep changing project files. Workriver's sweep can find such a command only
by the marker in its environment. If the marker is gone or unreadable, the
sweep cannot find it. Moving the directory takes away the records the sweep
needs.

## Which record is older?

- **One machine's record.** Its command table is behind. From L3 the data
  service refuses the machine at its opening. A different table under the
  same id is already refused. Check the directory first. See (b) for the
  cost of starting the always-on machine's record again or removing any
  other machine and joining it again.
- **One agent's file.** Only that agent is refused. The user closes it and
  starts a new agent with a new file. Work still waiting in the old file
  will not be done. There is no reason to replace the machine for this.
- **The data service's records.** The page says “This data is older than
  what machines have applied” and names the machine and what the data lacks.
  “Work assignments are paused, but you can still read everything.”
  The data service stops taking writes of work. Running turns can continue.
  Output stays in agent files. A disconnect does not clear the pause.
  A restart can hide it until the machine reports again.

## When work assignments are paused

**On one computer with no other copy, (a) and (b) are unavailable today.**
Keep the directory as it is. The user can still read everything and copy
out work they cannot afford to lose. They can run `git push` in their own
terminal. For a remote URL, push from the agent's worktree under the data
directory's `repos/<project id>/`. For a local path, push from the repository
at that path. This needs nothing from workriver.

Explain these choices in order. This skill will give the exact steps for
each as it becomes available.

### (a) Put back the newer files

The steps come in L3 for a separate data service directory. No step has
been named yet for a shared directory. To lose nothing, the user needs the
newest complete, consistent copy. It must include everything the machines
applied and the user's own actions on the page since then. If no warning
appears afterwards, that proves nothing. Workriver makes no backup.

### (b) Keep the older data

Without a newer copy, this keeps the records that remain. Missing records
stay missing. Neither action below is available yet.

- **Always-on machine (L3).** It cannot be removed. “Start this machine's
  record again” keeps its id but loses running agents and kept, unsent
  commands.
- **Other computers (L4 and L7).** The user removes each machine that gave
  proof and joins it again with a new id. Its agents close, running turns
  end and pending starts fail. Its intents must be superseded and delegated
  again. Unpushed work stays on that computer. A mirror can keep code whose
  line the older data no longer knows.

### (c) Start with new data

Only if the user accepts losing **every record**. The first step will be
to end the old agents through workriver. Until then, services started on
another directory leave the old agents running and unseen. Keep the old
directory. Its `repos/` holds the agents' unpushed work. The user must
register every project and join every machine again. This cannot get the
user back to work yet. Password sign-in comes in C3.
