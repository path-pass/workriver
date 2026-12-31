---
name: workriver-install
description: Use when a user asks to install workriver on an always-on Linux machine, to join another Linux machine or a Mac to it, or to upgrade it. Says what to check first, what only the user may do, and how to tell that it runs.
---

# Install, join or upgrade workriver

An always-on Linux machine keeps the data and serves the page. It comes
first. Other Linux machines and Macs join it over ssh.

Work on the machine concerned, as the account that will run workriver.
Install no system software. **Never move or delete a data directory without
the user's yes.** Leave to the user: the page and its password (never ask
for it, see it or choose it), every `sudo` command, signing in to Claude Code
or Codex, and confirming a host key.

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
  installer would kill you and itself halfway. The user does this in an
  ordinary terminal.
- It is neither Linux (x86_64 or aarch64, glibc 2.28 or later, user
  services) nor a Mac with Apple silicon.
- `~/workriver` holds anything but versions and `bin`.
- `~/workriver-data` has files. With `workriver.json` it is installed: see 4.
  Otherwise the user moves them, or you add `--data /another/absolute/path`
  to every `install.sh` below.

A version takes about 100 MB. The code view needs Git 2.45 or later.

## 2. The always-on machine

Read the latest release. Error 404 means there is none: stop.

```sh
curl -fsSL https://api.github.com/repos/path-pass/workriver/releases/latest
```

Its `body` has this command. `</dev/null` at the end keeps it from asking you
for the password:

```sh
mkdir -p -m 700 ~/workriver && curl -fL https://github.com/path-pass/workriver/releases/download/vVERSION/workriver-VERSION.tar.gz | tar xz -C ~/workriver && ~/workriver/VERSION/install.sh </dev/null
```

It must print `workriver-data: running` and `workriver-machine: running`.
Give the user:

1. The printed `account password` command, for their own terminal there.
2. The `sudo loginctl enable-linger` command, if printed. Without it the
   services end when the user logs out.
3. `ssh -N -L 127.0.0.1:47821:127.0.0.1:47820 NAME`, to leave open on their
   computer, where NAME is how they ssh to this machine. They sign in at
   <http://127.0.0.1:47821/> with their Linux user name. **Machines** shows
   **this machine**, **connected**.

## 3. Join another machine

1. Find the NAME by which ssh there reaches the always-on machine. This must
   print one path and nothing else. On Linux put `env -u SSH_AUTH_SOCK`
   first: services have no ssh-agent.

   ```sh
   ssh -S none -o BatchMode=yes -o StrictHostKeyChecking=yes NAME 'command -v git-receive-pack'
   ```

   If it fails, stop: the user sets up the login or checks the host key.
2. In **Machines** the user clicks **＋ machine**, enters a name and NAME,
   clicks **Add** and **Copy the command that joins it**, and gives it to
   you. Run it with `</dev/null` at its end.
3. Linux prints `workriver-machine: running`. A Mac prints a start command,
   which the user runs and leaves open in their own terminal: run by you, it
   would end with you. It prints `connected to NAME`.

The machine's card then says **connected**.

## 4. Upgrade

**All agents on that machine restart and lose a running turn. Ask the user
for each machine.** Only their yes allows `echo y |`, which answers the
installer.

1. The always-on machine first: the command in 2 with the new version, ending
   in `echo y | ~/workriver/VERSION/install.sh`. The release says whether the
   others must follow the same day.
2. For each other machine the user reloads the page and gives you **Copy the
   upgrade command** from its card. On Linux put `echo y |` before its
   `~/workriver/VERSION/install.sh`. On a Mac the user first presses Ctrl+C in
   workriver's terminal, and afterwards runs the printed command there.

Check as in 2 and 3.

## 5. If it fails

A refusal says why and has changed nothing. Do what it says, within the rules
above, then run the command again. Never work around it. If a service does
not run, show the user:

```sh
journalctl --user -u workriver-data -u workriver-machine -n 50 --no-pager
```

Next, from adding a harness:
[Getting started](https://github.com/path-pass/workriver/blob/main/docs/getting-started.md).
