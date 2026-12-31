# workriver

[中文](docs/README.zh-CN.md)

Run many coding agents at once, on your own machines, and decide what matters on one page.

![workriver in a browser: a project's intents on the left, one intent's tasks as a graph in the middle, the conversation on the right](docs/images/overview.en.png)

## The problem

Two or three agents fit in terminal tabs. With ten or twenty, you become the one who
carries messages between them, and simple questions get hard to answer:

- What is each agent doing, and which ones are waiting for me?
- Why does this piece of work look the way it does? Who asked for the change?
- Which branches are ready to merge, and in what order?
- What happens to all of it when I close the laptop?

## How it works

workriver starts Claude Code and Codex for you, passes messages between them and to you,
and keeps the record of what was asked, done, found and decided.

- **One machine keeps the data and serves the page.** Your Mac can do it alone, and agents
  then stop while it sleeps. With a Linux computer that is always on, the agents that run
  there go on, and you open the page in a browser from wherever you work.
- **Agents run on one machine or several.** Your Mac, a server, both. Every other machine
  connects to the always-on one through your own ssh. Code moves between them only by git.
- **Every project has a manager.** You tell this agent what you want. It turns that into
  intents, decides with you what goes first, and says when a branch may be merged. It
  never touches code.
- **Every intent has a team.** An intent is one piece of work. Its teamlead splits it into
  tasks, starts workers to implement and review them, deals with what the reviews find,
  and merges. A team works on one machine.
- **You decide on the page.** "Needs you" collects what waits for you: a command an agent
  wants approved, a question, a step only you can do. You can also open any task to see
  what was asked, what was delivered and what the review found, change a decision, or write
  to an agent directly.

Agents work without you between those points. When the page is closed they go on, as long
as their machine is awake. A machine that loses its connection picks up where it was when
it is back.

## Get started

One Mac with Apple silicon is enough. To use several machines, or to run agents that go on
while the Mac sleeps, you need a Linux machine that stays on, with systemd. Only the agents
on that machine go on. The others can be Linux (x86_64, ARM64) or a Mac with Apple silicon.
Claude Code or Codex must be installed and signed in wherever agents are to run.

- **By hand:** [Getting started](docs/getting-started.md) goes from an empty machine to a
  first job on your Mac, for either setup.
- **With an agent:** tell the agent you already use, "Install workriver by following
  https://github.com/path-pass/workriver/blob/main/skills/workriver-install/SKILL.md".

Before you add a machine, read the [security model](docs/security.md). Every machine you
join can reach all of workriver's data, and workriver does not isolate agents from the
account they run under. It makes no backups either: back up its data directory yourself.

## Build from source

[mise](https://mise.jdx.dev) provides Rust, Node and pnpm in the versions of `mise.toml`.
The program contains the page, so build the page first.

```sh
(cd frontend/web && pnpm install && pnpm build)
cargo build --release -p workriver
./target/release/workriver --help
```

`frontend/desktop/` holds an optional macOS app, a window that opens the same page. It has
no released package yet.

## Documents

- [Getting started](docs/getting-started.md): install, first job, updates, troubleshooting
- [Security model](docs/security.md): who can do what, and what is not protected
- [Architecture](docs/architecture.md): the parts and where their code is
- [AGENTS.md](AGENTS.md): the rules for agents that work on this repository

## License

[MIT](LICENSE)
