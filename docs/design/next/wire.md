# next: the wire's types, the thin task row, an intent's state words (W1)

The main document is [README.md](README.md); the page is [page.md](page.md), whose section
21.2 has the API's rules. This file is unit W1 of the cutover plan: it closes the
architecture review's P1-6 (the wire written twice; an unknown card kind blanks a
channel), P1-7 (the left column does not say an intent is stuck), P2-13 (what may be done,
judged again in the page) and P2-12's thin task row. It moves to `page.md` 21.2 and to
README 5.2 before its branch is merged, and is then removed.

Paths: `B/` = `crates/workriver/src/`, `W/` = `frontend/web/src/next/`.

## 1. What is there today

- **Written twice**: the service's answers by hand (`B/http/wire.rs`, 50 functions of
  `json!`, and 206 more `json!` in `B/http/`; states spelt by `wire::word` over `Debug`);
  the page's again (`W/api/types.ts`, 76 declarations; 29 answer shapes and 31 bodies
  inline in `W/api/calls.ts`), joined by one cast (`W/api/client.ts:98`). Drift already
  there: the task list sends tasks whole while the page types ten fields; `Team.lead`;
  a card's kind is free text (`B/work/posts.rs`) and `Records.tsx:117` throws on one it
  does not know, with no error boundary in `W/`: one card blanks its channel for good.
- **The left column** draws four words from the intent's row alone
  (`W/projects/words.ts:21`); what may be done is decided in the page
  (`words.ts:37-57`, `W/agents/line.ts:34-38`) and judged again by the writes.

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
   A read's refusal codes are listed with its route in [page.md](page.md) 14.1.
   For example, `diff.git_too_old` uses `Refused.params` for the Git versions
   `found` and `required`. Both are strings.
2. **Unit-like states derive in place**, in their own module (`TaskState`, `AgentState`,
   `TeamState`, …): `#[derive(Serialize, TS)] #[serde(rename_all = "snake_case")]`, and the
   wire passes the value, so the one spelling is serde's. `wire::word` spells by serde where
   text is needed (a map's key, a refusal's list of words) and goes with the last `json!`.
   The store keeps its own spelling tables; the two are separate. `Role` is the chat crate's
   (`workriver-chat`), where the orphan rule keeps the derive: that crate takes ts-rs too,
   or the wire holds a `Role` of its own with a `From`. W1b decided the second
   (`B/http/wire/agents.rs`): the chat crate takes no serde at all, and an exhaustive `From`
   fails to build when a role is added. The ids of other crates (`MachineId`, `ProjectId`,
   a chat `MessageId`) are the same case: a wire struct holds their text.
3. **Ids**: the `id!` macro (`B/ids.rs`) gives each id `Serialize` as its text and
   `#[ts(type = "string")]`; an id of another crate (`MachineId`, a chat `MessageId`) is a
   field `#[ts(as = "String")]`.
4. **An addition** (rule 1: absent, not null) is `Option<T>` with
   `#[serde(skip_serializing_if = "Option::is_none")]` and `#[ts(optional)]`, so `t?: T`; a
   nullable addition (`team`: absent, or null when there is none) is `Option<Option<T>>`
   with the same two, so `t?: T | null`. A field given the first and not the second comes
   out `t: T | null`: the committed file shows it in the diff, which is where it is caught.
   **A request body** says what serde takes, no narrower. One rule, once per request
   struct: `#[ts(optional_fields = nullable)]`, so every `Option` field is `t?: T | null`
   (serde takes it left out or null). Two cases need a field attribute, because ts-rs
   reads `#[serde(default)]` only together with `skip_serializing` (`optional.rs`, `apply`),
   which a request has no reason to carry: a defaulted field that is not an `Option`
   (`TaskIn`'s `blind`, `after`; `DeliverIn`'s `findings`; `TodoIn`'s `text`) takes
   `#[ts(optional = nullable)]`, which leaves its type as it is, so `t?: T` (left out takes
   the default, null is refused, as serde does); an edit's three-way field
   (`Option<Option<T>>` read by `present`: left out, null, or a value) takes `#[ts(optional)]`,
   so `t?: T | null`. A field whose type is overridden (`AnswerIn`'s `answer`, a JSON value)
   names its optionality on itself, as the struct's rule does not reach a `type`.
   The test is `W/api/__fixtures__/requests.ts`: the smallest lawful body of each request
   type and each of its `Option` fields given as null, which only `tsc` reads; a declaration
   narrower than the service fails to compile.
5. **Tagged unions are struct variants.** serde's internal tag refuses a newtype variant of
   a number at run time ([serde](https://serde.rs/enum-representations.html): "works for
   struct variants, newtype variants containing structs or maps, and unit variants"). So
   `Situation::ClosedRunning(usize)` becomes `ClosedRunning { running: usize }`, the
   newtypes of an id (`By::Agent(id)`, `AddedBy::Agent(id)`) become `Agent { agent }` (the
   same JSON as today), and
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
   for the same types. It is `W/api/wire.ts`, committed. Its first line is ts-rs's fixed
   note, past whose length the merge seeks (`src/export.rs:26, 181`); the test adds its own
   line, naming the command that writes the file, after the export. A JSON value is
   `#[ts(type = "unknown")]` on its field: ts-rs's `serde-json-impl` would export
   `JsonValue` into a second file (`src/serde_json.rs`).
   A map with text keys comes out as a required index (as today's `Record<string, Named>`),
   one keyed by an enum (`task_counts`) with optional keys: both right. ts-rs's feature
   `no-serde-warnings` is on: it does not parse `deserialize_with` (`http/todos.rs:122`,
   `http/intents.rs:167`) and would warn at every compile.
9. **The test**: `B/http/wire/typescript.rs`, one `#[test]` that calls `export_all` for
   the root answer types into a temporary folder and compares the file with the committed
   one, byte for byte; it fails naming the command that writes it,
   `WIRE_WRITE=1 cargo test -p workriver --lib http::wire::typescript`, which writes the
   folder's file instead. **Committed, not generated at build**: the page's build does not
   run cargo, every change of the wire is a visible diff in review, and the page's type
   check (`pnpm build`) runs on what is committed.

`#[ts(export)]` is not used: it would make every `cargo test` write into `frontend/`.

## 3. A value the page does not know

**Two halves, by who owns the value.**

**What the service owns is closed: a value outside its type is our own bug.** That holds
only if the page meets no service of another build, and nothing holds it today: sessions
end at a start only through the development entry (`access::end_sessions`, called from
`B/dev/user.rs:128`), and C3 keeps sessions across starts. So **W1c makes it hold**:

- **Another build is found, and the page does not reload itself.** `vite build` makes one id per build, compiled into the
  page as a constant and written beside it as `dist/build.txt`; the service reads that
  file from its embedded build (`B/http/shell.rs`) and names it on every API answer (a
  header, `x-workriver-build`) and in the stream's first event. `client.ts`,
  `stream.ts` and `session.ts` compare it with the page's own before they hand anything
  on or act on it (a 401 drops no session, a sign-out ends none, a notice counts only
  after a first event that reads as one). On a
  difference the page stops, keeps what is on screen and shows one fixed line with a
  reload control; it never loads the document again by itself (an automatic reload
  discards unsent text and can loop). **The manager's decision of 2026-12-13**, which the
  user let go on as it is for now («14条 先这么推进»). Stopped, it hands on no answer whose
  headers come after the stop, whatever build they name (its request's promise never
  settles); after the stop no new request is sent (no sign-in either: a code that comes
  later stays in the address, for the reload to exchange) and no stream is opened or
  reopened; an answer whose headers named this page's build before the stop is still
  delivered to its caller, its body read to its end (**the manager's decision** of
  2026-12-13, not the user's, from the re-check of W1c: that answer is this build's data,
  and the stop is against another build's). The line is "workriver was updated: reload
  this page". A sign-in
  answered by another build keeps the session it gave (the code is spent; the next
  document uses it) and stops. Under `vite serve` the page's id is `dev` and is not
  compared (that page is no build). **C3 merges after W1c.** As
  built: `vite.config.ts` defines `__WORKRIVER_BUILD__` and emits `build.txt`;
  `W/api/build.ts` holds the page's id, the compare (`otherBuild`: never for `dev`, never
  for an answer that names none) and the document's one `Stop`; `W/app/Connection.tsx`
  draws the line in the connection bar's place; `B/http/shell.rs` reads `build.txt` once
  (`none` for an embedded build without one); `B/http/answer.rs` names it on every API
  answer (`/api` and under it, `answer::is_api`), refusals and unknown routes included,
  never on the shell's own files; the stream's first event is `Opened { stream, build }`.
- **No decode at run time.** The cast in `client.ts` stays the one place bytes become
  types.
- **Fail-fast**: every switch over an enum the service owns is exhaustive with
  `satisfies never` (`Records.tsx:117` already is); with `RecordKind` generated, a kind
  with no arm does not compile. At run time the default arm still throws, so a row's fault
  reaches its boundary. A field the service always sends to this caller is never filled
  in when it is missing: where one answer type serves several callers or forms of a route
  and marks it optional (a machine's `sign_in`, the user's; the open to-dos' `archived`;
  a start's `intent`), `calls.ts` asserts it and refuses the answer as `Broken` (a
  receipt not read back stays one).
- **One drawn fallback row**: an error boundary around each message row of the
  conversation list draws "this message cannot be shown" with the message's id and logs
  the error; the rest of the channel draws. No other boundary.

**What a harness states is not ours: the page draws a value it does not know.** These pass
through the sidecar as the harness gave them, and a harness's upgrade changes them, so on
the wire they are `string` or `unknown` (a JSON value), never a closed union, and the
page shows an unknown one as itself (its text, or the JSON as text), never throws:

| Field | Today | Typed at the sidecar's frame by |
|---|---|---|
| an agent's `unusable_reason` | `String` (`protocol.rs`, `Unusable`) | R1 (a frame change) |
| an approval's `kind` | `String` (`B/inputs/mod.rs:57`) | R1 ("the offer one enum") |
| an approval's `form` | JSON (`protocol.rs:143`, `Offer::Form`) | R1 ("the offer one enum") |
| a form's answer | JSON (`delivery::Answer::Form`, `http/inputs.rs:135`) | R1 ("the form's answer typed") |
| an output row's `kind` and `body` | `String`, JSON (sidecar `file.rs:60`, `http/agents.rs:207`) | no unit yet (section 8) |

Until each is typed there, the page keeps its own reader of it (`Form`, `Question`, an
output body's parts), which takes the `unknown` and draws what it does not know as itself.
As built, they are `W/api/harness.ts`, the one hand-written file of the wire besides
`Receipt<T>`: `OptionId`, `ApprovalKind` with `approvalKind` (null for a kind it has no
drawing of), `Form` and `Question` with `formOf` (every field it reads checked),
`formAnswerOf`, `fieldsOf` (a JSON value read as an object's fields), `OutputKind`,
`OutputRead` with `outputRead` (the body kept as it came, its `fields` beside it),
`DeltaOf`.

**Knowing a kind or an option decides only how it is drawn** (the user, 2026-12-13): no
behaviour, no enabling and no notice depends on it. A request of a kind with no drawing of
its own is headed by its kind and shown as it came (its summary, where it runs, the whole
request as text); its options are each enabled under the card's one rule (one that accepts
once everything that decides it is on the card, whole; for such a kind, the request), and
its form is filled in as any other. An option with no words of the page's is drawn with the
harness's label (else its id) and its terms as they came, and is chosen as any other once
they are on the card. A form of a shape the page cannot read, and an answer of one, are
shown as the JSON they are. An output row of a kind with no drawing is its kind, with its
body folded as the JSON it came as, whatever value that is. An unusable reason without
words is said as the harness stated it. The service's chat page answer is `ChatPage` (the
page has its own `Conversation`, a place), and `Names` is a transparent map.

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
Measured on the year set (seed 1, release build): the large intent's list was 2,810,940
bytes (1,874 a row) and is 469,790 (313 a row); a warm read went from about 30 ms to 5 ms.
One task's detail is 1,037 bytes, the same before and after.

## 5. An intent's state words, and what may be done

**One function in the service**: `views::intent::shown(intent: &Intent, team:
Option<&Team>, lead: (&Agent, &Closes), needs: u32) -> Shown`, pure, from stored facts
alone: it reads the teamlead's row and its `Closes` and does **not** call
`views::agent::situation`, which needs a machine's look kept in memory and the clock
(`B/views/agent.rs:139`, `B/agents/looks.rs`); no row of the table needs either. README
5.2's table, the first row that holds:

| Word (`Shown`, tag `word`) | Holds when | Facts read | Written in the product by |
|---|---|---|---|
| `abandoned`, `done` | the intent's state | `intent.state` | W14; `done`: W17, which needs a finished team (the reactions unit) |
| `draft` | the intent's state | `intent.state` | W8 |
| `cut_off` | **not in W1**: built with N5's L4 (the user, 2026-12-09) | — | — |
| `close_in_progress` | a close of the teamlead's present start arrived and is not accounted for | `Closes::owed()` (its delivery rows of kind close for its generation; `closed_generation`, `close_outcome`) | the reactions unit (a started teamlead) |
| `start_failed { reason }` | `team.failed` | `team.state`, `team.fail_reason` | the reactions unit |
| `waiting_to_start` | delegated, no team row for the intent's machine, or `starting` | `work::team` | W12 |
| `needs_you` | its needs-you number is above zero | `needs::counts` (read already) | an unread message that @s the user, today; a waiting gate and a pending approval: the reactions unit |
| `teamlead_closed { by }` | team `working`, teamlead `closed` | the row's state, `Closes::by()` | the reactions unit |
| `stuck { lead, reason }` | team `working`, teamlead `stopped` or `lost` | the row's state; `team.fail_reason` | the reactions unit |
| `waiting_for_quota { since_ms }` | teamlead's `unusable_reason` is `quota` | its row | the reactions unit |
| `finished` | `team.finished`, intent delegated | `team.state` | the reactions unit |
| `under_way` | `team.working` | `team.state` | the reactions unit |

"The reactions unit" is the daemon's consumer's pass, which runs the reactions X1, X2,
X3 and X17 (permissions.md 7.3; code.md 2): X1 writes the team row and claims its
teamlead, X17 makes a gate wait, X2 stops an abandoned intent's team and closes its agents,
X3 closes a finished team's teamlead. These reactions supply the team, gate and agent
states used in the table and let a finished team meet W17's close requirement. The page
already offers `done` for a finished team. Its left column shows only `draft`, `delegated`,
`done` and `abandoned`. W1 still has to draw the detailed states of a delegated intent
listed above, except for `cut_off`, which comes with L4.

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
`start_again: bool` by W13's predicate for a teamlead and W6's for a manager. The one
drift there is today: the page offers start again for a `lost` teamlead
(`W/projects/words.ts:43`) and W13 refuses it (`B/work/mod.rs:551`); W1e's test of the acts
names that case.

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
| **W1a** generator and vocabulary | ts-rs in `crates/workriver`; the unit-like states derive and the wire spells them by serde; `RecordKind` and the posts take it, and a stored kind that is none of them is a broken store; the test and its write mode; `wire.ts` first generated (the states); `types.ts` imports them | `Cargo.toml`, the states' modules, `B/http/wire.rs`, `B/work/posts.rs`, `B/merges/posts.rs`, `B/agents/mod.rs`, `B/delivery/posts.rs`, `B/http/wire/typescript.rs`, `W/api/wire.ts` | 350 | The staleness test; the suite green |
| **W1b** answers as types (service) | `wire.rs` into `B/http/wire/` structs; `id!` and `Role` derive (item 3, item 2); every handler's answer a type; `Situation` by name, with `line.ts`'s switch on the names and the `Situation` of `types.ts` it reads; the `value()` producers (`CloseOutcome`, `Listed`, the sweep's report) typed; the request structs derive `TS` | `B/http/*.rs`, `B/ids.rs`, `B/views/agent.rs`, `B/agents/runtime.rs`, `B/agents/sidecars/sweep.rs`, `W/agents/line.ts`, `W/api/types.ts` | 1,050 (−800) | The route tests of rule 1 unchanged and green: the JSON is the same but `situation.row`; the agents e2e |
| **W1c** the page on the generated file, and one build | `types.ts` removed but the harness's readers (section 3); `calls.ts` names the answer and body types; the message row's boundary; the build id (`vite.config.ts`, `dist/build.txt`, the header and the stream's first event, the compare in `client.ts` and `stream.ts`) | `W/api/*.ts`, `W/chat/` list row, `vite.config.ts`, `B/http/shell.rs`, `B/http/mod.rs`, `B/http/changes.rs` | 400 (−700) | `pnpm build` (the type check); a vitest of a row whose card throws: one fallback row, the rest drawn; a vitest: an answer or a first event of another build stops the page, of `dev` does not; an e2e: the stop and its line; an unknown approval kind and output kind drawn as they came |
| **W1d** the thin task row | `work::tasks` reads rows and `after`; `TaskRow`, `TaskDetail` flattened | `B/work/mod.rs`, `B/http/intents.rs`, `B/http/wire/work.rs` | 150 | A service test: the list carries none of the detail's keys, as the user and as a blind worker; the list's bytes on `year` before and after, recorded as evidence |
| **W1e** words and acts | `views::intent`; the predicates taken out of W13, W16, W17 and W6; `teams_of`, `teamleads_of`; `IntentLine`; the agent's `start_again`; the page's words, acts and dictionaries | `B/views/intent.rs`, `B/views/mod.rs`, `B/work/mod.rs`, `B/agents/mod.rs`, `B/store/` (two reads), `B/http/projects.rs`, `W/projects/*`, `W/agents/line.ts`, `src/i18n/next/projects/*` | 700 | One Rust test per row of the table on the pure function (the mapping); one per act that the read and the write agree (each write refused exactly where its act is absent; a `lost` teamlead has no start again); an e2e of the left column on seeded intents, which tests the drawing only. **Through the product path** (delegate through the API with a scripted harness, no seed: the row reads waiting to start, then under way; a start that fails reads start failed with its reason; and so for each word of the reactions unit): written here and marked as waiting on the reactions unit, turned on by it; never made to pass by calling `work::start_team` or another inner function |

About 2,650 lines changed (the plan sized W1 at 2,500). Order: W1a, then W1b, then W1c and W1d
(either order), then W1e. W1e's e2e and W1c's e2e run are the heavy tests.

## 7. Hand-written shapes, before and after

| | Before | After |
|---|---|---|
| Page: wire declarations | 76 in `types.ts` (694 lines), 29 answer shapes and 31 bodies inline in `calls.ts`, `Refusal`, `Notice`, `First` | `wire.ts` is generated; what stays by hand: `Receipt<T>` (the client's own union) and the readers of what a harness states (`Form`, `Question`, an output body's parts), until R1 and the output rows' unit type them |
| Service: answers by hand | 50 functions of `json!` in `wire.rs`, 206 `json!` elsewhere in `B/http/` | 0 `json!` building an answer; about 85 types derived once |
| State spelling | `wire::word` over `Debug`, and each enum again in `types.ts` | `rename_all` on the enum, once |
| What may be done | the page's `actsOf`, `stateAct`, `managerStartable`, `teamAllows`, judged again by the writes | the writes' predicates, read once |

## 8. Not in W1

- **Cut off**: N5's L4 (decided). One reader per route: W2.
- **Seven words and the act `done`** wait on the reactions unit (section 5), which the
  manager puts in the plan's step 1, after R1 and before L1; their product-path tests are
  W1e's, waiting on it.
- **The values a harness states** (section 3's table) are typed at the sidecar's frame by
  R1; **an output row's `kind` and `body` have no unit yet**: the manager's to name.
- **An agent's other acts** (stop, close, end its processes, end these) stay a drawing of
  its row in `W/agents/line.ts`; only `start_again`, which a rule of another record (its
  team) decides, comes from the service.
- **README 5.2's `waiting_for_quota`** holds whatever the teamlead's state, and the fact is
  cleared only by `usable`, a hello or a new start, not by a close: a finished team whose
  closed teamlead last stated quota reads "waiting for quota". README's to settle (the row
  only while the teamlead is not closed): named for D1. W1 builds the row as README has it.
- **"Closing N agents"** on an abandoned intent's row (page.md 4) is not built and is not one
  of the twelve words: a unit of its own.
- **The present attempt** walked one request a step (`W/projects/sources.ts:67-91`) and the
  names `i14#5` built on both sides (P2-13's other two examples): the first is a read
  count, W2's; the second is a display of the stored `no`, not a rule.
