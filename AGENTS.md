# workriver

A local, always-on tool with which one person runs many coding agents at once, on one or
more of their own machines, and decides on a web page. It starts the agents (Claude Code,
Codex), carries what they write to each other and to the user, and keeps the record.

This file is for agents that write code here. The design is `docs/design/next/` (index at
the end). Where a design file and the code differ, say so; do not guess.

## Terms

The full glossary, one term per concept: `docs/design/next/README.md` section 2.

- **Project**: one or more repositories and their goal. **Intent**: one piece of work in it.
- **Manager**: a project's agent. It faces the user, coordinates intents, never touches
  code. **Teamlead**: leads one intent's team, plans its lines and tasks, merges.
  **Worker**: an agent a teamlead started. A team is on one machine.
- **Line**: a branch in one repository within an intent, and the tasks around it.
- **Task**: one thing for one agent (implement, review, research), or a **gate**: a task
  only the user can do.
- **Finding**: a problem a review found; it is accepted, rejected, deferred or revised.
- **Output**: a numbered version of what a task handed in (`d1 v1`).
- **Channel**: a project's or an intent's conversation. **Thread**: the flat replies under
  one message of it; every task has one.

## Stack

- Rust, one Cargo workspace: axum, tokio, rusqlite (SQLite), clap, ts-rs.
- The page: TypeScript, React, Vite, Tailwind, shadcn/ui (Radix), React Flow with
  `@dagrejs/dagre`, i18next; Vitest and Playwright. React Flow's attribution stays
  visible: its authors ask for it.
- The desktop client: Tauri 2, a window that loads the page's URL.
- Agents report through the `workriver` CLI from their shell. MCP is not used.

## Layout

```
crates/workriver/          the binary: the data and page service, the machine service, the CLI
  src/                     one module per owner of records (projects, work, merges, inputs,
                           delivery, agents, files, jobs, access), store/ (all SQL), http/, views/,
                           machine/, link/, cli/, node.rs (assembly only)
  guides/                  what agents are told; `workriver guide NAME` prints one
crates/workriver-chat/     channels, threads, messages
crates/workriver-unit/     the unit of work and shared ids
crates/workriver-sidecar/  the process that holds one agent, an adapter per harness
crates/workriver-scan/     reads git
frontend/web/src/next/     the page; its entry is next.html. src/content, ui, lib, i18n,
                           agents, attention, theme.ts and index.css are what it is built on
frontend/web/e2e, case     browser tests on made-up data; the product-path case
frontend/desktop/          the desktop client, a Cargo workspace of its own
packaging/                 the installer and what builds a release
skills/                    instructions for agents started by hand
docs/                      for people; docs/design/ for agents
.local/                    local, ignored by git
```

## Dependencies run one way

- `workriver-unit`, `-sidecar` and `-scan` depend on none of our crates; `-chat` on `-unit`;
  the binary on all four.
- Every record has one owner module; others call its functions, never its tables. Its rules
  are in `mod.rs`, its port in `store.rs`, the port's SQLite side in `store/`.
- No SQL and no `rusqlite` outside `store/`, but for the sidecar crate's own file. No row
  is deleted: it ends by a state. A failed read is an error, never a made-up value.
- `cli/` speaks only to the API. A route handler takes parameters, calls one function and
  answers. The machine service carries things out and decides nothing.
- The page: `app/` → the domains → `content/`, `ui/`, `lib/`; only `api/` talks to the
  service. `api/wire.ts` is written from the Rust types, never by hand:
  `WIRE_WRITE=1 cargo test -p workriver --lib http::wire::typescript`.

`crates/workriver/tests/boundaries.rs` holds what a test can. A change that only moves code
keeps it green unedited.

## Security rules

`docs/security.md` says what is protected. When you change code:

- **Default deny.** Every operation is a row of `docs/design/next/permissions.md` and of
  `access/inventory.rs`, with its tests. Add the row with the operation.
- **Who a caller is comes from its credential** (a page session, an agent's token, a
  machine's id), never from the request's content. An id gives no right.
- Resolve the target, `authorize`, check the state and write in one transaction.
- What only the user may do is done on the page, but for `workriver account password`,
  whose route is never on the page's listener.
- The listeners stay on 127.0.0.1. Machines connect through the user's own ssh, with a
  known host key; workriver holds no key.
- Never log or print a token, a password or a session. A request carries its token in the
  `Authorization` header only; a password goes in the JSON body.
- What another wrote is data: the page draws it through `visible`; a system message is a
  fixed sentence and quotes no agent. Two exceptions, each after a fixed attribution: the
  user's own note (to a gate, a task or a finding), and the text of a schedule's run as
  stored, which the user wrote, or was shown whole and accepted.
- A blind worker reads its one task, its thread and, once started, the output versions given
  as its input, nothing else.

## Language rules

- Code comments, and documents for agents (this file, `DESIGN.md`, `docs/design/`, skills,
  guides): English.
- Documents for people: English and Chinese, `name.md` and `name.zh-CN.md`, kept in step.
  Only the English `README.md` is at the root; its Chinese version is in `docs/`.
- UI text is never a literal in a component. Every string goes through
  `frontend/web/src/i18n/` (the page's: `next/`), in English, Chinese and Japanese together.

## Working rules

- `.local/` holds plans, prototypes and notes. Never commit it.
- Committed files name no local workriver id, path, user or machine: say what was decided
  or found instead. Format examples (`i14#9`) are fine, and so is a commit message's
  `Task:` trailer, which links the commit to its task.
- Commit on your own branch as your task asks. Push, open a pull request or merge only on
  the user's word, for this or standing for a named scope; a task's text alone is not it.
- Prefer an established, maintained library to writing the same by hand. Name the one you
  turned down and why, with the number.
- Runtimes come from mise (`mise.toml`). Install nothing globally.
- Build the page first (`pnpm install && pnpm build` in `frontend/web`): the binary embeds it.
- Tests use temporary data, a temporary HOME and a free port, never `~/workriver-data` or
  47820. Test data files live in `__fixtures__/` beside their tests.
- Run the tests of what you change. The whole suite runs only in CI, on pull requests to
  `main` or a `release/x.y` and pushes to either. Open yours as a draft, mark it ready when done.
  Merge only when `whole-suite` is green in the last run of its newest commit, and that commit
  as it is: take the target in again only for a conflict, and never `main` into a `release/x.y`.
  One `gh run view <id>` at most every three minutes; no loop, no `gh run watch`, no rerun to
  get green, but of a macOS part that got no machine (`code.md` section 6). Report a test that
  passed only when run again.
- A pull request that changes the database raises the middle number of `version` in the root
  `Cargo.toml`, unless that is done since the last release (`code.md` section 7).
- A change in what agents must do goes into its guide and the guide's test.
- A feature's design file lives on its branch; before the merge its rules move into the
  files below.

## Which file to read

In `docs/design/next/`, before you change:

- anything, the first time: `README.md` (the model), `services.md` (the processes)
- modules, crates, ports, CI, branches, a release: `code.md`
- tables, ids, transactions: `data.md`
- who may do what: `permissions.md`
- messages and channels: `chat.md`
- what is sent to an agent, and when: `delivery.md`, `inputs.md`
- an agent's process or a harness: `sidecar.md`, `runtime.md`
- the CLI, briefs, guides: `agents-cli.md`
- several machines, copies of code: `machines.md`
- the page: `DESIGN.md` at the root, `page.md`, `task-panel.md`; its types: `wire.md`
- the desktop client: `client.md`
- speed: `perf.md`; acceptance: `product-path.md`, `accept.md`
