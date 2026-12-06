# next, revision 3.5: chat — channels and threads

**Status: FIXED NOW**, except section 9 (the page's components), which is direction for N4.
The main document is [README.md](README.md).

Chat is one module, the crate `workriver-chat`. It owns its tables. The work rules, the
agent runtime, the page service and the command line use it through the functions of
section 4 and never read or write its tables. It is a concrete service, not a plug-in
interface.

**Chat does not deliver.** How a message addressed to an agent reaches it, and the state
the page shows for it, is [delivery.md](delivery.md), the same for a message as for an
answer, a stop and a close. Chat writes the message with its order number, gives the form
it is handed in, and says whether a turn answered it.

## 1. Shape **[one-way]**

| | What | Who is in it | Owner |
|---|---|---|---|
| **Project channel** | One per project | The user, the manager | The manager |
| **Intent channel** | One per intent; usable once delegated | The user, the manager, that intent's teamlead and workers | The teamlead |
| **Thread** | Any message of a channel may have one; optional | As its channel | As its channel |

- A channel's main line is one line.
- **A thread is Slack's**: flat replies under one message of the same channel, the **root**.
  One mechanism: a message has an optional `thread_root`, a message id. A root is not itself
  a reply; a reply's root is in the same channel.
- **A task's thread** is the thread under the system message posted when the task is made.
  `task.thread_root` is that message. A task's text, its worker's questions, its delivery,
  its findings are replies there.
- Channels are not created: a project's id names its channel, an intent's id its channel.
  No channel table, no member table.
- The module does not know what a task or an intent is. It knows a **place**:
  `Place { channel: Project(id) | Intent(id), root: Option<MessageId> }`.

## 2. Messages

**`message`** — stream: the stream of the transaction that writes it
([data.md](data.md) section 2).

| Column | |
|---|---|
| `project_id`, `intent_id?`, `thread_root?` | The place |
| `author` | `human`, an agent's id, or `system` |
| `author_generation?`, `author_turn?` | For an agent: the turn it posted in, **only when the caller could say so with certainty**; else empty (section 3.2) |
| `kind` | `text` / `system` |
| `text` | Markdown |
| `record_kind?`, `record_id?` | A system message's record (section 7) |
| `recipient?` | **At most one**: `human`, `agent:<id>`, `manager`, `teamlead`; or none |
| `recipient_side?` | The side that answers for that recipient: `hub`, or the team's machine. Fixed when the message is written. Empty for `human` and for none |
| `order_no?` INTEGER | The order number of a message that has an agent or a role as its recipient: 1000 when the author is the user or the system, 2000 a manager, 3000 a teamlead, 4000 a worker ([delivery.md](delivery.md) section 6). **`post` computes it from the scope's `who`, once; nobody passes it and nothing changes it** |
| `ord?`, `void_at?` | When it is an input: [inputs.md](inputs.md) section 1.1. Every message written in P has an `ord`, and no other message has one; the write refuses either mismatch (section 4) |
| `resend_of?` | Built for resending, which is not done (the user's decision 113). Nothing sets it |

- Insert only. No edit, no delete. `void_at` is the one column that changes: the request
  to take the message back ([inputs.md](inputs.md) section 1.5). Because it is an
  update, the side that keeps the message's delivery does not find it by looking for new
  rows: [delivery.md](delivery.md) section 4.2 says how it is read (before every claim
  and hand, and by a reaction to the change).
- **A message has at most one @ recipient.** A name in the text is not an @. The page's
  input box lets the user pick one; `workriver chat post --to` takes one.
- A reference in the text is written `<@agent:ID>`, `<@human>`, `<#task:ID>`; what is stored
  is the id. Only the one picked recipient is prompted.

**Who the recipient is**

| Who wrote it | With an @ | Without |
|---|---|---|
| The user | The agent named | The channel's owner: `manager` in the project channel, `teamlead` in an intent channel or a thread of it |
| An agent | The agent named, or `human` | Nobody. It is in the channel and prompts no one |
| A system message | As section 7 says for its record | |

- `agent:<id>` is that agent and no other, for ever. Its side is where that agent lives.
- `manager` and `teamlead` are the role. The side is `hub` for `manager`, the intent's
  team's machine for `teamlead`. **The role is resolved to an agent by that side**: at the
  message's arrival when the role has a holder, else when it gets one; until then the
  delivery is `unclaimed` ([delivery.md](delivery.md) rows 2 and 3). The delivery row
  records which agent. When that holder is closed or replaced while the message still
  waits, it goes back to the role with its arrival number kept.
- **@manager in an intent channel is allowed.** The manager is prompted on the page
  machine's side, wherever the intent runs.
- `human`: no delivery. The message counts as unread for the user until read (3.3).
- A recipient the author may not reach (section 5) refuses the post, with the reason.
  `access` decides that, and resolves the user's post without an @ to the channel's owner,
  when it builds the routing: both rules are there and nowhere else. Chat checks only that
  what it is given fits: the recipient, its side and the place (`manager` with the page
  machine's side, `teamlead` in an intent channel with the machine of that intent's team,
  the user and nobody with no side), and that a post of the user has a recipient.
- **Chat does not know who holds a role.** The recipient's side resolves it.

## 3. Order, delivery, read

Three orders, each its own. **[one-way]**

| Order | What it decides | Given by |
|---|---|---|
| Arrival | In which order the user's inputs get their rows on the side they name | `ord` ([inputs.md](inputs.md) section 1.6) |
| Handing, per agent | Which waiting delivery an agent's sidecar is given next | Two stored integers: the smaller order number first, then the smaller arrival number ([delivery.md](delivery.md) section 6). Nothing else: no stream comes first, no channel head, no `created_at`, no `id` |
| Publication | Where a message stands in its channel | `pos` |

### 3.1 Publication

| Channel | Its ordering machine |
|---|---|
| Project channel | The page machine |
| Intent channel and its threads | The team's machine |

**`chat_order`** — key: `message_id`, `owner`. `project_id`, `intent_id?`, `thread_root?`,
`pos` INTEGER, `at_human` INTEGER. Written by the ordering machine: in P for the project
channel, in its machine stream for an intent channel. `pos` counts within a channel, its
threads included. `at_human` says the message's recipient is the user.

- **When the message's stream is the channel's ordering stream**, the order row is written
  in the same transaction as the message.
- **Otherwise** (the user or the manager posting in an intent channel, even one that runs on
  the page machine), the ordering machine writes the order row in a transaction of its own
  when the message is there, in `ord` order. Idempotent by its key. A backlog is placed
  a bounded number of messages per transaction (section 4, `order_arrived`), so other
  writes on that machine do not wait for the whole of it.
- Only an order row written by the channel's ordering machine is read.
- A message is in its channel once it has an order row. Until then the page shows it at the
  end: the **unplaced tail**, in `ord` order (every such message was written in P). The tail
  is read in pages like the rest (section 4, `read`); it is never returned whole.
- **An order row whose message is not here is not shown and not counted** (its message may
  have been in a voided tail of P). Reads and counts join to the message.
- **Delivery does not wait for another machine's order row.**
- An intent's channel cannot be used before the intent is delegated. After the intent ends,
  its channel can be read.

### 3.2 Delivery

**A message with an agent or a role as its recipient is a delivery of kind `message`**
([delivery.md](delivery.md)). It is handed to the agent's sidecar when the sidecar asks
and says it is free; the sidecar writes it to the harness as a prompt. "Between turns" is the
condition under which the sidecar asks, for every sender's messages alike. It is not a
principle (the user's decision 116, [delivery.md](delivery.md) section 8).

**A message is given to an agent in one form.** First a head written by workriver: who said
it; that sender's role, **taken from workriver's records, never from what the sender
claims**; the place (the channel and, if any, the thread's root); and the message's id.
Then the text as it is, line breaks kept. Chat builds the form (section 4, `form`); the
role is the one thing in it chat cannot read, so the caller passes it, from the records.

- There is no distinction between "instruction" and "content", and the product keeps no
  table of whose word counts as what. Whose word an agent follows is said in the agents'
  guides: the user's by everyone; a manager's by a teamlead in what is the manager's to
  coordinate; a teamlead's by its workers. **The order number is not that**: it only says
  whose message is handed first.
- Others' text gets no quote marks and none of the cleaning that went with them: it is not
  folded into one line and no quote character in it is replaced.
- **One thing is still removed: characters that hide text or reverse its display order**, so
  that the page and the agent see the same text. They are removed at the post, so the
  stored text is the shown and the delivered one. A text that is empty after that is
  refused, for every post.
- A system notice that carries someone's words names their author in the same way.
- Defences against an agent that sets out to deceive (a message that claims to be the
  user's) are not built: the head says who workriver knows the sender to be, and a model
  that cannot tell the two apart is to be replaced, not fenced.

**An agent that answers without naming a place answers in the place
of the message that started its turn, but only when the daemon knows that delivery for
certain** (the post carries its turn, and that turn is the one the delivery's evidence
names, and it is the only message delivered in that turn). Where it does not, the post without a place is refused: the agent names the place,
which the prompt gave it. The caller asks `delivery` for that message and chat for its
place before it authorizes and routes the post, so `post` always takes a place.

**What chat says about a turn's end.** When the turn a message's delivery took effect in
ends, the side asks chat whether it was answered (section 4, `replied`) and stores the
answer in `delivery.reply`:

- `answered`, when a message of that agent in the same place carries that `author_turn`;
- `not_answered`, **only when the sidecar states that it saw that turn's posts completely**
  (every post of the turn carried its turn, and none can still arrive) and none is in that
  place. No visible post is not evidence by itself;
- `ended` in every other case: the turn ended, and nothing is claimed about an answer.
  Also when the message is gone: there is no place left in which to check.

Further:

- `ended` may later become `answered`, when a post that certainly belongs to that turn
  arrives: the unit that posts tells `delivery`, and every message delivered in that turn whose
  message is in the post's place is answered; the others of the turn stay as they are. The
  place is the post's own, named or chosen as above. It never becomes `not_answered`.
- **`reply` is a fact about the turn, not a state.** The state says whether the message
  took effect, which is the harness's echo of it or the model's first output after it; an agent can use a message and answer
  nowhere.
- **A post's turn is recorded only when it is certain.** In N1 the stand-in says it. How a
  real harness makes it certain is N2's; where it cannot, the column is empty, and the page
  claims neither "answered" nor "not answered".
- "Read, not answered" is shown and nothing more. Nobody is chased.
- An agent speaks only by `workriver chat post`. Nothing is taken from its output.

What the page shows for a message ([inputs.md](inputs.md) section 1.2 has the five words):

| Shown | When |
|---|---|
| not delivered: B offline | No delivery row, and the recipient's machine is offline |
| not delivered: nobody holds the role | `unclaimed` |
| not delivered, with its place in the line and how long it has waited | `waiting`. The place is counted among the agent's waiting deliveries by the two numbers. **This is how starvation shows** (the user's decision 109) |
| not delivered: reason | `moot` |
| taken back | `taken_back` |
| in progress | `handed`, `taken` |
| took effect | `effect`; after the turn ended nothing more, or "read, not answered" for `not_answered` |
| did not take effect: reason | `no_effect` |
| cannot be confirmed | `unknown`, with the agent's present state and its output since |

**The page has one button on a message: "take back", on the user's own message while it
is unclaimed, waiting or not arrived** (the user's decision 111). There is no Resend.

### 3.3 The user's read position

**`chat_read`** (P) — key: `project_id`, `intent_id`, `thread_root`, `owner` (the two
optional ones stored as empty text when absent). `upto` (a `pos`).

- "Unread" means messages whose recipient is the user and that lie after `upto`: rows of
  `chat_order` with `at_human = 1` and `pos > upto` whose message is here, counted on the
  partial index of chat's record of the placed messages that are here
  (`chat_placed(project_id, intent_id, thread_root, orderer, pos, message_id) WHERE at_human =
  1`, data.md 6.3).
- **A read or a mark-read from the page carries the page machine it was loaded under:
  number and machine, with the channel and the root.** One that carries another page
  machine is refused, and the page reloads. A number alone is not enough: two machines can
  hold the same number. (After an emergency the positions of a voided tail of the project
  channel are used again.)
- **A stored read position is valid in the copy of P it is in.** It is a row of P: a
  machine that adopts another page machine's P adopts its read positions with it. Nothing is
  remapped. Positions of an intent's channel are its team's machine's and are not affected
  by a change of page machine.
- **A read position never moves back**: a mark-read below the stored `upto` changes nothing.
- Only the user has a read position.

## 4. The interface **[one-way]**

Written as Rust to fix the boundary; it is not the implementation.

```rust
/// Who acts, what it may read and where it may post, as the database says now; and the
/// page machine now. `access` builds it, anew at every call.
pub struct Scope { who: Who, read: Places, post: Places, hub: Hub }
pub enum Who { Human, Agent { id: AgentId, role: Role }, System }
/// A set of places, as a rule and not a list (section 5's table).
pub enum Places {
    All,                                             // the user; workriver itself
    Project(ProjectId),                              // a manager: the project channel and every intent channel of it
    Intent(IntentId),                                // a teamlead, a worker
    Thread { intent: IntentId, root: MessageId },    // a blind worker
}
/// The one fact of others chat needs: an intent channel's project and its team's machine
/// (the channel's ordering machine). A read of a record another stream writes, with three
/// answers (workriver-unit's `Read`): here, None only before the first delegation; not
/// here, when this copy does not hold the intent's row yet; or a fault. After the intent
/// ends or is abandoned, `work` still answers. `node` supplies the function.
pub type TeamOf<B> = fn(&B, &<B as Backend>::View<'_>, &IntentId)
    -> Result<Read<Option<(ProjectId, MachineId)>>, Fault>;

/// Facts the caller has authorized and resolved; chat does not look them up.
pub struct Routing { recipient: Option<Recipient>, side: Option<Side>,   // workriver-unit's Side
                     ord: Option<Ord> }      // from `inputs`' counter, in the same unit
pub struct AuthorTurn(pub Option<Turn>);     // None when it is not certain

/// A message that has an agent or a role as its recipient, as `delivery` needs it at
/// arrival. `mark` is opaque: where to go on from.
pub struct Addressed { message: MessageId, recipient: Recipient, place: Place,
                       order_no: u32, void: bool, mark: Mark }
pub enum Source { Project, Machine }                    // written in P; in a machine stream
pub enum Reply { Answered, NotAnswered, Ended }
pub enum Posts { Complete, Unknown }                    // the sidecar's statement (3.2)

impl<B: ChatStore> Chat<B> {   // ChatStore: Backend, chat's own port
    pub fn new(backend: Arc<B>, team_of: TeamOf<B>) -> Chat<B>;

    // Writes take the caller's open unit of work.
    pub fn post(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, text: &str,
                routing: Routing, turn: AuthorTurn, record: Option<RecordRef>) -> Result<MessageId>;
    pub fn request_void(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId) -> Result<()>;
    pub fn mark_read(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, upto: Pos, hub: Hub) -> Result<()>;

    // For `delivery`, on the recipient's side. They take no scope: `delivery` acts as
    // workriver.
    /// The messages that name `side`, after `from`, in the order they came to this side:
    /// those written in P by `ord`, those of a machine stream as they came.
    pub fn addressed(&self, read: &B::View<'_>, side: &Side, source: Source,
                     from: Option<Mark>, limit: u32) -> Result<Vec<Addressed>>;
    /// The one form a message is handed in (3.2). `role`: the sender's, from the records.
    pub fn form(&self, read: &B::View<'_>, message: MessageId, role: Option<Role>) -> Result<Option<String>>;
    /// Whether that turn of that agent answered the message (3.2).
    pub fn replied(&self, read: &B::View<'_>, message: MessageId, agent: &AgentId,
                   turn: &Turn, posts: Posts) -> Result<Reply>;

    // Reads. A long message comes with its beginning only; `full` fetches it.
    pub fn read(&self, read: &B::View<'_>, scope: &Scope, place: Place, before: Option<Cursor>,
                limit: u32, hub: Hub) -> Result<Page>;
    /// A page around a message of the place, wherever it is in the place's order.
    pub fn read_around(&self, read: &B::View<'_>, scope: &Scope, place: Place, at: MessageId,
                       limit: u32, hub: Hub) -> Result<Page>;
    /// A page forward from a page's `newer` or `upto`.
    pub fn read_after(&self, read: &B::View<'_>, scope: &Scope, place: Place, after: Cursor,
                      limit: u32, hub: Hub) -> Result<Page>;
    /// The user's unread messages themselves, in pages (`unread` counts them).
    pub fn unread_messages(&self, read: &B::View<'_>, scope: &Scope, within: Within,
                           after: Option<UnreadAt>, limit: u32, hub: Hub) -> Result<Unreads>;
    pub fn full(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Message>;
    /// Several messages by id, each as a page gives it: a long one as its beginning.
    pub fn beginnings(&self, read: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<Message>>;
    pub fn unread(&self, read: &B::View<'_>, scope: &Scope) -> Result<Vec<Unread>>;
    /// A message's place, when the scope may read it (for a post that names no place, 3.2):
    /// here, and Some or None as the scope may read it; not here, when the message or its
    /// intent's row is not in this copy yet (never None: not here is not "may not read").
    pub fn place_of(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Read<Option<Place>>>;

    // The user's page only.
    pub fn subscribe(&self, scope: &Scope) -> Result<Subscription>;

    // The module's own reaction: order messages that arrived from another stream.
    pub fn order_arrived(&self, tx: &mut B::Unit<'_>, side: &Side, limit: u32) -> Result<u32>;
}
```

- `Hub` is the page machine: its number and its machine. `Scope.hub` is the page machine as
  the database says now; `read` and `mark_read` refuse a `Hub` from the page that is not it
  (3.3).
- **A scope is a rule, not a list of channels.** Why: it is built at every call, and the
  user's, a manager's and workriver's own would otherwise list every intent the project
  ever had, read from `work`'s tables each time. A rule is tested against a place or a
  stored message (which carries its project, intent and root) with no lookup. What chat
  still needs of an intent channel, its project and its team's machine, it asks for one
  channel at a time through `team_of`, in the view or unit of the call; the project
  channel's ordering machine is `Scope.hub`'s. `Places::Project(p)` holds an intent channel
  when `team_of` says its project is `p`. An intent `team_of` answers none for has no usable
  channel (3.1). An intent `team_of` says is not here is neither: a call that needs it is
  refused as not here yet (`Refusal::NotHere`), and a list leaves it out as it leaves out a
  message that is not here. A stored message whose project is not the one `team_of` gives
  its intent is a fault: rows that contradict each other are wrong, not out of scope.
- **The types here are chat's, and `access` builds them**: `Scope`, `Who`, `Role`, `Places`,
  `Place`, `Recipient`, `Routing`, `Hub`. `access` keeps no types of its own for them; it
  keeps the rules (who may reach whom, the owner of a channel). The ids (`AgentId`,
  `MessageId`, `ProjectId`, `IntentId`) are one type each for chat and the binary, in
  `workriver-unit` beside `MachineId` ([code.md](code.md) section 4.2).
- `B::Unit` is the caller's unit of work and `B::View` a consistent read: opaque handles of
  the backend ([code.md](code.md) section 4.5). Chat passes them to its own storage port and
  can do nothing else with them. The port, `ChatStore`, is a trait on the backend, so
  `Chat<B>` holds the backend and no port object, and a caller that writes an input and
  posts in one unit is generic over `B: InputsStore + ChatStore`. A unit is opened for a
  side and carries no principal: who acts is in `Scope`.
- **Outside the crate `ChatStore` is a bound and nothing more**: its methods can be neither
  called nor implemented there, even by generic code with that bound ([code.md](code.md)
  section 4.5 item 2). The functions above are the whole interface.
- `Side` in `Routing` is `workriver-unit`'s `Side`, the same type a unit is opened for:
  `Project` is what section 2 writes as `hub`.
- A caller's closure may be run again by the backend ([code.md](code.md) section 4.5 item
  3), so nothing here has an effect outside the unit: subscribers hear of a post from the
  backend's change notice after the commit, not from `post`.
- `post` looks nothing up but `team_of`: the caller passes the place, the one recipient,
  its side, the `ord`, and the author's turn or none. `access` builds `Scope` and the
  recipient and side of `Routing` in the same transaction; whoever opens the unit adds the
  `ord`. For an agent's post that names no place the caller first asks `delivery` for the message
  delivered in its turn and `place_of` for its place (the case of 3.2), then authorizes and
  routes with the place it got; none refuses the post.
- **A record's post carries its author's turn by the same rule as any post.** When an
  agent's command writes the record (`task deliver`, `line close`, `merge request`), the
  message's author is that agent and its turn is given when the entry knows it for certain,
  else none; so a delivery note in the thread a worker was prompted in counts as its answer
  there (3.2). A post written by workriver itself (a task made, a gate waiting) has the
  author `system` and no turn.
- **`Routing.ord` and the unit's side go together**: a post in a unit of the page machine's
  side carries an `ord`, which the caller took from `inputs`' counter in that unit; a post in
  a unit of a machine's side carries none. Chat's logic cannot ask a unit its side, so the
  port's write holds this: it refuses a message that breaks either half, on every backend.
- **`post` writes the order number.** From `scope.who`: the user and the system 1000, a
  manager 2000, a teamlead 3000, a worker 4000; none when the recipient is the user or
  nobody. It is the writer's role at that moment and is never computed again.
- **Resending is not offered** (the user's decision 113). The built `resend`, its check
  `resendable` and the port's `resent` stay in the crate; no route, command, page or guide
  calls them, and they are not part of this interface.
- `addressed` is how `delivery` finds what has arrived and has no row yet, without reading
  history again: it passes the `Mark` of the last message it gave a row to. For
  `Source::Project` the mark is the `ord`; for `Source::Machine` it is the backend's own
  order of arrival on this side (SQLite: the local rowid of `message`). A mark means nothing
  after a whole-content replacement: `delivery` then starts from none
  ([data.md](data.md) section 6.3). It returns messages with no present holder of their
  role too: who holds a role is not chat's to know.
- `form` and `replied` work on a message by id and are `delivery`'s alone. `replied`
  answers `Ended` when the message is not here.
- `read` returns at most `limit` messages, the unplaced tail's counted (a limit is clamped
  to 1..=200). `Cursor` is opaque and comes from the `Page` before: reading back from the
  newest goes through the unplaced tail first, newest first, then the placed messages by
  `pos`. A page says which of its messages are unplaced, and whether older ones remain.
  **Going back gives the tail as it is now** (the live tail; page.md 21.2 rule 4 says it in
  the same words). A backward reading gives what is not placed now, then what is placed at
  or below `top`, the highest `pos` when the reading began. A message placed since the
  reading began is placed past `top`, so going back does not give it; going on from the
  `upto` held gives it, at its place. So going back alone can pass over a message that was
  there when the reading began, and going back together with going on from that `upto`
  passes over nothing. (The other way, a tail as it was when the reading began, needs a
  state per reading or a read that grows with what was placed since; the review of this
  slice found the latter, 2.76 million VM steps for one page at 60,000 messages. This is a
  decision the manager may reverse.)
- **A page says where it stands both ways** (page.md 21.2 rule 4): `older`, where the next
  older page starts (none: nothing older); `newer`, where the next newer page starts, only
  when more remains (none: the page reaches the newest, the end); and **`upto`, always**,
  where it was read up to. Every one of them is read in the page's one view. **A forward
  cursor (`newer`, `upto`) holds three things**: the `pos` reached among the placed
  messages; the place reached in the unplaced tail (its order: those without an `ord`
  first, by time and id, then by `ord`, time and id), or "its end" once the reading has
  reached the end; and `seen`, the last message that arrived here when it was given (the
  order of arrival on this machine; SQLite: the local rowid of `message`, with the
  message's id). **Going on** first looks at what arrived after `seen` that the reader
  passed: a body that came after its place, placed at or below the `pos`, and a message not
  placed whose place in the tail is at or before the one reached (all of them once it is at
  the end). It looks at no more than `limit` arrivals: when more came, `seen` moves to the
  last one it looked at and the page ends there, short or empty, with a `newer`. Otherwise
  `seen` moves to the newest arrival, and the page reads the placed past the `pos`, then
  the tail past its place. Reaching the end, the place in the tail becomes "its end".

  A forward page is shown in the place's order: the placed by `pos`, then the tail.
  **Everything a page gives arrived at or before the `seen` it returns**, so the next page
  never gives it again at the same position. Catching up gives every message the reader
  has not been given, whatever order a message's body and its place came in, and **nothing
  twice but one thing: a message given unplaced comes again at its place** once placed (the
  reader knows it by its id, page.md 21.2 rule 4); never twice at one position. Catching up
  is `read_after` from the `upto` held, then from each answer's `newer` until an answer has
  none, holding the last answer's `upto`.
- **A position is valid only for the content it was read from.** Every position (`older`,
  `newer`, `upto`, `UnreadAt`) carries the store's content epoch (data.md 5.4), which every
  whole content applied here advances in its own unit and nothing else does. A position of
  another epoch is refused (`Refusal::Gone`, `position.invalid` on the wire): the reader
  reads again from the newest. So is a forward position whose `seen` is no longer the
  message it names. One function checks both, for every read that takes a position, and
  **before anything else of the position**: before the thread's root is looked up, so a
  position read before a whole content that took the root with it is `position.invalid`,
  never "the root is elsewhere" (a fresh read of the thread is).
- **No read of a page visits a place's history** (perf.md 3 item 1): each is a seek and at
  most the page's rows. The unplaced tail is read from chat's record of the messages not
  placed (`chat_unplaced`, data.md 6.3), in the tail's order, past the cursor; the arrivals
  past `seen` from the same record and from the record of bodies that came after their
  place (`chat_late`), each on its arrival index, at most `limit` + 1 of them; the newest
  arrival on the place's arrival index; the placed, forward or back, a thread's replies
  among them (limited before the root joins them), from the record of the placed messages
  that are here (`chat_placed`, by place, ordering side and `pos`), so an order row whose
  message has not come (the ordering machine's stream came before the other's bodies) is not
  a row a page passes; the reply counts and the unread rows from the same record. The record is whole after every unit that changes
  the synced rows, in that unit: a local write, an increment, and a whole content, which
  empties it and derives it anew (data.md 6.3). A store whose record is missing a part is
  given it whole when it opens.
- **`read_around`**: the message is in its page, wherever it is: about half the page older
  than it, it, and the rest newer; fewer on one side, more on the other. Placed, the older
  part goes back from it by `pos`; in the unplaced tail, back through the tail in its order
  and then the placed. The page has `older`, `newer` and `upto` as any page. A message the
  scope may not read, one of another place (another channel, thread or the main line) and
  one not here are all "no such message" (not here); a place the scope may not read is
  refused as `read` refuses it.
- A page read forward has as `older` where its first message stands, read back; going back
  from it may give an empty page, which says no `older`.
- **`read_after`** takes a forward cursor only, and `read` a backward one only: the other
  is refused (`Refusal::WrongWay`), as is a cursor of another place (the caller's position
  names its place, page.md 21.2 rule 4).
- **`unread_messages`**: the user's alone (`NotTheUser` otherwise; permissions.md R15:
  which messages those are). `within` is one place (`Within::Place`), one project
  (`Within::Project`: its channel and its intents' channels, with their threads) or
  everything (`Within::All`). Which messages: what `unread` counts, the `chat_order` rows
  of the channel's ordering side with `at_human = 1` after the user's read position, joined
  to their message. **Each is read as any message (R14)**: one the scope may not read, or
  whose channel's intent is not here, is left out. The order is the mention index's own
  key: project, intent, thread root, ordering side, `pos`; so by conversation (a channel,
  then its threads), oldest first inside one, and no order across conversations by time.
  `UnreadAt` is opaque: the place, `pos` and message of the last row given; `next` is
  there only when more remains. A position whose row is not here any more (its message
  gone) is refused (`Refusal::Gone`, `position.invalid` on the wire); the read position
  moved since is not that, and a position of another content epoch is refused the same way.
  Each row as a page gives it (a long text as its beginning). Limit
  clamped to 1..=200.
- **A root carries `replies` in every page** (`read`, `read_around`, `read_after`,
  `unread_messages`): the count of its thread's replies the channel's ordering side has
  placed, joined to their messages, on the place index. A reply has none, and `full` and
  `beginnings` give none. A reply not placed yet is not counted.
- `read`, `read_around`, `read_after` and `unread_messages` take the page machine the page
  was loaded under and refuse another (3.3).
- A long text (over 4096 bytes) comes in a page as its beginning, the first 1,200
  characters and at most 12 lines, marked long; `full` returns it whole.
- **`beginnings`** returns the messages named, each as `read` gives it in a page (a long
  text as its beginning, marked long; `full` returns it whole). **The scope is checked for
  each message on its own**: a message the scope may not read, and one that is not here,
  are left out, and nothing says which of the two it was; neither is an error. The answer
  is in the order asked, without the ones left out. At most 200 ids; more is refused. It is
  for a caller that holds ids in its own rows (the delivery notes of a page of tasks) and
  would otherwise call `full` once per message and carry every text whole.
- `subscribe` exists for the user's page alone and refuses anyone else. A notice says only
  which kind of chat record changed, so nothing in it is filtered by scope; the page then
  reads, and the reads are filtered. A subscription that is not being read holds one
  pending notice, not one per commit.
- `order_arrived` places what the side it is called for orders: for the page machine's side
  the project channels, for a machine the intent channels whose team `team_of` says it is.
  It takes no scope. It places at most `limit` messages and returns how many; the reaction
  calls it again, in a new unit, while it returns `limit`.

**State the module owns**: `message`, `chat_order`, `chat_read`; and its derived record,
`chat_unplaced`, `chat_late`, `chat_placed` and `chat_noted` ([data.md](data.md) section 6.3), which decides
nothing. The delivery row and the bound that finds the next arrival are `delivery`'s
([data.md](data.md) sections 6.2 and 6.3). Nothing in memory but subscribers. The crate
exports no table name and no SQL except through its adapter's functions for `node`:
`sqlite::tables` to register the synced tables and `sqlite::create` to create the schema.
The caller names the backend when it supplies `team_of`
(`Chat::<Sqlite>::new(b, work::team_of::<Sqlite>)`).
Inside the crate, the rules call chat's storage port; the module `sqlite` implements the port for
the SQLite backend (`impl ChatStore for Sqlite`) and is the only one that names
`workriver-store` ([code.md](code.md) section 4.5).

| Caller | Uses | For |
|---|---|---|
| Page service | `read`, `read_around`, `read_after`, `full`, `post`, `mark_read`, `request_void`, `subscribe`, `unread`, `unread_messages` | The user reads and speaks. A message's state it reads from `delivery` |
| Command line, through the local API | `post`, `read`, `full` | An agent speaks and looks back |
| Work rules, merges | `post` with a record, inside their own transaction | Every notice (section 7); they store the returned id in their own row |
| Work rules, for a list of tasks | `beginnings`, with the reader's scope | The texts of the messages their rows name |
| Input handlers | `post` with a record, inside their own transaction | A gate answered, an approval settled, an agent stopped or closed |
| Command line, for a post that names no place | `place_of`, after `delivery` named the message | 3.2 |
| `delivery` | `addressed`, `form`, `replied`; `Places::holds` for the recipient's scope | Give an arrived message its row; the prompt's text when it is handed; the reply at a turn's end |
| `node` | `new` with `work`'s `team_of`; its reaction calls `order_arrived` | Assemble; place what another stream wrote |
| `access` | builds `Scope` (the caller's, or an agent's from its row) and `Routing` | Section 5 |

## 5. Who reads, who posts **[one-way]**

`access` builds the `Scope`; the module filters `read`, `full`, `beginnings`, `place_of`
and `unread` with the same function, and `delivery` asks it at a message's arrival. That
function is chat's, `Places::holds`, and `access` authorizes a read or a post of a place
with it too: the rule is written once. `subscribe` is the user's alone and its notices carry
nothing to filter (section 4).

**The scope of an agent that is not the caller.** A message's arrival needs the
recipient's scope, and `delivery`, which asks, acts as workriver and holds no
credential of that agent. `access` builds a scope from the agent's row (`scope_of`), which
the runtime reads from `agents` in the same view or unit; for a blind worker the row names
its task (`agent.blind_task_id`) and `work` gives that task's `thread_root`, both written
once and never changed. No task's state is read. The scope of a calling agent is built by
that same function from the row its credential resolved to. No principal is made for the recipient: a principal still comes
only from a credential.

| Who | Project channel and its threads | Intent channel and its threads |
|---|---|---|
| The user | read, post | read, post |
| Manager | read, post | its project's: read, post |
| Teamlead | — | its intent's: read, post |
| Worker | — | its intent's: read, post |
| **Blind worker** | — | **its blind task's thread only**: read, post |

- **A blind worker is a worker made for one blind review** (`task assign --new`,
  [permissions.md](permissions.md) T6a): its row names that task from its first write and
  never another. Its scope is one thread, **for its whole life**: the replies under
  `task.thread_root` of that task, and that root. Before it starts the review, while it does
  it, and after it delivered: read and post there, to the teamlead or to nobody. After the
  delivery it stays to answer questions about its review in that thread, until the teamlead
  closes it.
- A message elsewhere that @s it is `moot`, `not_visible`, at arrival, and its author sees
  that. Nothing from elsewhere can be waiting for it: it did not exist before
  its task was given to it.
- In its thread a system message shows the record's own text; a card that refers to an
  object outside the thread shows the id and no more. An attachment is readable when its
  message is.
- The scope is built anew at every call, from the row; for one agent it is always the same.

## 6. What is in a task's thread

| Content | Written by | Form | Recipient |
|---|---|---|---|
| The root: the task as made | The system, in the transaction that makes the task | System message in the intent channel | None; when the task has an agent, a reply "assigned to you" goes to it |
| The teamlead to the worker | Teamlead | Text, @worker | The worker |
| The worker's questions and reports | Worker | Text, @teamlead | The teamlead |
| Delivery | `task deliver` | System message: the delivery note | The teamlead |
| Findings | The review's delivery, one each | Record cards: system messages with no recipient | Nobody (the delivery's message prompts the teamlead once) |
| A gate waiting / answered | The system | System message | Waiting: the user. Answered: the teamlead |
| A reminder, a quota notice, a stop or a close | The system | System message | [runtime.md](runtime.md) section 6 |

## 7. Every notice is a message with an @

There is **one mechanism**: a message, with at most one recipient, delivered by the
recipient's side ([delivery.md](delivery.md)). **Every system message is of level 1**
(order number 1000, the user's decision 108). Nothing has a route of its own. A delivery, a handoff, a merge request, a
reminder, a prompt to an agent are all that.

The structured records stay what they are. A system message shows one in a channel:
`kind = system`, `record_kind`, `record_id`, one sentence of `text`. It is written in the
transaction that writes the record, in that record's stream. The page draws it as a card.

**Two kinds of system message, told apart by the recipient column and nothing else.**
A **record card** has no recipient: it is published in its place, makes no delivery row, and
prompts nobody, now or later (a task's root, each finding, a settled approval). A **notice**
has its one recipient and is delivered like any message (a delivery, a handoff, a merge
request). A review's delivery is one notice and as many cards as it has findings.

| Record | Where | Recipient |
|---|---|---|
| A task made | The intent channel (it becomes the thread's root) | None |
| A task's delivery | The task's thread | The teamlead |
| A line's handoff | The intent channel | The manager |
| **An intent's handoff** | **The intent channel** | The manager |
| A merge request | The intent channel | The manager |
| A merge request given its turn; one sent back (written by `merge turn` and `merge return`, which are not in the command line in this version) | The intent channel | The teamlead |
| A merge's result (merged, or failed and why) | The intent channel | The manager |
| A gate waiting | The task's thread | The user |
| An approval waiting | A blind worker: always its review's thread, including after delivery. Otherwise the agent's current task's thread; with no task, its intent channel; a manager's, the project channel | The user |
| An approval settled; a classifier's refusal | The same place | None |
| An agent stopped, closed, recovered, waiting for quota | Its task's thread, or its intent channel; a manager's, the project channel. For a blind worker's quota notice, always its review's thread | The teamlead; for a teamlead, the manager; for a manager, the user |
| An idle reminder | [runtime.md](runtime.md) section 6 | As said there |
| An intent abandoned or superseded | The intent channel | The teamlead |
| A to-do started, by the user or the manager (decision 134) | The project channel | None |
| Something the user or an agent sent that did not get through (`delivery_failed`, [delivery.md](delivery.md) section 10) | Where the sender did it (decision 127): a failed message, its own place (channel or thread); an answer, the thread of the approval or question card it answers; a stop, a close, the channel where its agent is (its intent's; the project's for a manager), in no thread | Whoever sent it. (A message the system wrote tells nobody) |
| An agent restarted (the user's decision 90) | [sidecar.md](sidecar.md) section 9 | The restarted agent |

**A handoff is a message.** A task's, a line's and a team's rows hold only the id of the
message. The three commands write it themselves, in their own transaction, and store its
id: `task deliver --note`, `line close --handoff-file`, `team finish --handoff-file`. No
command takes the id of an existing message. The product checks that the text is not empty.

A teamlead's handoff is in its own intent's channel, written and ordered in one transaction
on its own machine; the manager is prompted on the page machine's side.

## 8. What the backend does, and what it does not

**Does**: messages; threads; reading by channel and thread, in pages; the order number of a
message and the form it is handed in; the user's read position; system messages; the user's
subscription.

**Does not, in this version, and keeps no place for:**

- more than one @ recipient in a message
- reactions
- editing, edit history, deleting
- direct messages
- search
- presence, "is typing"
- push notifications
- several devices for one user
- tracking of replies owed
- pins, bookmarks, reminders set by a person
- making, archiving, inviting to a channel
- threads within threads
- taking an agent's speech from its output
- option buttons in a message

## 9. The page's components (direction, N4)

As revision 3: the input box, the bubbles and the status line of the present
`conversations/` are material; long lists are windowed with **`react-virtuoso` 4.18.24**
(MIT; approved; not the commercial `@virtuoso.dev/message-list`; no chat component library);
N4 starts by measuring a 10,000-message channel; the @ picker is the existing `popover` and
picks one recipient.
