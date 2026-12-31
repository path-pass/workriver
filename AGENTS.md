# workriver

A local, always-on tool that lets one person keep track of twenty or more coding agents
working in parallel: what each is doing now, how a piece of work came to be the way it is,
and which parts of the code it reached. It records and shows; it starts a working agent
(one that takes a seat) only on the user's own act, never on an agent's, and schedules none:
which worker gets which task stays the manager's. The temporary agents that answer a
question or review a command are its own, as before.

Status: first version usable. The daemon, the event store, the git scan, the CLI, the
Herdr runtime, delivery of the user's decisions to agents, the manager guide
(`workriver guide manager`) and the web UI on real data work. People start with
`docs/getting-started.md`.

## Terms

- **Intent**: a goal in a project; it groups the units that serve it. It is planned in the
  project's roadmap until it is started in a workspace of that project.
- **Workspace**: where a project's intents run: one manager, one conversation with the
  user. workriver's own record (`ws1`: an id, a name that is only shown, a project), made
  by the user; not the agent runtime's group, which decides nothing.
- **Unit**: a piece of an intent that can be implemented on its own, on its own branch.
- **Task**: one piece of work handed to one agent (implement, review) or to the user (a
  gate); a node in a unit's graph. Not "bolt": in AI-DLC a bolt is a coarser delivery slice.
- **Finding**: a problem a review (or the user at a gate) found; it is accepted, rejected
  or deferred, and an accepted one leads to tasks.
- **Gate**: a task only the user can do (a manual deploy or try-out) that an agent waits on.
- **Evidence**: a check run on a task's work, the command and its result ("12 passed");
  recorded the same way whoever ran it.
- **Chore**: something an agent asks of the user that blocks nobody; it belongs to an
  intent and is never on a graph.

## Stack (decided)

- Service, CLI, runtime adapter: Rust, one Cargo workspace.
- UI: one web UI, written once: TypeScript, React, Vite, shadcn/ui (Radix + Tailwind),
  React Flow for the graph with @antv/layout's dagre for the initial placement, diff2html
  for diffs, i18next. Built to static files. React Flow's attribution stays visible (its
  authors ask for that unless one subscribes); do not hide it.
  The service serves them to a browser; the desktop and iOS apps are shells around the
  same build.
- Storage: one SQLite database outside the repositories it watches, append-only events.
- Agents report the content of their work (tasks, output, evidence, findings) by running
  the `workriver` CLI from their shell, which every harness can do. The service finds the
  caller's process itself (the kernel names who connected to its Unix socket) and the pane
  that process runs in (its chain of parents against the pane roots the runtime gives); the
  pane the CLI names (under Herdr: `HERDR_PANE_ID`) is only cross-checked. So no harness
  is configured or special-cased and nobody is anyone by saying so
  (`docs/design/caller-identity.md`). The instructions
  an agent needs travel inside the task message the manager sends it. MCP is not used
  for now; add it only if a harness that cannot run shell commands has to be supported.
- Each workspace has one manager agent, seated by the user (the page, or `workriver
  workspace manager` from the user's terminal; never by an agent), or started by the user
  from the page (a harness of workriver's own table in the project's folder, through the
  runtime), which seats what that start brings up. It splits the work of
  the intents that run there into units and tasks, hands tasks to agents through the
  runtime, and receives the user's accepted findings. workriver records and delivers; the
  manager schedules.
- Who is running, where, in what state, and delivering a message to an agent come from
  the agent runtime, not from per-harness hooks. The core defines a small runtime
  interface in workriver's own terms (agent, session, state, working directory, send a
  message, wait for a state, open a place and start a harness in it). The composite
  runtime joins the Herdr adapter and workriver's own hosted runtime. The latter runs
  Codex under a separate host, with its own journal, behind an experimental switch that
  is off by default and only the user can turn on. No Herdr names (pane, tab) leave the
  adapter. A workspace is workriver's own record. The runtime's terminal group is a hint
  for display and does not determine permissions or placement in a workspace.
- The desktop client (macOS): a Tauri 2 window that loads the page service's URL from its
  settings, with a local terminal docked at its bottom (`docs/design/next/client.md`).
- Later: an iOS app (Tauri is the candidate; not decided).

## Layout

```
docs/               documents for people, English and Chinese: getting-started, security,
                    architecture (the code map), runtimes/herdr (what is Herdr's own)
docs/design/        specifications for agents, English only: ui/ (the page's rules, one
                    file per part; DESIGN.md is their overview), layout (the code's
                    tree, file by file), guards (the tests that hold behaviour),
                    caller-identity
frontend/web/       the web UI; everything a user sees is built here
  src/              by domain: app/ (composition), api/ (the only way to the service),
                    workspace/, planning/, work/, attention/, agents/, conversations/,
                    code/, attachments/, commands/, machines/, session/; shared: content/,
                    ui/ (ui/primitives/: shadcn), lib/, config/, i18n/; mock/ (sample data)
frontend/desktop/   the desktop client (docs/design/next/client.md): src/ (its bundled settings
                    and terminal documents), src-tauri/ (a Cargo workspace of its own)
frontend/ios/       iOS shell around the web build (not created yet)
crates/             Rust workspace, four crates:
  workriver-core/   records/ (Body, Event, State), planning/, work/, conversations/,
                    hosted/ (hosted agent receipts and worker rules),
                    choices/ (a question's options as recorded, a fixed A2UI v1.0 subset:
                    a record format and its write rule, no UI: core draws nothing and holds
                    no UI text), access/ (authority, the blind view), runtime.rs (the runtime
                    interface), ports/ (the data port: WorkStore, what the service asks of
                    storage)
  workriver-data/   the SQLite event store (sqlite/), which implements the data port
  workriver-scan/   what the code view reads from git: runner.rs, history/
  workriver/        the binary: cli/ (the CLI process), server/ (the service: app/,
                    access/, http/, schedule/, then a folder per domain), runtime/ (the facade;
                    herdr/ and acp/ are private to it), common/ (both sides: config/,
                    home.rs, process.rs, wire/, diagnostics/)
crates/workriver/guides/
                    Three start guides and six recipes embedded in the binary.
                    `workriver guide NAME` prints one. A change in what agents must do
                    goes into its guide and the guide's test.
packaging/          install.sh, which the release's package carries (docs/design/next/services.md 10), and
                    its test on containers with systemd
skills/workriver-recover/, workriver-install/
                    Instructions for an agent a person starts by hand: recovery, and how to
                    install, join and upgrade (kept in step with packaging/install.sh).
.local/             local-only working material; ignored by git, never commit it
```

Layering follows memriver: a core crate with models and write rules that knows nothing
about the network, the UI or how events are stored; a data crate with the SQLite store; a
scan crate that reads git and the file tree; an outer crate with the daemon, the CLI and
the runtime implementations. Dependencies run one way: the outer crate on the other
three, data on core, core and scan on neither. Inside the outer crate `cli/` and `server/`
never import each other (except the service's tests, which drive it through the CLI's
client), `runtime/` imports neither, `common/` none of the three, and only `runtime/`
imports `runtime/herdr/` and `runtime/acp/`. The service holds storage only as core's `ports::WorkStore`
(`App.store`): it reads what is recorded and records through that, and only `main.rs` and
`server/mod.rs`, where the service is put together, name workriver-data, besides tests; no
SQL, table or connection outside that crate. One record, or what a previous run left, is
read by the port's named reads (add one when it is missing); `recorded()`, the whole state,
only where a function of the whole state is called or several records of one revision are
needed. Every read may fail. Before a request's record is committed, a failed read fails
the request: the handler passes it on with `?` (500, never 422). The request's record is
the one it asks for: `agent.seen`, which `App::who` may record of the caller first, is not
it (a retry records it no second time), so the reads after it are still the request's own
and fail it. After the commit, and in
the poll and at start-up, it goes through `got`: logged, and the step skipped or ended as
a failure of that step is ended (a question fails, a review fails, a delivery says not
delivered); the request still answers as the committed one it is. A failed read is never
replaced by a value: no default harness, no empty text, no "not there". `docs/architecture.md` is the map;
`docs/design/layout.md` has the detail, file by file, and the data port. A change that only
moves code keeps the guards of `docs/design/guards.md` green without editing them.

## Language rules

- Code comments: English.
- Documents for agents (this file, `DESIGN.md`, `docs/design/`, skills, prompts): English.
- Documents for people: English and Chinese, as `name.md` and `name.zh-CN.md`, kept in
  step. Only the English `README.md` sits at the root. Its Chinese version and every
  other document live under `docs/`.
- UI text: never a literal in a component. Every string goes through the i18n
  dictionaries in `frontend/web/src/i18n/`; English, Chinese (zh-CN) and Japanese (ja) ship
  now and must stay in step. Sample data is content, not UI text.

## Working rules

- `.local/` holds plans, prototypes and research notes. It is in `.gitignore`. Put new
  material of that kind there, not in the tree that gets committed.
- Committed files (code, comments, tests, documents) name no local workriver id: no
  intent, unit, task, finding or message of this project's own records (`i<N>`, `u<N>`,
  `u<N>#<n>`, a finding of one, `m<N>`), which exist only on the machine that keeps them. Say what was
  decided or found instead. Generic examples that show the format (`u1#3`, `i3` in CLI
  help, recipes and tests) are not such ids. A commit message's `Task:` trailer stays:
  workriver links commits by it.
- A feature's design document lives on its branch. Before the branch is merged, its rules
  go into the living spec (`docs/design/ui/`, or the file of `docs/design/` for that part)
  and the design file is removed.
- Before the first push, the repository is cleaned: nothing local-only, no generated
  files, no third-party skill copies.
- Prefer an established, maintained library over writing the same thing by hand. Write
  it yourself only when the library would clearly cost performance or bundle size; say
  which library you turned down and why, with the number.
- Do not commit or push unless the user says so.
- Security rule (see `docs/security.md`): the service never takes anyone's word for who
  they are. Whatever acts as the user, or changes where workriver reaches (machines,
  projects), asks for the user in its handler (`App::user`, or `App::who` for what
  agents may record too) and is refused by the event rules for anyone else
  (`Body::user_only`). Never add a route that acts as the user without that; never serve
  such a route on a machine's listener (`machine_router` is an allow-list; add to it only
  what an agent's CLI on another machine needs); never pass an actor string taken from a
  request into `record` (it takes a `Principal`). Who a caller is
  comes from its process, never from the request: the CLI fetches a proof from the caller
  socket and sends it (`x-workriver-caller`); `App::who` finds the pane the process is in
  and refuses a request that names another (`x-workriver-place`, the one carrier of the
  named pane: never read a pane from a query or a body), one in no pane without a terminal,
  and a session held by another pane whose root runs; `App::user` goes through `App::who`.
  Every failure there is a refusal: no branch falls through to the user or to another
  agent. No harness is named in code or in a refusal; what a harness needs is in the
  `hand-off` recipe. Text written by agents or the user goes
  into messages only through `quote.rs`. An intent's project, the workspace it runs in and
  its manager are set only by the user or by an intent's start the rules checked, the
  manager also by the end of the user's own start of one (`docs/security.md`),
  and all three are checked in core's `prepare`, against the store, when the event is
  recorded: a workspace is found by its id (`ws1`), never by anything the runtime says of
  its groups, and never taken from the request's word alone (it exists, is open, is of the
  intent's project, and for a manager's start is the one it holds the seat of, which the
  rules fill in). A manager's seat is set by the user's event (`workspace.manager_set`) or
  by the end of the user's own start: `workspace.manager_started` is the user's alone and
  names the place the service made; `workspace.manager_start_seated` is workriver's alone
  and core's `prepare` accepts it only for that workspace's pending start, when no event
  touched the seat since (by sequence, never by the seat's value), at the recorded place and
  shell, in the project's folder, for a session the records did not know before the start
  (none that holds a seat or has a task). No agent event sets a seat, a workspace or a
  project; a new kind that does is `Body::user_only`, or `Body::service_only` under a rule
  of `prepare` that ties it to a user's event. `workspace.manager_started` is recorded only
  by the start action (`/api/append` refuses it), and `template.set` only by the action that
  reads the template's text (`/api/template`; `/api/append` refuses it too), so a template's
  steps and its text cannot differ; a unit's steps are placed by the rules from the template
  as it is, never from the request. The service adds to a seating only what
  it reads of the runtime, for the user's own event (`App::seating`: the one root the
  session's machine shows it at; its machine and folder; the pin), never a seat, but the
  seat of a start the user recorded, which it names and the rules check; a start's seating
  goes through `App::record` in the same order as every seat change (`appointing`, the
  seat before, `tell_of_seat`). A seated
  session's root is kept (`App::one_place`, `see_roots`): it comes back by itself only on
  the seat's machine and in its folder, anything else is refused until the user seats it.
  What is sent to or asked under one appointment (`Seat.since`) never reaches another
  (`appointed`, and `Held.seat` as `App::give` checks it). The rules never read an intent's project from its units
  or from a folder no registered project holds (`intent_project`). Reading is
  scoped the same way: a route that
  returns records goes through `App::view` (the user sees all; an agent sees all but the
  conversations of workspaces whose seat it does not hold, `State::conversations_of`,
  unless it is on an undelivered blind task, then only `State::blind_view`; nobody else
  reads). A new read route that skips it breaks blind reviews and lets one workspace's
  manager read another's conversation.
- Read `DESIGN.md`, and the file of `docs/design/ui/` for the part you change, before
  changing anything in `frontend/`.
- Test data files live in a `__fixtures__/` folder beside the tests that read them.
- The whole suite runs in CI, on Linux and macOS, on a pull request to `next`; never on this
  machine. While working, run the tests of what you change. Open the pull request as a draft
  and mark it ready when the work is done: only then does macOS run. Before a merge one check is
  read, `whole-suite` of the last run: green only when every job ran on both systems. Look at a
  run with one `gh run view <id>` at most every three minutes, never `gh run watch` and never a
  loop: all agents share the account's API limit. A red run is read from its `result` job and its
  artifacts (`docs/design/next/code.md` section 6), not run again here or there. A test that
  passed only when run again is reported to the manager, to be cured: `result` names the page's;
  the product path's stand in the summaries of `product` and `macos`, on a green run too.
- Runtimes come from mise (node, rust). Do not install tools globally; keep dependencies
  inside the project.
