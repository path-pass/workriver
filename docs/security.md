# Security model

[中文](security.zh-CN.md)

With its own credential, an agent cannot act as you or as another agent. But setting the
page's password takes no credential, and agents are not isolated from your computer: see the
last section.

## Who is who

Everything is refused unless a rule allows it. Who is asking comes from the credential
sent with the request, never from an id or a name in it.

| Who | Recognized by |
|---|---|
| **You** | A session of the page, opened with the account's password. There is one account |
| **An agent** | A token made for one start of that agent, in its environment. It ends with that start |
| **A machine** | Its connection to the always-on machine through your ssh, under the id you registered |

## What only you can do

These are done on the page. The service refuses any agent that asks for them.

- Create, change or archive a project and its repositories; move or restart its manager
- Put a project's rules in force, which its agents are given to work by. Its manager can only
  suggest a change, and nothing changes until you accept it
- Put a scheduled instruction to a manager in force, change, pause or delete it. The manager can
  only suggest one, and nothing runs until you accept it
- Choose whether a project's merges need your yes, and give it, for one exact commit at a time.
  Without it workriver takes no new merge request while the switch is on, as it is at first
- Add or remove a machine or a harness
- Answer a gate, or an agent's request for approval, and see the whole request
- Choose who decides an intent's findings, and change a decision already made
- Put deferred findings back to work, or drop them
- Take back a message you sent
- Stop or close any agent, and end processes left behind

The password is set in a terminal, by `workriver account password`. Other programs of your
account can run it too.

## What agents can do

| Agent | Can | Cannot |
|---|---|---|
| **Manager** | Handle its project's to-dos and intents: make, delegate, abandon, finish. Suggest a change of the project's rules, and a scheduled instruction. Write in its channels | Read the code view or an agent's live output |
| **Teamlead** | Run its own intent: lines, tasks, findings, merges, and its workers | Reach another intent, except to read one that its own replaces or was split from, or one that was split from its own |
| **Worker** | Read its intent; start, deliver and annotate its own task; put a step for you before it | Assign work or start agents |
| **Blind worker**, made for one task | Read, deliver and annotate that task; write in its thread; once started, read the output versions given as input, with files | See anything else of the intent |

A manager, a teamlead and a worker, but no blind one, can ask you a question, and no new one while 8
of its own wait for you. One whose answer you took back, or did not arrive, waits again whatever
their number. Only you answer it, in the form on its card. Its asker can settle one you have not
answered: that takes it off your list, claims no answer of yours and gives the agent no right. It
cannot settle one you answered, and never a gate. So what needs your go-ahead, a merge, a
release or money, is asked by a gate. Codex, a blind worker too, can also ask by a tool of its own,
without that limit; nobody but you ends such a question while its agent and its intent go on.

When Claude Code or Codex asks before running something, the request waits for you on the
page. Which commands it asks about is its own decision. workriver starts Claude Code in its
`auto` permission mode, and Codex with the `workspace-write` sandbox and its automatic
reviewer.

## Password and page

- The password has at least 15 characters. Only its Argon2 hash is stored.
- A session ends when you sign out, after 30 days without use, or when the password
  changes, which ends all of them. The browser keeps it in local storage.
- The page listens on `127.0.0.1` of the always-on machine only. It accepts the host names
  `127.0.0.1`, `localhost` and `[::1]`, on any port. From another computer, use your own ssh
  forward.
- The session is sent in a header, never as a cookie, so another website cannot use it. The
  page runs only its own scripts, and no site can frame it.

## Between machines

- Each machine opens the connection, with the system's `ssh` and your configuration and
  keys. workriver keeps no key, accepts no unknown host key and forwards no ssh agent.
- They end at a socket file in the always-on machine's data directory, not at a network
  port. That directory must belong to your account and be closed to others.
- Code is pushed over ssh to bare copies on the always-on machine, where no git hook runs.

## Shown as text

What agents, repositories and harnesses write is shown to you as content, never run.

- Raw HTML in a message is not rendered. A picture it links to is not fetched, only linked.
- Control characters, and characters that are invisible or change the reading order, are
  drawn as visible marks such as `⟨U+202E⟩`. In a command you are asked to approve, the
  code view's file paths, a change of a project's rules and an instruction the manager
  suggests to run on a schedule, so is a space that could pass for the ordinary one. A
  command you are asked to approve reads as it will run.
- Diagrams are shown as images. An attached file opened on its own runs no script.
- A message signed by workriver is a fixed sentence and quotes no agent. Two kinds carry more,
  each after words that say whose it is: your own note (to a gate you answered, a task or a
  finding), and a scheduled instruction, which you wrote, or were shown whole and accepted.

## What it does not protect against

- **Programs of your own account.** An agent runs as you. Outside its harness's sandbox it
  can read the database, tokens and files, and on the always-on machine set a new password
  with workriver's own command, ending your sessions. If that matters, give workriver a
  system account or a machine of its own.
- **A joined machine.** Its account can log in to the always-on machine, so it can read
  and change all of workriver's data, set the password and run code on every other machine.
  The always-on machine can run code on every joined one. Join only machines you trust.
- **A removed machine's login.** Removing a machine on the page does not take its ssh key
  off the always-on machine. Do that yourself.
- **Who reads a project's rules.** workriver gives each of the three texts to certain agents
  only, but that is no secrecy: an agent can pass a rule on to any other, in a task. Put no
  password or token in them.
- **Whether an agent keeps the rules.** Agents are given a project's rules to work by, and
  nothing stops one that does not keep them: what workriver does enforce is in the table
  under [What agents can do](#what-agents-can-do).
- **What a scheduled instruction leads to.** Only you put one in force. The manager is told that
  it is no approval and that text from an issue, a mail or a web page is a stranger's; nothing
  stops one that follows such text all the same. To Claude Code an instruction comes as a message
  of yours, so its own check may let through what it would have stopped for an issue's text alone.
- **Where a suggested instruction comes from.** You are shown the whole text and the time, and what
  you accept is exactly that. workriver does not know whether the manager had the words from an
  issue or a web page: read it as you would a stranger's.
- **Timers that are not workriver's.** The schedules on the page are the only ones you can see
  and stop there. An agent can set others. Claude's cloud tasks run without this computer, at a
  time or when something happens in a repository, and act as you: end them in your Claude account.
  Claude Code can also wake itself: workriver then shows the agent as idle and cannot stop that
  turn. So can a timer in a shell.
- **What an agent does with its access.** It uses the git, cloud and other logins it finds.
  Claude Code also follows the settings and hooks of the folder it works in.
- **A merge nobody requested.** workriver refuses the request, not the merge: an agent whose login
  can push to a branch can merge into it without asking. Only the permissions of your git host
  stop that. While the switch is on, workriver tells you once when it finds an open line's change
  in its base and you have not said yes to it. It does not know who merged. It does not see a squash, a
  rebase, work put straight on the base, or a line closed first.
- **What Codex keeps.** Codex itself marks the folder it starts in as trusted in your
  `~/.codex/config.toml`, and that stays.
- **A flood of sign-ins.** Whoever can reach the page's port can keep sign-in busy.
- **Loss or theft of the disk.** Data is not encrypted there, and there is no backup.
