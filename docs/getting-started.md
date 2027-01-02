# Getting started with workriver

[中文](getting-started.zh-CN.md)

There are two ways to run workriver.

- **On one Mac.** It stores your data, serves the page and runs every agent. Agents stop
  while it sleeps. Follow [On one Mac](#on-one-mac), then go to
  [step 5](#5-start-your-first-job).
- **With an always-on Linux machine**, for several machines, or for agents that keep going
  while your Mac sleeps. Only the agents on the Linux machine do. That machine stores your
  data, serves the page and runs your project manager. You'll open the page on your Mac and
  give an agent there its first job. Start at [step 1](#1-prepare-both-machines).

## On one Mac

1. Use a Mac with Apple silicon. Install Git (the code view needs 2.45 or later), and
   install and sign in to Claude Code or Codex. If switching from the old system, stop its
   service and move its data directory aside as a backup first.
2. Open [GitHub Releases](https://github.com/path-pass/workriver/releases) and paste the
   whole install command from the release notes into a terminal. It ends with
   `Installed. Start it with:`, two start commands and one that sets the password. To keep
   the data somewhere other than `~/workriver-data`, add `--data /absolute/path` at the end.
3. Run the two start commands in separate terminal windows and leave both open. The first
   prints `serving on 127.0.0.1:47820`, the second prints nothing. After restarting the Mac,
   run both again. With the default directory they look like this.

   ```sh
   ~/workriver/bin/workriver serve --data ~/workriver-data
   ```

   ```sh
   ~/workriver/bin/workriver machine --data ~/workriver-data
   ```

4. In a third window, run the printed password command and enter a page password of at
   least 15 characters twice. Open <http://127.0.0.1:47820/>, enter your Mac username and
   that password, and click **Sign in**. You'll see **Add your first project**.
5. If `command -v workriver` finds the old system's program, replace that with a link to
   `~/workriver/bin/workriver` before you add a project. Agents could call the old one.

**To update**, wait until agents are idle, because a restart discards any turn in progress.
Run the new release's install command, with the same `--data` if you used one. Then press
Ctrl+C in both windows and run both start commands again. Until then the old version keeps
running.

**If an update changes the format of the data**, the installer says so and asks before it
changes anything. The older version cannot open the data after that. To be able to go back,
answer `n`, make the copy with the command it prints, and run the install command again. To let
it go on, enter `yes` in full. Going back loses everything recorded after the copy, and works only
while no other machine has joined: start an agent yourself with the skill
[workriver-recover](../skills/workriver-recover/SKILL.md).

**If you go back to an older version without being asked about the data**, it may not be able to
start the agents that were first started with the newer one: they keep their output in a newer
file format. The page still shows the output it had already received. It does not show the
last rows, if they had not been sent yet, or the harness's own frames. Nothing is lost: go back to
the newer version, and you can read these again and the agents start again. The installer does not
warn of this.

**To stop**, press Ctrl+C in the window of `workriver machine`, then in the other. Agents
keep running and can still commit. They continue their conversations when you start both
services again. To end them too, run this once both services have stopped. It ends the
agents of every workriver that runs under your account on this Mac.

```sh
pkill -f 'workriver host --lock-fd'
```

**If `serve` prints `cannot be listened on`**, another program uses port 47820. Set
`page_port` in the data directory's `workriver.json` to a free port, start `serve` again and
use that port in the address.

## 1. Prepare both machines

- Use **Linux** on x86_64 or ARM64 with glibc 2.28 or later, systemd user services, curl,
  tar and an SSH server. Use a **Mac** with Apple silicon.
- Install Git on both and check with `git --version`. The code view needs Git 2.45 or
  later. SSH commands on Linux must also be able to find `git-receive-pack`.
- On both machines, install and sign in to Claude Code or Codex as the user who will
  run workriver. Have a Git repository ready, at a remote address or in a folder on the Mac.

Replace `always-on` throughout with your Linux `user@host` or SSH alias. Log in once
from the Mac and verify the host key. Back on the Mac, this check should succeed
without prompting or printing anything.

```sh
ssh -S none -o BatchMode=yes -o StrictHostKeyChecking=yes always-on true
```

## 2. Install on Linux

Log in directly as your regular Linux user. If switching from the old system,
stop its service and move its data directory aside as a backup first.

Open [GitHub Releases](https://github.com/path-pass/workriver/releases) and paste the
whole install command from the release notes into the Linux terminal. It unpacks
the release into `~/workriver` and runs the included `install.sh`.

Look for `workriver-data: running` and `workriver-machine: running`. When prompted,
enter a page password of at least 15 characters twice. The installer shows your Linux username
as the account name. If it prints a `sudo loginctl enable-linger` command, run that
line once so the services start at boot.

## 3. Sign in from the Mac

Run this in a Mac terminal to forward the page from Linux. Leave the window open.

```sh
ssh -N -L 127.0.0.1:47821:127.0.0.1:47820 always-on
```

Open <http://127.0.0.1:47821/>, enter the account name and the password you just set,
and click **Sign in**. You'll see **Add your first project**.

## 4. Connect the Mac

1. At bottom left, click **Machines** → **＋ machine**. Give the Mac a name.
   In **The name you use there to ssh to the always-on machine**, enter the `user@host`
   or SSH alias from step 1. Click **Add**. Only add machines you trust. The account
   running workriver there can access all your workriver data.
2. Click **Copy the command that joins it**. Paste it into a second Mac terminal.
   It fetches the same release from Linux over SSH, installs it and prints a start command.
3. Run the printed command. With the default directory it looks like this.

   ```sh
   ~/workriver/bin/workriver machine --data ~/workriver-data
   ```

   Look for `connected to` and the SSH name in the terminal and **connected** on the
   Mac's card. Leave this terminal open. Ctrl+C stops the Mac's machine service.

## 5. Start your first job

1. In **Machines**, open each card in turn. The machine that stores the data says
   **this machine**. On each, click **Add harness**, select the program you signed in to,
   check its path and version, then click **Confirm**.
2. Click **＋** beside **Projects** and enter a title. For **Manager** choose the program
   on **this machine**. For **Teamlead** choose the one on the Mac. Click **Add**. The
   project opens and its manager starts.
3. **Add a repository before assigning work.** Click **…** beside the project name on the
   left, then **Project settings**, and under **Repositories** click **Add**. Enter a name
   such as `notes` and choose the source.

   - **A remote address** if the repository has a remote, for example on GitHub. Enter that
     address. Agents work in their own clone inside workriver's data directory and leave your
     folder alone. Any joined machine that can reach the address can do the work. Git on the
     machine that runs the agents, here the Mac, must be able to fetch from it and push to it.
   - **A folder on a machine** only if there is no remote. Select the Mac and enter the
     repository's absolute path. Only that machine can do the work, and agents create their
     branches directly in your repository.

   Click **Add**, check that the repository is listed and close settings.
4. Under **To-dos**, click **＋ to-do** and enter a title such as “Add a usage example to
   the README”. Click **Add**, then **Start** on that row. This opens a draft.
5. Click **Delegate**, select the Mac and click **Delegate**. The teamlead starts on the
   Mac. For work that goes on with the Mac's lid closed, select the Linux machine instead,
   with a repository added by its remote address. When an agent needs approval, an answer
   or a step only you can take, open **Needs you** on the right and select the item.

**Write down what always holds.** Click **…** beside the project name, then **Project rules**.
There are three texts, each on its own tab and saved by itself. What you save reaches the agents
by itself, also after the manager was replaced and when you delegate without a word to it.
Agents are given the rules to work by, and nothing stops one that does not keep them: what
workriver does enforce is in the table under
[What agents can do](security.md#what-agents-can-do).

- **Rules for everyone**: read by the manager, the teamleads and the workers, but not by reviewers
  that work blind. For what all must keep to: what may not be in a public repository, how to
  compile, what tests may touch.
- **Rules for running the work**: read by the manager and the teamleads. For how to branch, review
  and merge, and when to ask you.
- **Rules for the manager**: read by the manager alone. For what comes first, what it may decide
  and how it reports.

When a text changes, workriver tells the manager and the teamleads at work that read it, and a
teamlead tells its workers what bears on their tasks. Write no password or token there: what
you write can reach any worker. The manager can suggest a change, which arrives as its message
in the project's channel. Nothing changes until you open it and click **Accept** under the
change.

## 6. Update, stop and troubleshoot

With one Mac, update and stop as in [On one Mac](#on-one-mac). Run the password command
below on the Mac, with the `--data` that you start `serve` with.

**Wait until agents are idle before updating.** A restart discards any turn in progress.

1. Run the new release's install command on Linux first. Enter `y` when it asks whether the
   agents may start again. If it says that the format of the data changes, it takes `yes` in
   full, and there is no way back to the older version once a machine has joined.
2. Reload the page and click **Copy the upgrade command** on the Mac's card.
   Stop the Mac's machine service with Ctrl+C, paste the upgrade command there and
   run the start command it prints. If the protocol changed, update all machines
   the same day as advised in the release notes.

**To stop the services**, stop the Mac's machine service first. On Linux run
`systemctl --user stop workriver-machine workriver-data`. To start again, run
`systemctl --user start workriver-data workriver-machine`, then start the Mac's machine service.

Each machine stores its **data** in `~/workriver-data` by default, including
`workriver.json` and each agent's `agents/<id>/sidecar.log`. For **service logs** on
the Mac, check the terminal. On Linux this command shows recent entries for both services.

```sh
journalctl --user -u workriver-data -u workriver-machine -n 50
```

- **Page won't open?** Check the forwarding terminal. If port 47821 is busy on the Mac,
  change 47821 in both the SSH command and the browser address to the same free port.
- **Missing or forgotten password?** On Linux run
  `~/workriver/bin/workriver account password "$(id -un)" --data ~/workriver-data`.
  All browsers will need to sign in again.
- **Mac not connected yet?** Read the error in the Mac terminal. If SSH asks for a
  password or prints a greeting, get the check in step 1 to pass silently and retry.
- **Program not found?** In **Add harness**, enter the executable's absolute path,
  click **Check paths**, verify the version and click **Confirm**.
