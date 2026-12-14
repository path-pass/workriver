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
are absolute and distinct with the user. Run one line at a time. After each
move command, ask the user which word it printed, `moved` or `STOP`.
Continue only on `moved` and after checking the resulting directories.
Stop on any error. Keep every directory moved aside.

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

The machine service started alone ends only the old sidecars. A harness
may still be waiting for a tool, and a tool can outlive both. In each
agent directory under `$data/agents/`, skip this check only if no harness
started. Have the user set `pgid` to the `pgid` in that start's
`harness.json`. It must be a process group number greater than 1.
If it is missing or uncertain, stop here.

    pgrep -g "$pgid"

On macOS and Linux this must print nothing. If it lists processes, only
the user may end them. Group numbers can be reused. Stop unless the user
recognizes every process in the group as part of that start and wants
to end them all. Only then can the user run this line to end the group,
including a harness still waiting for a tool.

    kill -TERM -- "-$pgid"

Have the user run the same `pgrep` again. Move nothing if any group
still has processes or a check reports an error.

This check misses a process that left the group. Workriver can find it
only by the marker `WORKRIVER_AGENT=<agent id>/<generation>/<tag>` in
its environment. If the marker is gone or unreadable, workriver cannot
find it that way. If unsure whether an old process remains, stop here.

### (a) Put back the newer files

Use only a complete, consistent copy that includes everything the machines
have applied. Nothing is lost with such a copy. Workriver makes no backup.
If the copy is missing or its contents are uncertain, leave the files alone.

The user stops the data service. For a separate data service directory,
the user puts the complete copy in a sibling directory named by `newer`.
Never put it inside `$data`. The first move would take the copy with it.
Use the directories themselves, without symbolic links.

    [ -d "$data" ] && [ -d "$newer" ] && [ "$newer/.." -ef "$data/.." ] && [ ! "$newer" -ef "$data" ] && [ -n "$saved" ] && [ ! -e "$saved" ] && [ ! -L "$saved" ] && mv "$data" "$saved" && mv "$newer" "$data" && echo moved || echo "STOP: not moved or moved only in part; check the directories"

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

    [ -n "$data" ] && [ -d "$data/agents" ] && [ -n "$saved_agents" ] && [ ! -e "$saved_agents" ] && [ ! -L "$saved_agents" ] && mv "$data/agents" "$saved_agents" && echo moved || echo "STOP: not moved or moved only in part; check the directories"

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

    [ -d "$data" ] && [ -f "$data/workriver.json" ] && [ -r "$data/workriver.json" ] && [ -n "$saved" ] && [ ! -e "$saved" ] && [ ! -L "$saved" ] && mv "$data" "$saved" && mkdir -m 700 "$data" && cp "$saved/workriver.json" "$data/workriver.json" && echo moved || echo "STOP: not moved or moved only in part; check the directories"

The user starts the two services in separate terminals with the same paths.

    "$server" serve --data "$data"
    "$server" machine --data "$data"
