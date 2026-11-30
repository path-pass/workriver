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
| `ord?`, `void_at?` | When it is an input: [inputs.md](inputs.md) section 1.1. Every message written in P has an `ord` |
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

## 3. Order, delivery, read

Three orders, each its own. **[one-way]**

| Order | What it decides | Given by |
|---|---|---|
| Acceptance | Which of the user's inputs is looked at first | `ord` ([inputs.md](inputs.md) section 1.6) |
| Hand-over, per agent | Which waiting message an idle agent gets next | The messages written in P first, by `ord`. Then the others: within one channel by `pos`; **between channels by the message's `created_at`, then its `id`** (a fixed order, not a promise about time). Every such message has its order row from its own transaction, so none waits for publication |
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
  when the message is there, in `ord` order. Idempotent by its key.
- Only an order row written by the channel's ordering machine is read.
- A message is in its channel once it has an order row. Until then the page shows it at the
  end.
- **An order row whose message is not here is not shown and not counted** (its message may
  have been in a voided tail of P). Reads and counts join to the message.
- **Delivery does not wait for another machine's order row.**
- An intent's channel cannot be used before the intent is delegated. After the intent ends,
  its channel can be read.

### 3.2 Delivery

To deliver is to give the message to the agent as a prompt when it is idle. **An @ never
interrupts a running turn**: delivered at once to an idle agent, held for a busy one. The
same between agents. To stop a turn there is "stop turn".

**A message is given to an agent in one form.** First a head written by workriver: who said
it; that sender's role, **taken from workriver's records, never from what the sender
claims**; the place (the channel and, if any, the thread's root); and the message's id.
Then the text as it is, line breaks kept.

- There is no distinction between "instruction" and "content", and the product keeps no
  table of whose word counts as what. Whose word an agent follows is said in the agents'
  guides: the user's by everyone; a manager's by a teamlead in what is the manager's to
  coordinate; a teamlead's by its workers.
- Others' text gets no quote marks and none of the cleaning that went with them: it is not
  folded into one line and no quote character in it is replaced.
- **One thing is still removed: characters that hide text or reverse its display order**, so
  that the page and the agent see the same text.
- A system notice that carries someone's words names their author in the same way.
- Defences against an agent that sets out to deceive (a message that claims to be the
  user's) are not built: the head says who workriver knows the sender to be, and a model
  that cannot tell the two apart is to be replaced, not fenced.

**An agent that answers without naming a place answers in the place
of the message that started its turn, but only when the daemon knows that delivery for
certain** (the post carries its turn, and that turn is the one the delivery was bound to).
Where it does not, the post without a place is refused: the agent names the place, which
the prompt gave it.

**`chat_delivery`** — the receipt. Key: `message_id`, `recipient`, `owner`.
**In P when the recipient is the manager; in the team's machine's stream when it is a
teamlead or a worker.** Only a delivery whose `owner` is the message's `recipient_side` is
read.

| Column | |
|---|---|
| `agent_id`, `generation` | Who it was accepted for |
| `turn?` | The turn the runtime said that prompt started; bound when it is confirmed, not before |
| `progress`, `reason?`, `result?` | [inputs.md](inputs.md) section 1.2. Result: `handed`; after that turn ended: `answered`, `not_answered`, or `ended` |

- The action id of a delivery is `(message_id, recipient)`.
- **Accepting asks the scope again**: a message written when the recipient could read its
  place and accepted when it cannot is `not_accepted`.
- **A turn's end settles only the delivery it names**, and only when it matches that
  receipt's action id, agent and generation. That delivery's result becomes:
  - `answered`, when a message of that agent in the same place carries that
    `author_turn`;
  - `not_answered`, **only when the sidecar states that it saw that turn's posts completely**
    (every post of the turn carried its turn, and none can still arrive) and none is in that
    place. No visible post is not evidence by itself;
  - `ended` in every other case: the turn ended, and nothing is claimed about an answer.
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
| cannot be confirmed, with **Resend** | It may have been issued and nothing shows it |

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
- Only the user has a read position.

## 4. The interface **[one-way]**

Written as Rust to fix the boundary; it is not the implementation.

```rust
/// What the caller may read and where it may post, as the database says now.
pub struct Scope { who: Author, read: Places, post: Places }

/// Facts the caller has authorized and resolved; chat does not look them up.
pub struct Routing { recipient: Option<Recipient>, side: Option<Side> }   // workriver-unit's Side
pub struct AuthorTurn(pub Option<Turn>);     // None when it is not certain

impl<B: ChatStore> Chat<B> {   // ChatStore: Backend, chat's own port
    // Writes take the caller's open unit of work.
    pub fn post(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, text: &str,
                routing: Routing, turn: AuthorTurn, record: Option<RecordRef>) -> Result<MessageId>;
    pub fn request_void(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId) -> Result<()>;
    pub fn mark_read(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, upto: Pos, hub: Hub) -> Result<()>;

    // The delivery side, called by the agent runtime on the recipient's side.
    pub fn next_for(&self, read: &B::View<'_>, scope: &Scope, agent: AgentId) -> Result<Option<Pending>>;
    pub fn accept(&self, tx: &mut B::Unit<'_>, scope: &Scope, d: DeliveryKey,
                  agent: AgentId, generation: u32, outcome: Accept) -> Result<()>;
    pub fn confirm(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, turn: Turn, outcome: Confirm) -> Result<()>;
    pub fn end_unconfirmed(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, reason: Reason) -> Result<()>;
    pub fn turn_ended(&self, tx: &mut B::Unit<'_>, turn: Turn, by: Option<DeliveryKey>) -> Result<()>;

    // Reads. A long message comes with its beginning only; `full` fetches it.
    pub fn read(&self, read: &B::View<'_>, scope: &Scope, place: Place, before: Option<Pos>,
                limit: u32, hub: Hub) -> Result<Page>;
    pub fn full(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Message>;
    pub fn unread(&self, read: &B::View<'_>, scope: &Scope) -> Result<Vec<Unread>>;

    // The user's page only.
    pub fn subscribe(&self, scope: &Scope) -> Subscription;

    // The module's own reaction: order messages that arrived from another stream.
    pub fn order_arrived(&self, tx: &mut B::Unit<'_>) -> Result<u32>;
}
```

- `Hub` is the page machine: its number and its machine.
- `B::Unit` is the caller's unit of work and `B::View` a consistent read: opaque handles of
  the backend ([code.md](code.md) section 4.5). Chat passes them to its own storage port and
  can do nothing else with them. The port, `ChatStore`, is a trait on the backend, so
  `Chat<B>` holds the backend and no port object, and a caller that writes an input and
  posts in one unit is generic over `B: InputsStore + ChatStore`. A unit is opened for a
  side and carries no principal: who acts is in `Scope`. A delivery's functions are called
  in a unit of the side the delivery belongs to (the page machine's side for a manager's);
  the SQLite backend maps the side to the stream.
- `Side` in `Routing` is `workriver-unit`'s `Side`, the same type a unit is opened for:
  `Project` is what section 2 writes as `hub`.
- A caller's closure may be run again by the backend ([code.md](code.md) section 4.5 item
  3), so nothing here has an effect outside the unit: subscribers hear of a post from the
  backend's change notice after the commit, not from `post`.
- **`accept` takes no turn.** The turn is bound by `confirm`, from what the runtime
  returned.
- `post` does not look anything up: the caller passes the one recipient, its side, and the
  author's turn or none. `access` builds `Scope` and `Routing` in the same transaction.
- `next_for` returns one message, never a list. It never returns a message while an earlier
  delivery to the same agent is `accepted` and not yet issued.
- `subscribe` exists for the user's page alone.

**State the module owns**: `message`, `chat_order`, `chat_delivery`, `chat_read`. Nothing in
memory but subscribers. The crate exports no table name and no SQL. Inside it, the rules call
chat's storage port; the module `sqlite` implements the port for the SQLite backend
(`impl ChatStore for Sqlite`) and is the only one that names `workriver-store`
([code.md](code.md) section 4.5).

| Caller | Uses | For |
|---|---|---|
| Page service | `read`, `full`, `post`, `mark_read`, `request_void`, `subscribe`, `unread` | The user reads and speaks |
| Command line, through the local API | `post`, `read`, `full` | An agent speaks and looks back |
| Work rules, merges | `post` with a record, inside their own transaction | Every notice (section 7); they store the returned id in their own row |
| Input handlers | `post` with a record, inside their own transaction | A gate answered, an approval settled, an agent stopped or closed |
| Agent runtime | `next_for`, `accept`, `confirm`, `end_unconfirmed`, `turn_ended` | Hand a message to an idle agent |
| `access` | builds `Scope` and `Routing` | Section 5 |

## 5. Who reads, who posts **[one-way]**

`access` builds the `Scope`; the module filters `read`, `full`, `next_for`, `accept`,
`unread` and `subscribe` with the same function.

| Who | Project channel and its threads | Intent channel and its threads |
|---|---|---|
| The user | read, post | read, post |
| Manager | read, post | its project's: read, post |
| Teamlead | — | its intent's: read, post |
| Worker | — | its intent's: read, post |
| **Blind worker** | — | **its blind task's thread only**: read, post |

- A blind worker is a worker holding a blind review not yet delivered. **An agent holds at
  most one undelivered blind review**; `task assign` and `task start` refuse a second. So
  its scope is one thread: the replies under `task.thread_root` of that task, and that root.
- A message elsewhere that @s it is `not_accepted` (not visible during a blind review), and
  its author sees that.
- In its thread a system message shows the record's own text; a card that refers to an
  object outside the thread shows the id and no more. An attachment is readable when its
  message is.
- After it delivers it is an ordinary worker. The scope is built anew at every call.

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
| A merge request given its turn; one sent back | The intent channel | The teamlead |
| A merge's result (merged, or failed and why) | The intent channel | The manager |
| A gate waiting | The task's thread | The user |
| An approval waiting | The agent's current task's thread; with no task, its intent channel; a manager's, the project channel | The user |
| An approval settled; a classifier's refusal | The same place | None |
| An agent stopped, closed, recovered, waiting for quota | Its task's thread, or its intent channel; a manager's, the project channel | The teamlead; for a teamlead, the manager; for a manager, the user |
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
