# next: the wire's types, the thin task row, an intent's state words (W1)

The main document is [README.md](README.md); the page is [page.md](page.md), whose section
21.2 has the API's rules. This file is unit W1 of the cutover plan: it closes the
architecture review's P1-6 (the wire written twice; an unknown card kind blanks a
channel), P1-7 (the left column does not say an intent is stuck), P2-13 (what may be done,
judged again in the page) and P2-12's thin task row. It moves to `page.md` 21.2 and to
README 5.2 before its branch is merged, and is then removed.

Paths: `B/` = `crates/workriver/src/`, `W/` = `frontend/web/src/next/`.

## 1. What is there today

- **The service** writes every answer by hand: `B/http/wire.rs` (581 lines, 50 functions of
  `json!`) and 206 more `json!` in the other files of `B/http/` outside their tests.
  Unit-like states are spelt by `wire::word`, which turns a variant's `Debug` text into
  snake case.
- **The page** writes the same shapes again: `W/api/types.ts` (694 lines, 76 declarations),
  29 answer shapes inline in `W/api/calls.ts`, and the request bodies of its 31 posts. The
  seam is one cast, `W/api/client.ts:98` (`as T`).
- **Drift already there**: `GET /api/intents/{id}/tasks` sends every task whole (text,
  delivery note, evidence, findings, notes: `B/http/intents.rs:84`, `wire::task`) while the
  page types a ten-field row; `Team.lead` is never null at the service and nullable at the
  page; a card's kind is free text (`B/work/posts.rs`, `kind: "finding"`) and
  `W/chat/cards/Records.tsx:117` throws on one it does not know, with no error boundary in
  `W/`, so one card blanks its channel for good.
- **The left column** draws four words from the intent's row alone
  (`W/projects/words.ts:21`, "5.2's words are absent"); the sidebar's answer carries no
  team and no teamlead (`B/http/projects.rs:139`). What may be done is decided in the page
  (`W/projects/words.ts:37-57` `actsOf`, `stateAct`, `managerStartable`;
  `W/agents/line.ts:34-38` `teamAllows`) and judged again by the service's writes.

## 2. The generator: ts-rs, its file committed, a test that fails when it is stale

**Chosen: [ts-rs](https://github.com/Aleph-Alpha/ts-rs) 12.0.1** (MIT; released
2026-01-31; MSRV 1.78, ours is 1.100; 13.7 million downloads in the last 90 days). Its only
non-optional dependencies are its macros and `thiserror` 2, which the tree has.

| Crate | Version, licence | Why not |
|---|---|---|
| ts-rs | 12.0.1 stable, MIT | Chosen |
| [specta](https://github.com/specta-rs/specta) + specta-typescript | 2.0.0-rc.29 (2026-12-08) and 0.0.16, MIT | Version 2 has been a release candidate for 29 releases; the last stable, 1.0.5, is of 2023-07-17. A one-way wire on a release candidate |
| [typeshare](https://github.com/1Password/typeshare) | 1.0.5, core 1.13.4, MIT OR Apache-2.0 | Needs its own command line (`cargo install typeshare-cli`), and refuses `flatten`: typeshare-core 1.13.4 `src/error.rs:57`, "The serde flatten attribute is not currently supported" |
| tsify | 0.5.8 | Made for `wasm-bindgen`; we have no WebAssembly |

What ts-rs says of serde, as this code uses it (README of 12.0.1, "Serde Compatibility"):

> With the `serde-compat` feature (enabled by default), serde attributes are parsed for
> enums and structs. Supported serde attributes: `rename`, `rename-all`,
> `rename-all-fields`, `tag`, `content`, `untagged`, `skip`, `skip_serializing`,
> `skip_serializing_if`, `flatten`, `default`
>
> **Note**: `skip_serializing` and `skip_serializing_if` only have an effect when used
> together with `#[serde(default)]`.

and of `Option` ([docs.rs, the `TS` derive](https://docs.rs/ts-rs/12.0.1/ts_rs/trait.TS.html)):

> **`#[ts(optional)]`** May be applied on a struct field of type `Option<T>`. By default,
> such a field would turn into `t: T | null`. If `#[ts(optional)]` is present, `t?: T` is
> generated instead.

**How it is used** (each said once):

1. **Answers are types.** Every JSON answer and request body of `B/http/` is a type
   `#[derive(Serialize, TS)]` (requests: `Deserialize, TS`; the 37 request structs exist
   and gain the derive). The records of `wire.rs` become structs in `B/http/wire/`, one file
   per area, each built by `From<&Record>`; a handler returns `axum::Json<Answer>`. A list
   is `Items<T> { items: Vec<T> }`, a paged read `Page<T> { items, next }` (generics are
   ts-rs's). No answer is built with `json!`: the only `json!` left is the position key
   inside `wire::position`, which the page reads as opaque text.
2. **Unit-like states derive in place**, in their own module (`TaskState`, `AgentState`,
   `TeamState`, `Role`, …): `#[derive(Serialize, TS)] #[serde(rename_all = "snake_case")]`.
   `wire::word` goes. The store keeps its own spelling tables; the two are separate.
3. **Ids**: the `id!` macro (`B/ids.rs`) gives each id `Serialize` as its text and
   `#[ts(type = "string")]`; an id of another crate (`MachineId`, a chat `MessageId`) is a
   field `#[ts(as = "String")]`.
4. **An addition** (rule 1: absent, not null) is `Option<T>` with
   `#[serde(skip_serializing_if = "Option::is_none")]` and `#[ts(optional)]`, so `t?: T`; a
   nullable addition (`team`: absent, or null when there is none) is `Option<Option<T>>`
   with the same two, so `t?: T | null`. A field given the first and not the second comes
   out `t: T | null`: the committed file shows it in the diff, which is where it is caught.
5. **Tagged unions are struct variants.** serde's internal tag refuses a newtype variant of
   a number at run time ([serde](https://serde.rs/enum-representations.html): "works for
   struct variants, newtype variants containing structs or maps, and unit variants"). So
   `Situation::ClosedRunning(usize)` becomes `ClosedRunning { running: usize }`, and
   `Situation` is `#[serde(tag = "row", rename_all = "snake_case")]`: its rows travel by
   name (`closing`, `closed_running`), not by page.md 5.3's number; each variant's doc names
   its number.
6. **A card's kind is one enum**, `RecordKind` in `B/work/posts.rs` with the kinds of
   `merges`, `agents` and `delivery`; every post takes it and gives the chat crate its
   code. `views::messages` reads the stored text back into it; a text that is none of them
   is the store's broken-row fault, as any stored state is (no new rule).
7. **Numbers**: the generating test builds `ts_rs::Config::new().with_large_int("number")`;
   ts-rs's default for `i64`/`u64` is `bigint`, which `JSON.parse` never gives.
8. **One file**: every type has `#[ts(export_to = "wire.ts")]`; ts-rs writes all of them
   into that one file, declarations sorted (`export.rs`, `merge`), so it is the same bytes
   for the same types. It is `W/api/wire.ts`, committed, its first line saying it is
   generated and by which test.
9. **The test**: `B/http/wire/typescript.rs`, one `#[test]` that calls `export_all` for
   the root answer types into a temporary folder and compares the file with the committed
   one, byte for byte; it fails naming the command that writes it,
   `WIRE_WRITE=1 cargo test -p workriver --lib http::wire::typescript`, which writes the
   folder's file instead. **Committed, not generated at build**: the page's build does not
   run cargo, every change of the wire is a visible diff in review, and the page's type
   check (`pnpm build`) runs on what is committed.

`#[ts(export)]` is not used: it would make every `cargo test` write into `frontend/`.

## 3. A value the page does not know

**One rule: the page meets only a service of its own build, so a value outside its type is
our own bug.** The page is compiled into the binary, so page and service are one build;
and today a tab cannot outlive the service it came from: a start ends every session
(`B/access/mod.rs:607`), the next request is a 401, and the client navigates the top
document to `/sign-in` (`W/api/client.ts:85`), a fresh page. That changes with C3 (stored
sessions): **the reload on another build is W2's and must be merged before C3**, as the
plan has it (W2 in step 2, C3 in step 3).

So inside W1:

- **No decode at run time.** The cast in `client.ts` stays the one place bytes become
  types; the types are the service's own.
- **Fail-fast**: every switch over a service enum is exhaustive with `satisfies never`
  (`Records.tsx:117` already is); with `RecordKind` generated, a kind with no arm does not
  compile. At run time the default arm still throws.
- **One drawn fallback row**: an error boundary around each message row of the
  conversation list (the one list a card is drawn in) draws "this message cannot be shown"
  with the message's id and logs the error; the rest of the channel draws. No other
  boundary, and no fallback inside a card.

## 4. The thin task row

`GET /api/intents/{id}/tasks` answers `Items<TaskRow>`, the ten fields the page already
types and its four readers use (the flow, `W/intents/nodes.ts:25`; the agents view; a
thread's head; `@` completion): `id`, `intent`, `no`, `line`, `kind`, `title`, `state`,
`agent`, `blind`, `after`. Everything else is `GET /api/tasks/{id}`'s, whose `TaskDetail`
is `TaskRow` flattened with the rest (text, thread root, delivery note, evidence,
findings, notes, a gate's answers).

`work::tasks` reads the task rows and their `after` (`deps_of`) and nothing else: today's
`details` also reads findings, evidence, notes and every delivery note's text from chat
(`B/work/mod.rs:1531-1563`). Blind workers keep R8: their one task, as a row.

**Size on the year set's large intent** (1,500 tasks, 4,000 findings; perf.md 1), estimated
from the generator's texts (`B/dev/seed/words.rs`; not measured): a thin row is about
330 bytes of JSON, 0.5 MB for the list. Whole, the delivery notes alone (an implementation's
is long, 2 to 20 KB, three times in ten) and the findings (about 300 bytes each, 1.2 MB)
make it several MB, about ten times more, read by three readers at every `work` notice
while that intent's flow and a thread are open. The slice measures it (section 6, W1d).

## 5. An intent's state words, and what may be done

**One function in the service**: `views::intent::shown(intent, team, lead, needs) -> Shown`,
pure, beside `views::agent::situation`, which it uses for the teamlead. README 5.2's
table, the first row that holds, from these stored facts:

| Word (`Shown`, tag `word`) | Holds when | Facts read |
|---|---|---|
| `abandoned`, `done` | the intent's state | `intent.state` |
| `draft` | the intent's state | `intent.state` |
| `cut_off` | **not in W1**: built with N5's L4 (the user, 2026-12-09: nothing of a cut-off machine before N5) | — |
| `close_in_progress` | a close of the teamlead's present start arrived and is not accounted for | the teamlead's `Closes` (`agents::closes`: its delivery rows of kind close for its generation; `closed_generation`, `close_outcome`): `owed()`, the situation's rows 1 to 4 |
| `start_failed { reason }` | `team.failed` | `team.state`, `team.fail_reason` |
| `waiting_to_start` | delegated, no team row for the intent's machine, or `starting` | `work::team` |
| `needs_you` | its needs-you number is above zero | `needs::counts` (read already) |
| `teamlead_closed { by }` | team `working`, teamlead `closed` | the teamlead's row, `Closes::by()` |
| `stuck { lead, reason }` | team `working`, teamlead `stopped` or `lost` | its row's state; `team.fail_reason` |
| `waiting_for_quota { since_ms }` | teamlead's `unusable_reason` is `quota` | its row |
| `finished` | `team.finished`, intent delegated | `team.state` |
| `under_way` | `team.working` | `team.state` |

The match is exhaustive over the team's state; a delegated intent whose team is `stopped`
cannot be written (X2 stops only an abandoned intent's team, `B/work/mod.rs:744`), and is
the broken-row fault, as is a delegated intent with no teamlead row (made with the intent).

**What may be done**: `acts: Vec<IntentAct>` (`edit`, `lead`, `delegate`, `start_again`,
`abandon`, `supersede`, `split`, `done`), each by **the predicate its write uses**, taken
out of the write into a function the write and the read both call: `open` and `draft`
(there already), W13's (from `start_team_again`, `B/work/mod.rs:534-561`: team neither
finished nor stopped; failed, or the teamlead ended; closed by the user only for the user),
W16's (delegated) and W17's (from `done`: team finished, every agent closed, no approval
pending; the last two read only for a finished team). An agent's answer gains
`start_again: bool` by W13's predicate for a teamlead and W6's for a manager.

**Where**: the sidebar's row and the ended list's row are one type,
`IntentLine { intent (flattened), needs, shown, acts }`; an ended row's `shown` and `acts`
come from its row alone, with no read. `views::sidebar` reads, in its one view, the
under-way intents' teams (a named batch read `work::teams_of`, one query) and their
teamleads' rows (`agents::teamleads_of`, one query) with each one's closes; 60 intents
under way on the year set.

**Removed from the page**: `intentLine`, `actsOf`, `stateAct`, `managerStartable` and their
tests (`W/projects/words.ts:15-57`, `words.test.ts:17-37`); `PickedLines`' computation
(`W/projects/IntentRow.tsx:143-145`; it still reads the teamlead for its chip);
`teamAllows` and the start-again rule in `W/agents/line.ts:34-38`; the `absent-part`
note of `W/projects/sources.ts:93`. The page keeps one presentation map: which words put
their act on the state line (page.md 4: start failed, teamlead closed, stuck with the
teamlead stopped, finished), shown only when `acts` holds it. The eleven words go into
the projects dictionary in English, Chinese and Japanese.

## 6. Slices

| Slice | What | Files | Lines | Tests |
|---|---|---|---|---|
| **W1a** generator and vocabulary | ts-rs in `crates/workriver`; `id!` and the unit-like states derive; `RecordKind` and the posts take it; the test and its write mode; `wire.ts` first generated (the enums and ids); `types.ts` imports them | `Cargo.toml`, `B/ids.rs`, the states' modules, `B/work/posts.rs`, `B/merges/posts.rs`, `B/agents/mod.rs`, `B/delivery/posts.rs`, `B/http/wire/typescript.rs`, `W/api/wire.ts` | 350 | The staleness test; the suite green |
| **W1b** answers as types (service) | `wire.rs` into `B/http/wire/` structs; every handler's answer a type; `Situation` by name; the `value()` producers (`CloseOutcome`, `Listed`, the sweep's report) typed; the request structs derive `TS` | `B/http/*.rs`, `B/views/agent.rs`, `B/agents/runtime.rs`, `B/agents/sidecars/sweep.rs` | 1,000 (−800) | The route tests of rule 1 unchanged and green: the JSON is the same but `situation.row` |
| **W1c** the page on the generated file | `types.ts` removed; `calls.ts` names the answer and body types; `line.ts` switches on row names; the message row's boundary | `W/api/*.ts`, `W/agents/line.ts`, `W/chat/` list row | 300 (−750) | `pnpm build` (the type check); a vitest of a row whose card throws: one fallback row, the rest drawn; e2e unchanged |
| **W1d** the thin task row | `work::tasks` reads rows and `after`; `TaskRow`, `TaskDetail` flattened | `B/work/mod.rs`, `B/http/intents.rs`, `B/http/wire/work.rs` | 150 | A service test: the list carries none of the detail's keys, as the user and as a blind worker; the list's bytes on `year` before and after, recorded as evidence |
| **W1e** words and acts | `views::intent`; the predicates taken out of W13, W16, W17 and W6; `teams_of`, `teamleads_of`; `IntentLine`; the agent's `start_again`; the page's words, acts and dictionaries | `B/views/intent.rs`, `B/views/mod.rs`, `B/work/mod.rs`, `B/agents/mod.rs`, `B/store/` (two reads), `B/http/projects.rs`, `W/projects/*`, `W/agents/line.ts`, `src/i18n/next/projects/*` | 700 | One Rust test per row of the table on the pure function; one per act that the read and the write agree (each write refused exactly where its act is absent); an e2e of the left column on seeded intents in each state |

About 2,500 lines changed, as the plan sized W1. Order: W1a, then W1b, then W1c and W1d
(either order), then W1e. W1e's e2e and W1c's e2e run are the heavy tests.

## 7. Hand-written shapes, before and after

| | Before | After |
|---|---|---|
| Page: wire declarations | 76 in `types.ts` (694 lines), 29 answer shapes and 31 bodies inline in `calls.ts`, `Refusal`, `Notice`, `First` | 0: `wire.ts` is generated; `Receipt<T>` (the client's own union) stays |
| Service: answers by hand | 50 functions of `json!` in `wire.rs`, 206 `json!` elsewhere in `B/http/` | 0 `json!` building an answer; about 85 types derived once |
| State spelling | `wire::word` over `Debug`, and each enum again in `types.ts` | `rename_all` on the enum, once |
| What may be done | the page's `actsOf`, `stateAct`, `managerStartable`, `teamAllows`, judged again by the writes | the writes' predicates, read once |

## 8. Not in W1

- **Cut off**: N5's L4 (decided). **The reload on another build** and one reader per route:
  W2, before C3 (section 3).
- **`unusable_reason` is free text** in the sidecar's protocol (`Unusable { reason:
  String }`); the page draws anything but `quota` as an expired sign-in
  (`W/agents/line.ts:120`). Typing it is a frame change: R1's. Until then the generated type
  says `string` and the page draws an unknown code as itself.
- **"Closing N agents"** on an abandoned intent's row (page.md 4) is not built and is not one
  of the twelve words: a unit of its own.
- **The present attempt** walked one request a step (`W/projects/sources.ts:67-91`) and the
  names `i14#5` built on both sides (P2-13's other two examples): the first is a read
  count, W2's; the second is a display of the stored `no`, not a rule.
