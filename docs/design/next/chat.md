# next, revision 3.4: chat — channels and threads

**Status: FIXED NOW**, except section 9 (the page's components), which is direction for N4.
The main document is [README.md](README.md).

Chat is one module, the crate `workriver-chat`. It owns its tables. The work rules, the
agent runtime, the page service and the command line use it through the functions of
section 4 and never read or write its tables. It is a concrete service, not a plug-in
interface.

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
| `ord?`, `void_at?` | When it is an input: [inputs.md](inputs.md) section 1.1. Every message written in P has an `ord`, and no other message has one; the write refuses either mismatch (section 4) |
| `resend_of?` | The message this one re-sends |

- Insert only. No edit, no delete. `void_at` is the one column that changes.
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
  team's machine for `teamlead`. **The role is resolved to an agent when the delivery is
  accepted**, by that side; the delivery row records which agent and generation.
- **@manager in an intent channel is allowed.** The manager is prompted on the page
  machine's side, wherever the intent runs.
- `human`: no delivery. The message counts as unread for the user until read (3.3).
- A recipient the author may not reach (section 5) refuses the post, with the reason.
  `access` decides that, and resolves the user's post without an @ to the channel's owner,
  when it builds the routing: both rules are there and nowhere else. Chat checks only that
  what it is given fits: the recipient, its side and the place (`manager` with the page
  machine's side, `teamlead` in an intent channel with the machine of that intent's team,
  the user and nobody with no side), and that a post of the user has a recipient.
- **Chat does not know who holds a role.** The recipient's side resolves it and passes the
  agent, with its role, when it asks for or accepts a delivery (section 4).

## 3. Order, delivery, read

Three orders, each its own. **[one-way]**

| Order | What it decides | Given by |
|---|---|---|
| Acceptance | Which of the user's inputs is looked at first | `ord` ([inputs.md](inputs.md) section 1.6) |
| Hand-over, per agent | Which waiting message an idle agent gets next | Messages written in P first, by `ord`. For the others, take the head of each channel. Within a channel, placed messages come first by the current orderer's `pos`, then unplaced ones by `created_at` and `id`. If the channel has no orderer now, use `created_at` and `id` for all of them. **Between channel heads, use the message's `created_at`, then its `id`** |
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

To deliver is to give the message to the agent as a prompt when it is idle. The sidecar
holds a new prompt while it sees the harness is busy ([runtime.md](runtime.md) section
12.5). This also applies to messages between agents. To interrupt a turn use "stop turn".

**A message is given to an agent in one form.** First a head written by workriver: who said
it; that sender's role, **taken from workriver's records, never from what the sender
claims**; the place (the channel and, if any, the thread's root); and the message's id.
Then the text as it is, line breaks kept. Chat builds the form; the role is the one thing
in it chat cannot read, so the caller that hands the message over passes it, from the
records.

- There is no distinction between "instruction" and "content", and the product keeps no
  table of whose word counts as what. Whose word an agent follows is said in the agents'
  guides: the user's by everyone; a manager's by a teamlead in what is the manager's to
  coordinate; a teamlead's by its workers.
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
certain** (the post carries its turn, and that turn is the one the delivery was bound to).
Where it does not, the post without a place is refused: the agent names the place, which
the prompt gave it. The caller asks chat for that place (section 4, `answer_place`) before
it authorizes and routes the post, so `post` always takes a place.

**`chat_delivery`** — the receipt. Key: `message_id`, `recipient`, `owner`.
**In P when the recipient is the manager; in the team's machine's stream when it is a
teamlead or a worker.** Only a delivery whose `owner` is the message's `recipient_side` is
read.

| Column | |
|---|---|
| `agent_id?`, `generation?` | Who it was accepted for. Empty only in a refusal for which the side found no agent (below) |
| `turn?` | The turn the runtime said that prompt started; bound when it is confirmed, not before |
| `progress`, `reason?`, `result?` | [inputs.md](inputs.md) section 1.2. Result: `handed`; after that turn ended: `answered`, `not_answered`, or `ended` |

- The action id of a delivery is `(message_id, recipient)`.
- **Accepting checks the recipient's scope**: a message in a place its recipient may not
  read (a blind worker @-ed outside its thread) is `not_accepted`, `not_visible`. An agent's
  scope is the same for its whole life (section 5), so this is asked once, here, and no
  later step asks it again. A void seen at
  acceptance comes first: `not_accepted`, `voided`.
- **An accepted delivery never moves.** A receipt is written once per action id. A new acceptance
  lets the runtime prompt. A repeat returns `Already` with the existing receipt and writes nothing. Whoever the
  caller asked for, it never prompts on `Already`. When reconciling that receipt, the runtime may still
  issue the action for the agent and live generation the receipt names, under
  [inputs.md](inputs.md) section 1.4. If the sidecar never received the action id (the
  daemon stopped after the commit), it counts as only `accepted` there.
- **One delivery in progress per agent.** In progress is `accepted`, or `unconfirmed` with
  no reason. While an agent has one, no other message is offered for it and none is
  accepted for it: the acceptance writes nothing and answers "later", and the message stays
  without a receipt. The check is made in the accepting transaction, which the backend
  keeps serial with every other acceptance for that agent.
- **Finding the next delivery does not read again what was handed over.** A backend may
  keep how far the search has reached for a recipient. SQLite derives `chat_settled` for
  machine-stream messages and `chat_settled_input` for P inputs in the unit that inserts
  a receipt. The receipt of the side the message names settles it. The tables only shorten
  the search, which starts again after any whole-content replacement ([data.md](data.md)
  section 6.3).
- **A role's message waits only on the side that answers for the role now.** For a manager
  this is the page machine's side. For a teamlead it is the intent's team machine. Only the side
  named when the message was written can receipt it. A message naming the former team
  machine is skipped elsewhere, so it cannot hold up the new team's messages. The search
  starts again when the answering side changes. A message addressed to an agent by id has
  no role-side filter.
- **A refusal may have no agent.** When the side finds nobody to accept for (`no_target`:
  no such agent on this side; `intent_abandoned`: the owner of a stopped team; or a void
  seen first for a role nobody holds), the receipt is `not_accepted` with that code and
  `agent_id` and `generation` empty. No agent or generation is made up for it.
- **Held inputs.** Where project state is not current ([inputs.md](inputs.md) section 1.6)
  a message written in P is neither offered nor accepted (the acceptance answers "later"),
  and the messages written in a machine stream go on in their own order: a held input never
  stands in front of a team's own message. The caller says which it is, from the one
  predicate; chat does not compute it.
- **Handed on, not confirmed.** When the prompt was handed on and no confirmation came, the
  receipt becomes `unconfirmed` with no reason, and reconciling ends it: `confirmed`, or a
  reason, which is final.
- **What may still change a receipt** ([inputs.md](inputs.md) sections 1.2 and 1.4). A
  confirmation, or a turn's end that names the delivery, for the agent and generation the
  receipt names:

  | The receipt is | It becomes |
  |---|---|
  | `accepted`; `unconfirmed` with no reason | `confirmed`, bound to that turn |
  | `unconfirmed`, `no_echo` or `agent_gone` (final) | `confirmed`, bound to that turn: the one promotion of a final receipt |
  | `confirmed` for that turn | No change, except the result's own steps below |
  | `confirmed` for another turn | No change; the confirmation is refused |
  | `unconfirmed`, `not_issued` or `input_lost`; `not_accepted` | No change, ever. The confirmation is refused, and a turn's end settles nothing |

  A reason is given only to a receipt in progress; giving one to a final receipt changes
  nothing.
- **A receipt outlives its message.** When P was replaced and the message of a delivery in
  progress is no longer here, the receipt is still found (by its key, on its side) and is
  ended `input_lost`; nothing else is done with it ([inputs.md](inputs.md) section 1.4).
  The functions that follow an acceptance do not need the message to be here.
- **After a restart the side finds its deliveries in progress again** by asking chat for
  them (section 4, `in_progress`), not by remembering their keys.
- **A turn's end settles only the delivery it names**, and only when it matches that
  receipt's action id, agent and generation. That delivery's result becomes:
  - `answered`, when a message of that agent in the same place carries that
    `author_turn`;
  - `not_answered`, **only when the sidecar states that it saw that turn's posts completely**
    (every post of the turn carried its turn, and none can still arrive) and none is in that
    place. No visible post is not evidence by itself;
  - `ended` in every other case: the turn ended, and nothing is claimed about an answer.
  If the receipt is `confirmed` and its message is gone, a matching turn's end takes
  `handed` to `ended`: there is no place left in which to check for an answer.
  A turn the harness started by itself settles nothing.
- `ended` may later become `answered`, when a post that certainly belongs to that turn
  arrives. It never becomes `not_answered`. `ended` is a fact about the turn, not a fourth
  degree of certainty of the receipt: the receipt is `confirmed`.
- **A post's turn is recorded only when it is certain.** In N1 the stand-in says it. How a
  real harness makes it certain is N2's; where it cannot, the column is empty, and the page
  claims neither "answered" nor "not answered".
- "Read, not answered" is shown and nothing more. Nobody is chased.
- An agent speaks only by `workriver chat post`. Nothing is taken from its output.

What the page shows for a message's delivery ([inputs.md](inputs.md) section 1.2 defines the
five states):

| Shown | When |
|---|---|
| not delivered: B offline | No delivery row, and the recipient's machine is offline |
| not delivered: busy | No delivery row, the agent is working, blocked or waiting for quota |
| not delivered | No delivery row, otherwise |
| in progress | `accepted`, or being reconciled |
| delivered | `confirmed`, `handed`: the turn is running |
| (nothing) | `answered`, `ended` |
| read, not answered | `not_answered` |
| did not take effect: reason | `not_accepted`; or it ended without being issued |
| cannot be confirmed | It may have been issued and nothing shows it |

The page offers **Resend** when the message meets section 4's resend rules.

### 3.3 The user's read position

**`chat_read`** (P) — key: `project_id`, `intent_id`, `thread_root`, `owner` (the two
optional ones stored as empty text when absent). `upto` (a `pos`).

- "Unread" means messages whose recipient is the user and that lie after `upto`: rows of
  `chat_order` with `at_human = 1` and `pos > upto`, joined to their message, counted on the
  partial index `chat_order(project_id, intent_id, pos) WHERE at_human = 1`.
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
/// (the channel's ordering machine). None only before the first delegation. After the
/// intent ends or is abandoned, `work` still answers. `node` supplies the function.
pub type TeamOf<B> = fn(&B, &<B as Backend>::View<'_>, &IntentId)
    -> Result<Option<(ProjectId, MachineId)>, Fault>;

/// Facts the caller has authorized and resolved; chat does not look them up.
pub struct Routing { recipient: Option<Recipient>, side: Option<Side>,   // workriver-unit's Side
                     ord: Option<Ord> }      // from `inputs`' counter, in the same unit
pub struct AuthorTurn(pub Option<Turn>);     // None when it is not certain

/// Whether messages written in P may be taken up: "project state is current", as `node`
/// hands it out (inputs.md 1.6).
pub enum Inputs { Open, Held }
/// The agent a delivery is accepted for: its scope as built now, and its generation.
pub struct Target<'a> { scope: &'a Scope, generation: u32 }
pub enum Accept { Accepted, NotAccepted(Reason) }       // what the runtime decided
pub enum Taken {
    Accepted,                // newly accepted: the only answer the runtime prompts on
    NotAccepted(Reason),     // newly refused; chat's own checks (voided, not_visible) come first
    Already(Receipt),        // the receipt that was there, unchanged
    Later,                   // nothing written: the agent has a delivery in progress, or inputs are held
}
pub struct Pending { key: DeliveryKey, input: bool, ord: Option<Ord>, message: Option<Message> }
pub struct InProgress { key: DeliveryKey, receipt: Receipt, message_here: bool }
pub enum Posts { Complete, Unknown }                    // the sidecar's statement (3.2)

impl<B: ChatStore> Chat<B> {   // ChatStore: Backend, chat's own port
    pub fn new(backend: Arc<B>, team_of: TeamOf<B>) -> Chat<B>;

    // Writes take the caller's open unit of work.
    pub fn post(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, text: &str,
                routing: Routing, turn: AuthorTurn, record: Option<RecordRef>) -> Result<MessageId>;
    pub fn resend(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId,
                  routing: Routing) -> Result<MessageId>;
    pub fn request_void(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId) -> Result<()>;
    pub fn mark_read(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, upto: Pos, hub: Hub) -> Result<()>;

    // The delivery side, called by the agent runtime on the recipient's side.
    pub fn waiting(&self, read: &B::View<'_>, side: &Side, inputs: Inputs,
                   after: Option<Ord>, limit: u32) -> Result<Vec<Pending>>;
    pub fn next_for(&self, read: &B::View<'_>, scope: &Scope, inputs: Inputs) -> Result<Option<Pending>>;
    pub fn accept(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, target: Option<Target<'_>>,
                  outcome: Accept, inputs: Inputs) -> Result<Taken>;
    pub fn reconciling(&self, tx: &mut B::Unit<'_>, d: DeliveryKey) -> Result<()>;
    pub fn confirm(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, turn: Turn, outcome: Confirm) -> Result<()>;
    pub fn end_unconfirmed(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, reason: Reason) -> Result<()>;
    pub fn turn_ended(&self, tx: &mut B::Unit<'_>, turn: Turn, by: Option<DeliveryKey>,
                      posts: Posts) -> Result<()>;
    pub fn in_progress(&self, read: &B::View<'_>, side: &Side) -> Result<Vec<InProgress>>;

    // Reads. A long message comes with its beginning only; `full` fetches it.
    pub fn read(&self, read: &B::View<'_>, scope: &Scope, place: Place, before: Option<Cursor>,
                limit: u32, hub: Hub) -> Result<Page>;
    pub fn full(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Message>;
    /// Several messages by id, each as a page gives it: a long one as its beginning.
    pub fn beginnings(&self, read: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<Message>>;
    pub fn unread(&self, read: &B::View<'_>, scope: &Scope) -> Result<Vec<Unread>>;
    /// The place of the delivery this turn is bound to, when that is certain (3.2).
    pub fn answer_place(&self, read: &B::View<'_>, scope: &Scope, turn: &Turn) -> Result<Option<Place>>;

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
  channel (3.1).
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
  side and carries no principal: who acts is in `Scope`. A delivery's functions are called
  in a unit of the side the delivery belongs to (the page machine's side for a manager's);
  the SQLite backend maps the side to the stream. A receipt is written only in a unit of
  the side its message names. Whoever reads a receipt, including the page machine during
  a resend, reads only the row written by the side its message names.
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
  `ord`. For an agent's post that names no place the caller first asks `answer_place` (the
  case of 3.2), then authorizes and routes with the place it got; none refuses the post.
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
- **`resend`** is the user's. The delivery must be final with reason `no_echo`, `agent_gone`
  or `not_issued` ([inputs.md](inputs.md) section 1.4). Only the user's own messages can
  be resent: an agent's and the system's have no resend. Each message may be resent once
  (the user's decision of 2026-12-02). In the unit that writes the resend, chat checks the author and
  receipt and refuses if a message already has `resend_of` equal to this one's id. A
  resend is itself eligible under the same rules. Chat writes a new message in the same place with the
  same text and `resend_of` set, which nothing else sets. The recipient is the original's as
  stored: an agent named stays that agent; a role is resolved anew when the new delivery is
  accepted. `routing` carries that recipient, its side as it is now, and a new `ord`; a
  routing with another recipient is refused. The original's receipt is not touched.
  Needs: serial with every other resend of the same message.
- `waiting` reads messages written in P that name the side and have no receipt, including
  messages with no current holder for their recipient. It returns at most `limit`, in
  increasing `ord`, starting at the first or strictly after the given `ord`. With
  `Inputs::Held` it returns none. The runtime uses `Pending.ord` to consider each message
  in order among the other kinds of input. When a message can be taken up, the runtime
  calls `accept` with the target it resolved or none ([inputs.md](inputs.md) section 1.6).
- `next_for` takes the agent from `scope.who`. It returns the first message for that agent in
  hand-over order (section 3). It returns none while that agent has a delivery in
  progress. With `Inputs::Held` it passes over every message written in P and returns the
  first of the others. `Pending.input` says the message was written in P,
  in which case `Pending.ord` is its order. For a machine-stream message the order is absent.
  `Pending.message` is none when the agent may not read the place now; accepting it then
  records `not_visible`.
- **Which messages wait for an agent**: those that name it, and those that name the role its
  scope says it holds: for a manager, whose scope is `Project(p)`, the `manager` messages of
  `p`'s channels; for a teamlead, whose scope is `Intent(i)`, the `teamlead` messages of
  `i`'s channel. This rests on section 5's table (one project for a manager, one intent for
  a teamlead); a change there must change this sentence first.
- **`accept`** follows the rules of 3.2 in this order: an existing receipt → `Already`, with
  nothing checked and nothing written; `Inputs::Held` and a message written in P, or
  another delivery in progress for the target's agent → `Later`; `void_at` set →
  `NotAccepted(voided)`; the target may not read the place → `NotAccepted(not_visible)`;
  otherwise what the runtime decided. A named agent with a close accepted gets
  `NotAccepted(agent_closed)` immediately. A named worker whose team is stopped and whose
  close has yet to be accepted gets `NotAccepted(intent_abandoned)` (inputs 1.6 and 4.4).
  A busy agent without either condition waits without a receipt. With no `target` only a
  refusal is taken, and of a reason that names no agent. A target that is not the message's
  recipient (another agent, or not the holder of the role) is refused as an error and writes nothing.
  Needs: serial with every other `accept` for the same agent.
- **`accept` takes no turn.** The turn is bound by `confirm`, from what the runtime
  returned. `Confirm` has one value, `handed`.
- `reconciling` moves `accepted` to `unconfirmed` with no reason and leaves every other
  receipt unchanged. `end_unconfirmed` gives a receipt in progress its final reason.
  Chat refuses a `Reason` outside the codes for that kind of message receipt
  ([inputs.md](inputs.md) sections 1.2 and 1.4), both for `Accept::NotAccepted` and for
  `end_unconfirmed`. `confirm`, `end_unconfirmed` and `turn_ended`
  change a receipt only as the table of 3.2 allows, and work when the message is gone.
- `in_progress` returns every delivery whose receipt on that side is in progress: at most
  one per agent, so the list is bounded by the agents of the side. `message_here` is false
  when the message left P; that receipt is ended `input_lost`. It is the runtime's alone
  and takes no scope.
- `read` returns at most `limit` messages, the unplaced tail's counted (a limit is clamped
  to 1..=200). `Cursor` is opaque and comes from the `Page` before: reading back from the
  newest goes through the unplaced tail first, newest first, then the placed messages by
  `pos`. A page says which of its messages are unplaced, and whether older ones remain.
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

**State the module owns**: `message`, `chat_order`, `chat_delivery`, `chat_read`, and the
SQLite adapter's two derived tables, `chat_settled` and `chat_settled_input`
([data.md](data.md) section 6.3). Nothing in memory but subscribers. The crate exports no
table name and no SQL except through its adapter's functions for `node`: `sqlite::tables`
to register the synced tables, `sqlite::create` to create the schema and `sqlite::derived()`
for `Schema::with_derived`. The caller names the backend when it supplies `team_of`
(`Chat::<Sqlite>::new(b, work::team_of::<Sqlite>)`).
Inside the crate, the rules call chat's storage port; the module `sqlite` implements the port for
the SQLite backend (`impl ChatStore for Sqlite`) and is the only one that names
`workriver-store` ([code.md](code.md) section 4.5).

| Caller | Uses | For |
|---|---|---|
| Page service | `read`, `full`, `post`, `resend`, `mark_read`, `request_void`, `subscribe`, `unread` | The user reads and speaks |
| Command line, through the local API | `post`, `read`, `full` | An agent speaks and looks back |
| Work rules, merges | `post` with a record, inside their own transaction | Every notice (section 7); they store the returned id in their own row |
| Work rules, for a list of tasks | `beginnings`, with the reader's scope | The texts of the messages their rows name |
| Input handlers | `post` with a record, inside their own transaction | A gate answered, an approval settled, an agent stopped or closed |
| Command line, for a post that names no place | `answer_place` | 3.2 |
| Agent runtime | `waiting`, `next_for`, `accept`, `reconciling`, `confirm`, `end_unconfirmed`, `turn_ended`, `in_progress` | Hand a message to an idle agent; reconcile what is in progress |
| `node` | `new` with `work`'s `team_of`; its reaction calls `order_arrived` | Assemble; place what another stream wrote |
| `access` | builds `Scope` (the caller's, or an agent's from its row) and `Routing` | Section 5 |

## 5. Who reads, who posts **[one-way]**

`access` builds the `Scope`; the module filters `read`, `full`, `beginnings`, `next_for`,
`accept` (by its target's scope), `answer_place` and `unread` with the same function. That
function is chat's, `Places::holds`, and `access` authorizes a read or a post of a place
with it too: the rule is written once. `subscribe` is the user's alone and its notices carry
nothing to filter (section 4).

**The scope of an agent that is not the caller.** `next_for` and `accept` need the
recipient's scope, and the runtime that calls them acts as workriver and holds no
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
- A message elsewhere that @s it is `not_accepted`, `not_visible`, and its author sees that.
  Nothing from elsewhere can be waiting for it or accepted for it: it did not exist before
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
recipient's side. Nothing has a route of its own. A delivery, a handoff, a merge request, a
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

**A handoff is a message.** A task's, a line's and a team's rows hold only the id of the
message. The three commands write it themselves, in their own transaction, and store its
id: `task deliver --note`, `line close --handoff-file`, `team finish --handoff-file`. No
command takes the id of an existing message. The product checks that the text is not empty.

A teamlead's handoff is in its own intent's channel, written and ordered in one transaction
on its own machine; the manager is prompted on the page machine's side.

## 8. What the backend does, and what it does not

**Does**: messages; threads; reading by channel and thread, in pages; delivery of the one @
to an idle agent; the five states; the user's read position; system messages; the user's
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
