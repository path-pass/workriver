# Architecture

[中文](architecture.zh-CN.md)

A one-page map for people who want to find their way around workriver and its source. The
design in full, for agents, is in [design/next/](design/next/README.md).

## The parts

```mermaid
flowchart TB
  app["Application: a browser, or the desktop client"]
  subgraph on["The always-on machine"]
    data["workriver serve: page service + data service"] --> db[("Database, attachments, copies of code")]
    msA["workriver machine"] --> scA["Sidecar: one agent"]
  end
  subgraph other["Any other machine"]
    msB["workriver machine"] --> scB["Sidecar: one agent"]
  end
  app -- "HTTP on 127.0.0.1" --> data
  msA -- "socket file" --> data
  msB -- "socket file, through your ssh" --> data
```

| Part | What it does |
|---|---|
| **Application** | Shows the page. It is a browser, or the optional desktop client, a window that opens the same address. It holds no records. The browser keeps your session, unsent drafts and preferences; signing out removes only the session |
| **Page service** and **data service** | One process, `workriver serve`, on the always-on machine. The page service signs you in, serves the page and tells it what changed. The data service holds every record and applies every rule |
| **Machine service** | `workriver machine`, a process of its own on every machine that runs agents, the always-on one too. It starts and ends agents there and passes their commands on. It decides nothing |
| **Sidecar** | One small process per started agent. It runs Claude Code or Codex, gives it messages, and writes what it does to a file |

An agent works through commands such as `workriver task deliver`. A command goes to the
machine service beside the agent, which keeps the ones that write and sends them in order.
So a lost connection delays an agent's work but loses none of it. What the data service has
for an agent waits in the database until the agent's machine takes it.

Code moves by git only. Each machine pushes the commits of its lines to a bare copy on the
always-on machine, and the page reads code there.

## Where data is

Each machine has a data directory, `~/workriver-data` by default. On the always-on machine it
holds two SQLite files (`workriver.sqlite`, and the agents' output beside it), the
attachments, and the copies of code, which a setting can move elsewhere. On every machine it
holds `machine.sqlite`, that machine's own record, a directory for each of its agents, and
its clones of remote repositories. Records are not deleted; they end by a state.

## Where the code is

| Where | What it is |
|---|---|
| `crates/workriver/` | The program: both services and the command line |
| `crates/workriver/src/{projects,work,merges,inputs,delivery,agents,files,access}/` | One module for each group of records, with its rules. `access` says who may do what |
| `crates/workriver/src/store/` | The database: all SQL for the services |
| `crates/workriver/src/{http,views}/` | The API and the page's reads |
| `crates/workriver/src/{machine,link}/` | The machine service, and its connection to the data service |
| `crates/workriver/src/cli/` | The commands agents and you run |
| `crates/workriver/guides/` | What agents are told. `workriver guide NAME` prints one |
| `crates/workriver-chat/` | Channels, threads and messages |
| `crates/workriver-sidecar/` | The sidecar, with an adapter each for Claude Code and Codex |
| `crates/workriver-scan/` | Reading git, and the copies of code |
| `crates/workriver-unit/` | What the crates share: a unit of work, and ids |
| `frontend/web/src/next/` | The page. It shares `content/`, `ui/`, `lib/` and `i18n/` in `frontend/web/src/` with the old page, whose code is still in the other folders and will be removed |
| `frontend/desktop/` | The desktop client (Tauri) |
| `packaging/` | The installer, and the scripts that build a release |
| `skills/` | Instructions for an agent you start by hand: `workriver-install` installs, joins and upgrades, `workriver-recover` is for recovery |

The program depends on the other four crates. `workriver-chat` depends on `workriver-unit`.
The remaining three depend on no other crate of this repository.
