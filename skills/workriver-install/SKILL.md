---
name: workriver-install
description: Use when a user asks to install workriver on one Mac alone or on an always-on Linux machine, to join another Linux machine or a Mac to it, or to upgrade it. Says what to check first, what only the user may do, and how to tell that it runs.
---

# Install, join or upgrade workriver

There are two ways. **For a first install ask the user which; do not choose
for them.**

- **One Mac alone** keeps the data, serves the page and runs the agents. They
  stop while it sleeps.
- **An always-on Linux machine** keeps the data and serves the page. It comes
  first. Other Linux machines and Macs join it over ssh.

Work on the machine concerned, as the account that runs workriver.
Install no system software. **Never move or delete a data directory without
the user's yes.** Leave to the user: the page and its password (never ask
for, see or choose it), every `sudo` command, signing in to Claude Code or
Codex, and confirming a host key. Wherever the installer prints a
`sudo loginctl enable-linger` command, pass it on: without it the services
end when the user logs out.

## 1. Look first

```sh
echo "agent: ${WORKRIVER_AGENT:-none}"; uname -sm; git --version
df -h ~; ls -A ~/workriver ~/workriver-data
# Linux only
getconf GNU_LIBC_VERSION; command -v curl tar git-receive-pack
systemctl --user show-environment >/dev/null && echo user services
```

Say what is missing, and stop if:

- **`WORKRIVER_AGENT` is set in your shell.** workriver started you: the
  installer would kill you and itself halfway. The user does it in an
  ordinary terminal.
- It is neither Linux (x86_64 or aarch64, glibc 2.28 or later, user
  services) nor a Mac with Apple silicon.
- `~/workriver` holds anything but versions and `bin`.
- `~/workriver/bin` or `~/workriver-data/workriver.json` is there. workriver
  is installed (4), or an install stopped halfway (5): ask the user which.
- `~/workriver-data` has other files. The user moves them, or names an empty
  directory for this first install: add `--data /its/path` after `install.sh`.

If `command -v workriver` finds the old system's program, tell the user:
before they add a project it must be a link to `~/workriver/bin/workriver`, or
agents may call the old one. They replace it, or say yes to your doing it.

A version takes about 100 MB. The code view needs Git 2.45 or later.

## 2. The always-on machine, or the one Mac

Read the latest release. On error 404 there is none: stop.

```sh
curl -fsSL https://api.github.com/repos/path-pass/workriver/releases/latest
```

Its `body` has this command. `</dev/null` keeps it from asking you for the
password:

```sh
mkdir -p -m 700 ~/workriver && curl -fL https://github.com/path-pass/workriver/releases/download/vVERSION/workriver-VERSION.tar.gz | tar xz -C ~/workriver && ~/workriver/VERSION/install.sh </dev/null
```

**On the one Mac** it must print `Installed. Start it with:`, two start
commands and an `account password` command. Give the user all three, for their
own terminal:

1. Each start command in a window of its own that stays open: yours would end
   with you. `serve` prints `serving on 127.0.0.1:47820`, `machine` prints
   nothing. After the Mac restarts they run both again.
2. The password command in a third window. They sign in at
   <http://127.0.0.1:47820/> with their Mac user name. **Machines** shows
   **this machine**, **connected**.

If `serve` prints `cannot be listened on`, another program has the port. The
user ends it, or names a free port for `page_port` in the data directory's
`workriver.json`.

**On Linux** it must print `workriver-data: running` and
`workriver-machine: running`. Give the user:

1. The printed `account password` command, for their own terminal there.
2. `ssh -N -L 127.0.0.1:47821:127.0.0.1:47820 NAME`, to leave open on their
   computer; NAME is how they ssh here. They sign in at
   <http://127.0.0.1:47821/> with their Linux user name. **Machines** shows
   **this machine**, **connected**.

## 3. Join another machine

1. Find the NAME by which ssh there reaches the always-on machine. This must
   print one path only. On Linux put `env -u SSH_AUTH_SOCK` first: services
   have no ssh-agent.

   ```sh
   ssh -S none -o BatchMode=yes -o StrictHostKeyChecking=yes NAME 'command -v git-receive-pack'
   ```

   If it fails, stop: the user sets up the login or checks the host key.
2. In **Machines** the user clicks **＋ machine**, enters a name and NAME,
   clicks **Add** and **Copy the command that joins it**, and gives it to
   you. Run it with `</dev/null` at its end.
3. Linux prints `workriver-machine: running`. A Mac prints a start command.
   The user runs it in their own terminal and leaves that open: yours would
   end with you. It prints `connected to NAME`.

The machine's card says **connected**.

## 4. Upgrade

**All agents on the machine restart and lose a running turn.** For each
machine the user sees on the page that its agents are idle, or accepts the
loss, and says yes. Only then run the command, **first with `</dev/null` at its
end**, so that you answer nothing you have not read:

- It asked nothing, and says `Installed` or `running`: it is installed. Do not
  run it again.
- `Nothing is changed`, and it asked only whether the agents may start again:
  that is the yes you have. Run it once more, its last part now
  `echo y | ~/workriver/VERSION/install.sh`, all its options kept, without
  `</dev/null`. `echo y` is for this question alone.
- `Nothing is changed`, and it says **This version changes the format of the
  data**: show the user the whole text. The older version cannot open the data
  after that. They choose: a copy first, by the commands in the text, in their
  own terminal and with a new run of this command after it, or none. This
  question takes `yes` in full: run it with `echo yes |` only after the user's
  yes to this very text. The yes to the restart is not one.

Never add or change `--data`, except on the one Mac.

A machine is done when its card shows **Machine service** with the new
version. If offline, only say so.

**The one Mac.** Its installer does not know a data directory other than
`~/workriver-data`. Read the directory in use, or ask the user if nothing
runs:

```sh
ps -axo command | grep '[w]orkriver serve --data'
```

Run the command in 2 with the new version and, if it is another directory,
`--data` with it. Do not use the card's upgrade command here. Then the user
presses Ctrl+C in both windows and runs both start commands again. Until then
the old version runs.

**With an always-on machine:**

1. The always-on machine first: the command in 2 with the new version.
2. The same day, every machine not done. The user reloads the page and gives
   you **Copy the upgrade command** from its card. If it has none, say what it
   shows and stop. On a Mac, only now the user presses Ctrl+C in workriver's
   terminal. You run the command, they run the one it prints.

## 5. If it fails

**`Nothing is installed` or `Nothing is changed`** is a refusal, whatever else
it says. Correct the command within the rules above and repeat it. What it
tells you to end, move, remove or replace is the user's to decide: say what
that would do, and wait.

**Cut off, or `workriver-… does not run`:** it stopped halfway. Show the user
the log. The same command goes on, run as in 4: first with `</dev/null`, then
with the answer that what it asks now takes, after the user's yes to that. What
it asked before the cut counts for nothing.

```sh
journalctl --user -u workriver-data -u workriver-machine -n 50 --no-pager
```

Next: [Getting started](https://github.com/path-pass/workriver/blob/main/docs/getting-started.md).
