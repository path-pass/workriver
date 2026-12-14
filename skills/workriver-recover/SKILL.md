---
name: workriver-recover
description: Help a user of the rewritten workriver when the page says the data is older than what machines have applied, a machine's record is older, or an agent's file is older. Explain what can be kept and what only the user can do.
---

# When workriver's records disagree

For an agent the user starts by hand. This is for the rewritten system only.
Read the exact reason with the user. Keep the files as they are while the user
decides. Explain the loss first. The commands below are for the user. Never
remove a machine, close an agent or replace data on the user's behalf.

## Which record is older?

- **One machine's record.** Its command table is behind. The machine cannot
  join. See (b) for the cost of replacing it. The check on command numbers
  and the act for the always-on machine come in L3. A different table under
  the same id is also refused. Check the directory before giving anything up.
- **One agent's file.** Only that agent is refused. The user closes it and
  starts a new agent with a new file. Work still waiting in the old file
  will not be done. There is no reason to replace the machine for this.
- **The data service's records.** The page names a machine and what it did
  that the data lacks. Work assignments pause. Reads still work and a turn
  already running can continue to change files. Work writes pause too.
  Output stays in agent files. A disconnect does not clear the proof.
  A restart can hide it until the machine reports again.

## When work assignments are paused

Consider these in order. On one computer with no other copy, (a) and (b)
are unavailable today. Stop here and keep reading unless the user accepts
losing every record. L3 will let the user keep the older records. It cannot
bring back missing ones.

For the commands, `server` is the absolute path of the rewritten executable.
`data` is the absolute path of the directory in use. Use a new, unused
sibling path for each of `saved` and `saved_agents`. Check that all paths
are absolute and distinct with the user. Run one line at a time. A failed
check can be silent. Check the exit status and the resulting directories
before continuing. Stop on any error. Keep every directory moved aside.

Before moving anything, stop the services named below with Ctrl-C in their
terminals. Wait for each shell prompt to return and keep the services stopped.
Disable any automatic restart first. A move can succeed while the old data
service is still writing to the directory moved aside.

### Before moving agent files in (b) or (c)

Stopping both services leaves agents running. Before ending their turns,
check that the source for the chosen move is present, the destination is
unused and its parent is writable. For (c) check that `workriver.json`
is readable too. With the data service still stopped, start the machine
service alone on the original directory. It needs the files under
`agents/` to find and end the previous sidecars.

    "$server" machine --data "$data"

For each old sidecar it tries to end, it prints `ending a previous sidecar`.
Wait for `cannot open the machine link`. It has checked the old sidecars
and keeps trying to connect. Press Ctrl-C and wait for the shell prompt
again. If it exits early, says `previous sidecar not confirmed gone` or
reports another error, leave the files in place.

Check each agent directory under `$data/agents/`. Look up the `pid` from
`lock` (sidecar) and from `harness.json` (if a harness started) in the
system process viewer. A harness can outlive its sidecar. Move nothing
until every old process is gone. If unsure, stop here.

### (a) Put back the newer files

Use only a complete, consistent copy that includes everything the machines
have applied. Nothing is lost with such a copy. Workriver makes no backup.
If the copy is missing or its contents are uncertain, leave the files alone.

The user stops the data service. For a separate data service directory,
with the complete copy ready in a sibling directory named by `newer`, the
user can put it back at its original path and start the service.

    [ -d "$data" ] && [ -d "$newer" ] && [ ! "$newer" -ef "$data" ] && [ -n "$saved" ] && [ ! -e "$saved" ] && [ ! -L "$saved" ] && mv "$data" "$saved" && mv "$newer" "$data"

Start the service only after the newer directory is in place.

    "$server" serve --data "$data"

Never use these commands for a shared directory. Keep the machine's
current files and work. Wait for machines to connect
again and check the reason on the page. A missing warning alone proves
nothing. A result that ended while disconnected may never be reported again.

### (b) Keep the older data

What is missing from the copy stays missing. Only the user may remove each
machine that gave proof and join it again with a new id. Its agents close
and running turns end. Pending starts fail. Its intents must be superseded
and delegated again.
Unpushed work stays on that computer. A mirror can keep code whose line the
copy no longer knows.

The full join on another computer is **not available yet**. It needs L4 and
L7. For that join only, after removal, stop both services and follow
**Before moving agent files** above with `data` on the removed machine.
Then move its whole `agents/` aside before writing the new id. This keeps
its repositories in place.

    [ -n "$data" ] && [ -d "$data/agents" ] && [ -n "$saved_agents" ] && [ ! -e "$saved_agents" ] && [ ! -L "$saved_agents" ] && mv "$data/agents" "$saved_agents"

The always-on machine cannot be removed. Never move its command table to
make it join again. “Start this machine's record again” keeps its id but
loses running agents and kept, unsent commands. It is **not available yet**
(L3). Until then, keep reading, use (a) if possible or consider (c).

### (c) Start with new data

Only if the user accepts losing **every record**. Running turns end.
Keep the old directory, including any unpushed work.
Every project must be entered and every machine
joined again. Password sign-in is **not available yet** (C3), so starting
the services alone cannot get the user back to work today.

For one computer with a shared directory and valid local settings, the
user stops both services and follows **Before moving agent files** above.
Then keep only the settings in the new directory.

    [ -d "$data" ] && [ -f "$data/workriver.json" ] && [ -r "$data/workriver.json" ] && [ -n "$saved" ] && [ ! -e "$saved" ] && [ ! -L "$saved" ] && mv "$data" "$saved" && mkdir -m 700 "$data" && cp "$saved/workriver.json" "$data/workriver.json"

The user starts the two services in separate terminals with the same paths.

    "$server" serve --data "$data"
    "$server" machine --data "$data"
