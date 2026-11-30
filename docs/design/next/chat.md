# next, revision 3: chat — channels and task threads

**Status: FIXED NOW**, except section 9 (the page's components), which is direction for N4.
The main document is [README.md](README.md).

Chat is one module, the crate `workriver-chat`. It owns its tables. The work rules, the
agent runtime, the page service and the command line use it through the functions of
section 4 and never read or write its tables. There is one implementation: the main SQLite
database and the ordinary sync. It is a concrete service, not a plug-in interface.

## 1. Shape **[one-way]**

| | What | Who is in it | Owner |
|---|---|---|---|
| **Project channel** | One per project | The user, the manager | The manager |
| **Intent channel** | One per intent; usable once delegated | The user, the manager, that intent's teamlead and workers | The teamlead |
| **Task thread** | One per task, under its intent's channel | As the intent channel | The teamlead |

- A channel is one line. There is no reply attached to a message and no tracking of replies
  owed.
- A task thread is the only kind of thread. A task's text, its worker's questions, its
  delivery, its findings are in its thread.
- Channels and threads are not created. A project's id names its channel, an intent's id its
  channel, a task's id its thread. There is no channel table and no member table.
- The module does not know what a task or an intent is. It knows three opaque places:
  `Place::Project(id)`, `Place::Intent(id)`, `Place::Thread { intent, thread }`.

## 2. Messages

**`message`** — stream: the stream of the transaction that writes it
([data.md](data.md) section 2).

| Column | |
|---|---|
| `project_id`, `intent_id?`, `thread_id?` | The place |
| `author` | `human`, an agent's id, or `system` |
| `author_generation?`, `author_turn?` | For an agent: the turn it posted in |
| `kind` | `text` / `system` |
| `text` | Markdown |
| `record_kind?`, `record_id?` | A system message's record (section 7) |
| `ord?`, `machine_id?`, `void_at?` | When it is an input: [inputs.md](inputs.md) section 1.1. Every message in P has an `ord` |
| `resend_of?` | The message this one re-sends |

- Insert only. No edit, no delete. `void_at` is the one column that changes.
- A reference in the text is written `<@agent:ID>`, `<@human>`, `<#task:ID>`. The page's
  input box picks them like names; what is stored is the id.

**`chat_recipient`** — who is to be prompted. Written once, with the message, in the same
transaction. **[one-way]**

| Column | |
|---|---|
| `message_id`, `recipient` (the key) | `recipient` is `human`, `agent:<id>`, or `owner` |
| `why` | `mention` / `default` / `system` |

| Who wrote it | With @ | Without @ |
|---|---|---|
| The user | Each agent named | `owner`: the channel's owner |
| An agent | Each agent named; `<@human>` marks the intent (or project) "needs you" | Nobody. It is in the channel and interrupts no one |
| A system message | As section 7 says for its record | |

- A named agent is that agent and no other, for ever.
- `owner` is resolved **when the message is handed over**, by the machine where the owner
  runs: the project's manager, or the intent's teamlead (`team.lead_agent_id`). The delivery
  row records which agent it was.
- Once a delivery row exists for a recipient, that recipient is never prompted with this
  message again by the system, whatever changes later.
- Duplicates are removed when the message is written. A recipient the author may not reach
  (section 5) is not written; the post is refused with the reason.

## 3. Order, delivery, read

### 3.1 Order

| Channel | Its ordering machine |
|---|---|
| Project channel | The page machine |
| Intent channel and its threads | The team's machine |

**`chat_order`** (`message_id` the key, `project_id`, `intent_id?`, `thread_id?`,
`pos` INTEGER, `at_human` INTEGER) — written by the ordering machine: in P for the project
channel, in its machine stream for an intent channel. `pos` counts within a channel, its
threads included. `at_human` says the message @s the user.

- **When the message's stream is the channel's ordering stream**, the order row is written
  in the same transaction as the message.
- **Otherwise** (the user or the manager posting in an intent channel, even one that runs on
  the page machine; a teamlead's handoff into the project channel), the ordering machine
  writes the order row in a transaction of its own when the message is there. It is
  idempotent by its key.
- A message is in its channel once it has an order row. Until then the page shows it at the
  end, "not delivered".
- An intent's channel cannot be used before the intent is delegated: it has no ordering
  machine. After the intent ends, its channel can be read.

### 3.2 Delivery

To deliver is to give the message to the agent as a prompt when it is idle. **An @ never
interrupts a running turn**: it is delivered at once to an idle agent and held for a busy
one. This holds between agents too. To stop a turn there is "stop turn".

The prompt begins with who said it, where, the message's id, and how many messages in that
place the agent has not seen. Text written by others goes through the one quoting function.

How much a message binds is said in that first line and in the guides: the user's words
bind every agent; a teamlead's bind its workers; a manager's are project-level arrangements
for a teamlead; a worker's are questions and reports.

**`chat_delivery`** — the receipt, in the stream of the machine the recipient runs on.

| Column | |
|---|---|
| `message_id`, `recipient` (the key) | As in `chat_recipient` |
| `agent_id`, `generation`, `turn?` | Who it was handed to, and the turn that prompt started |
| `progress`, `reason?`, `result?` | [inputs.md](inputs.md) section 1.2. Result: `handed`, then `answered` / `not_answered` |

- The action id of a delivery is `(message_id, recipient)`.
- The turn's end comes from the sidecar with the turn and the prompt that started it. Only
  the delivery whose action id is that prompt is settled: `answered` if the agent posted in
  the same place with that `author_turn`, else `not_answered`. A turn the harness started by
  itself settles nothing.
- "Read, not answered" is shown and nothing more. Nobody is chased.
- An agent speaks only by `workriver chat post`. Nothing is taken from its output.

What the page shows for one recipient:

| Shown | When |
|---|---|
| not delivered: B offline | No order row, and the machine is offline |
| not delivered: busy | Ordered, no delivery row, the agent is working or blocked |
| not delivered | Ordered, no delivery row, otherwise |
| delivered | `confirmed`, `handed`, the turn still running |
| (nothing) | `answered` |
| read, not answered | `not_answered` |
| not accepted: reason | `not_accepted` |
| checking / could not confirm | `unconfirmed` ([inputs.md](inputs.md) section 1.4) |

A message with several recipients shows each recipient's mark; its summary is the least
advanced one.

### 3.3 The user's read position

**`chat_read`** (P): `project_id`, `intent_id?`, `thread_id?`, `upto` (a `pos`).

- "Unread" means messages that @ the user and lie after `upto`: rows of `chat_order` with
  `at_human = 1` and `pos > upto`. It is counted on a partial index
  `chat_order(project_id, intent_id, pos) WHERE at_human = 1`, never by scanning messages.
- Only the user has a read position.

## 4. The interface **[one-way]**

Written as Rust to fix the boundary; it is not the implementation.

```rust
/// What a caller may read and where it may post. Built by `access` from the database,
/// for the caller and the moment of the call.
pub struct Scope { who: Author, read: Places, post: Places }

impl Chat {
    // Writes take the caller's open transaction. The message, its recipients, and (when the
    // streams agree) its order row commit with whatever else the caller writes in it.
    pub fn post(&self, tx: &mut WriteTx, scope: &Scope, place: Place, text: &str,
                record: Option<RecordRef>) -> Result<MessageId>;
    pub fn request_void(&self, tx: &mut WriteTx, scope: &Scope, message: MessageId) -> Result<()>;
    pub fn mark_read(&self, tx: &mut WriteTx, scope: &Scope, place: Place, upto: Pos) -> Result<()>;

    // The delivery side, called by the agent runtime.
    pub fn next_for(&self, read: &ReadTx, agent: AgentId) -> Result<Option<Pending>>;   // one, in order
    pub fn accept(&self, tx: &mut WriteTx, d: DeliveryKey, to: Turn, outcome: Accept) -> Result<()>;
    pub fn confirm(&self, tx: &mut WriteTx, d: DeliveryKey, outcome: Confirm) -> Result<()>;
    pub fn turn_ended(&self, tx: &mut WriteTx, turn: Turn, by: Option<DeliveryKey>) -> Result<()>;

    // Reads. A long message comes with its beginning only; `full` fetches it.
    pub fn read(&self, read: &ReadTx, scope: &Scope, place: Place, before: Option<Pos>, limit: u32) -> Result<Page>;
    pub fn full(&self, read: &ReadTx, scope: &Scope, message: MessageId) -> Result<Message>;
    pub fn unread(&self, read: &ReadTx, scope: &Scope) -> Result<Vec<Unread>>;

    // The user's page only.
    pub fn subscribe(&self, scope: &Scope) -> Subscription;

    // The module's own reaction: order a message that arrived from another stream.
    pub fn order_arrived(&self, tx: &mut WriteTx) -> Result<u32>;
}
```

- `WriteTx` is the store's write transaction. It carries the stream and the principal.
  `post` takes the message's stream from it.
- `next_for` returns one message, never a list: the queue can be as long as a channel.
- `Turn` is `(agent, generation, turn)`.
- `subscribe` exists for the user's page alone. Agents have no subscription: the command line
  asks and gets an answer.

**State the module owns**: `message`, `chat_recipient`, `chat_order`, `chat_delivery`,
`chat_read`. Nothing in memory but subscribers. The crate exports no table name and no SQL;
other code cannot reach these tables except through the functions above.

| Caller | Uses | For |
|---|---|---|
| Page service | `read`, `full`, `post`, `mark_read`, `request_void`, `subscribe`, `unread` | The user reads and speaks |
| Command line, through the local API | `post`, `read`, `full` | An agent speaks and looks back |
| Work rules | `post` with a record, inside their own transaction | Delivery, handoff, findings, merge requests; they store the returned id in their own row |
| Input handlers | `post` with a record, inside their own transaction | A gate answered, an approval settled, an agent stopped or closed |
| Agent runtime | `next_for`, `accept`, `confirm`, `turn_ended` | Hand a message to an idle agent |
| `access` | builds `Scope` | Section 5 |

## 5. Who reads, who posts **[one-way]**

`access` builds the `Scope`; the module filters `read`, `full`, `next_for`, `unread` and
`subscribe` with the same function. A list, a direct read, a delivery and a subscription
cannot disagree.

| Who | Project channel | Intent channel | Task thread |
|---|---|---|---|
| The user | read, post | read, post | read, post |
| Manager | read, post | its project's: read, post | read, post |
| Teamlead | no read; no post (its handoff arrives there through `team finish`, section 7) | its intent's: read, post | read, post |
| Worker | — | its intent's: read, post | read, post |
| **Blind worker** | — | — | **its own task's thread only**: read, post |

A blind worker is a worker holding a blind review task not yet delivered. Its scope is that
one thread, for every function. A message elsewhere that @s it is not delivered
(`not_accepted`: not visible during a blind review), and its author sees that. A system
message in its thread shows the record's own text only; a card that refers to an object
outside the thread shows no more than the id. After it delivers, it is an ordinary worker;
the scope is built anew at every call, so nothing carries over.

## 6. What is in a task thread

| Content | Written by | Form | Recipient |
|---|---|---|---|
| The task's text | The system, when the task is made or assigned | System message | The task's agent |
| The teamlead to the worker | Teamlead | Text, @worker | The worker |
| The worker's questions and reports | Worker | Text, @teamlead | The teamlead |
| Delivery | `task deliver` | System message: the delivery note | The teamlead |
| Findings | The review's delivery, one each | System message | With the delivery, the teamlead |
| A finding decided | The system | System message | Nobody |
| A gate waiting / answered | The system | System message | Waiting: the user. Answered: the teamlead |
| A reminder, a quota notice, a stop or a close | The system | System message | [runtime.md](runtime.md) section 6 |

There is no other way to speak to an agent than to @ it in a thread or a channel.

## 7. System messages

A delivery, a gate, an approval, a merge are structured records of their own. A system
message shows one in a channel: `kind = system`, `record_kind`, `record_id`, and one
sentence of `text` for people and agents. It is written in the transaction that writes the
record, and so in that record's stream. The page draws it as a card from the record.

| Record | Where | Recipient |
|---|---|---|
| A task's delivery | Its thread | The teamlead |
| A line's handoff | The intent channel | The manager |
| An intent's handoff | The project channel | The manager |
| A merge request | The intent channel | The manager |
| A merge result | The intent channel | The teamlead |
| A gate waiting | Its thread | The user |
| An approval waiting | The agent's current task's thread; with no task, its intent channel; a manager's, the project channel | The user |
| An approval settled; a classifier's refusal | The same place | Nobody |
| An agent stopped, closed, recovered, waiting for quota | Its task's thread, or its intent channel | The teamlead; for a teamlead, the manager |
| An intent abandoned or superseded | The intent channel | The teamlead |

**A handoff is a message.** The rows of a task, a line and a team hold no handoff text, only
the id of the message. The three commands write that message themselves, in their own
transaction, and store its id: `task deliver --note` (one sentence is enough),
`line close --handoff-file`, `team finish --handoff-file`. No command takes the id of an
existing message as a handoff. The product checks that the text is not empty, not that it is
good.

## 8. What the backend does, and what it does not

**Does**: messages; reading by channel and thread, in pages; delivery of an @ to an idle
agent; "not delivered", "read, not answered"; the user's read position; system messages;
the user's subscription.

**Does not, in this version, and keeps no place for:**

- reactions
- editing, edit history, deleting
- direct messages
- search
- presence
- "is typing"
- push notifications
- several devices for one user
- replies attached to a message; tracking of replies owed
- pins, bookmarks, reminders set by a person
- making, archiving, inviting to a channel
- taking an agent's speech from its output
- option buttons in a message (the user answers in words, or through a gate)

## 9. The page's components (direction, N4)

- From the present `frontend/web/src/conversations/`: the input box (`Box` in `Manager.tsx`),
  the two bubbles and their head (`Mine`, `Theirs`, `Head` in `Turns.tsx`), the status line
  (`Step`), and `content/`'s Markdown are material. The rest of that folder served
  `workriver ask`, discussions, ratings and options, and goes.
- Long lists are windowed with **`react-virtuoso`** (MIT; approved). Not the same author's
  commercial `@virtuoso.dev/message-list`. No chat component library.
- N4 starts by measuring a 10,000-message channel: Markdown of varying height, the anchor
  holding while paging up, a long message expanding. If it fails, another library needs the
  user's approval again.
- The @ picker is the existing `popover` with a command list.
