# next: chat — channels and threads

**Status: FIXED NOW**, except section 9 (the page's components), which is direction for N4.
The main document is [README.md](README.md).

Chat is one module, the crate `workriver-chat`. It owns its tables. The work rules, the
agent runtime, the page service and the command line use it through the functions of
section 4 and never read or write its tables. It is a concrete service, not a plug-in
interface.

**Chat does not deliver.** How a message addressed to an agent reaches it, and the state
the page shows for it, is [delivery.md](delivery.md), the same for a message as for an
answer, a stop and a close. Chat writes the message with its place in its channel and its
order number, and gives the form it is given to the agent in.

## 1. Shape **[one-way]**

| | What | Who is in it | Owner |
|---|---|---|---|
| **Project channel** | One per project | The user, the manager | The manager |
| **Intent channel** | One per intent; usable once delegated | The user, the manager, that intent's teamlead and workers | The teamlead |
| **Thread** | Any message of a channel may have one; optional | As its channel | As its channel |

- A channel's main line is one line.
- **A thread is Slack's**: flat replies under one message of the same channel, the **root**.
  Start new topics in the channel. Both users and agents reply in the thread of
  the original post, including the first reply (the user, 2026-12-10).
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

**`message`** — in the main file ([data.md](data.md) section 6.1).

| Column | |
|---|---|
| `project_id`, `intent_id?`, `thread_root?` | The place |
| `author` | `human`, an agent's id, or `system` |
| `kind` | `text` / `system` |
| `text` | Markdown |
| `record_kind?`, `record_id?` | A system message's record (section 7) |
| `said?` | Beside a notice of an agent (stopped, started again, could not start, not started again, out of quota, closed): what its `text` says as a kind and values (`AgentNotice` in `agents/notice.rs`, JSON), for the page to say in the reader's language. Beside a `question`: what it asks, each question with its options, and when it was asked (`Asked` in `inputs/question.rs`). Beside an idle reminder: that it is one, for the service alone ([runtime.md](runtime.md) section 6). Beside a `found_merged`: the line's number and branch, the commit, the base and the machine's name (`FoundMerged` in `merges/posts.rs`), for the page too; the text leaves out the branch and the base, which are names an agent gave. Only the service writes it: it is part of the record, which no post of an agent or the user can give. A row from before it, or a kind this build does not know, is shown by its `text`. The agents and the CLI read `text`, which is English |
| `recipient?` | **At most one**: `human`, `agent:<id>`, `manager`, `teamlead`; or none |
| `pos` INTEGER | Its place in its channel, given when it is written; one message per channel and `pos` (section 3.1) |
| `order_no?` INTEGER | The order number of a message that has an agent or a role as its recipient: 1000 when the author is the user or the system, 2000 a manager, 3000 a teamlead, 4000 a worker ([delivery.md](delivery.md) section 5). **A post computes it from the scope's `who`, once; nobody passes it and nothing changes it**. The table refuses a message to an agent or a role without one |
| `draft?` | The page's draft id of the user's post (page.md P5): **one message per author and draft**. The one write every post goes through finds its author's message under that draft and returns it, writing nothing, whatever routes the post (with a delivery or quiet). The page sends one; the service gives its own to what it posts once, a `found_merged` and the card of a question of Codex's, by its output row. The draft of the user's answer to a question is its card's id, and from the second opening on that opening's number after it, `CARD:2` (section 7): under it other words, which elsewhere are the same post, are refused |
| `void_at?` | The user's request to take it back ([inputs.md](inputs.md) section 1.5). The one column that says so: a `give` reads its `void` here, and the delivery row has none |

- Insert only. No edit, no delete. `void_at` is the one column that changes; the
  unit that sets it decides nothing of the message's delivery
  ([delivery.md](delivery.md) section 7).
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

- `agent:<id>` is that agent and no other, for ever.
- `manager` and `teamlead` are the role. **A role is one agent for its whole life**
  ([delivery.md](delivery.md) section 4), so `delivery` resolves the role to that agent
  when the message is written, always, and the delivery row records it. A message to a
  role that was never started, or whose holder is being replaced, waits for that agent's
  next start.
- **@manager in an intent channel is allowed.** The manager is prompted wherever the
  intent runs.
- `human`: no delivery. The message counts as unread for the user until read (3.3).
- A recipient the author may not reach (section 5) refuses the post, with the reason.
  `access` decides that, and resolves the user's post without an @ to the channel's owner,
  when it builds the routing: both rules are there and nowhere else. Chat checks only that
  what it is given fits: the recipient and the place (`teamlead` only in an intent channel
  or a thread of it), and that a post of the user has a recipient.
- **Chat does not know which agent a role is.** `delivery` resolves it.

## 3. Order, delivery, read

Two orders, each its own. **[one-way]**

| Order | What it decides | Given by |
|---|---|---|
| Per agent | Which of its messages an agent's sidecar writes to the harness next | Two stored integers, by which the sidecar alone decides: the smaller order number first, then the smaller written number ([delivery.md](delivery.md) R4; the data service sorts by the same two to show a waiting message's place, and decides nothing by them). Nothing else: no channel head, no `created_at`, no `id` |
| Publication | Where a message stands in its channel | `pos` |

### 3.1 Publication

**A message's `pos` is given when it is written**, in the unit that writes it: one above
the highest `pos` of its channel. `pos` counts within a channel, its threads included, and
only grows. Needs: serial with every other post in the channel (the data service's writes
are). **A channel holds one message at a `pos`**: the channel and `pos` are a unique key,
the index `message_pos` on (`project_id`, the intent as text, empty when absent, `pos`), so
that a project's channel, whose messages have no intent, is held as an intent's is; the
next post's `pos` is one seek of it. A message is in its channel from the moment it is
written; there is no other order.

- An intent's channel cannot be used before the intent is delegated. After the intent ends,
  its channel can be read.

### 3.2 Delivery

**A message with an agent or a role as its recipient is a delivery of kind `message`**
([delivery.md](delivery.md)). It is given to the agent's sidecar when it is written; the
sidecar writes it to the harness as a prompt when the agent is free
([delivery.md](delivery.md) section 5), for every sender's messages alike.

**A message is given to an agent in one form.** Workriver writes a head line naming who
said it, with the sender's role **taken from workriver's records, never from what the
sender claims**. It gives the message's id and, for a notice, the record it is about.
It gives the place (the channel and, if any, the thread's root) and the recipient a reply
goes to ([agents-cli.md](agents-cli.md) 5.2). A blank line follows, then the text as it
is, line breaks kept. With a delivery, a line of workriver's own with the numbers of what it hands in and its counts is under the
head, above the blank line. Chat builds the form (`Message::form`, of the message section 4's `given` reads). The caller supplies
the sender's role and the recipient's blind binding from the records. A blind reviewer
gets only its task thread and its teamlead as a reply address. The manager chose this
same head for the brief and an agent's message reads. A user gets no head field.
The brief quotes the first line of the text under the head.

- There is no distinction between "instruction" and "content", and the product keeps no
  table of whose word counts as what. Whose word an agent follows is said in the agents'
  guides: the user's by everyone; a manager's by a teamlead in what is the manager's to
  coordinate; a teamlead's by its workers. **The order number is not that**: it only says
  whose message goes first.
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

**An agent's post always names where it goes** (the user's decision of 2026-12-06).
The prompt gives the agent the place of the message it is given, and
`workriver chat post` takes a place; a post without one is refused. Nothing is taken
from the turn a post was written in, and whether a message was answered is not
tracked: the state says whether the message took effect, and what the agent wrote is
in the conversation.

- An agent speaks only by `workriver chat post`, and by one thing taken from its output: a
  question Codex asks and does not wait for (section 7).

What the page shows for a message ([inputs.md](inputs.md) section 1.2 has the page's words):

The words for each state, and what stands beside a message that is not ended (the agent's
state when it is not running, the message's place among the agent's waiting messages,
which is how starvation shows (the user's decision 109), how long it has been in progress),
are [delivery.md](delivery.md) sections 4 and 9.

**The page has one button on a message: "take back", on the user's own message while it
is `waiting`** (the user's decision 111); then "take-back asked" until the row ends
(decision 173).

### 3.3 The user's read position

**`chat_read`** — key: `project_id`, `intent_id`, `thread_root` (the two optional ones
stored as empty text when absent). `upto` (a `pos`).

- "Unread" means messages whose recipient is the user and that lie after `upto`: messages
  with `recipient = 'human'` and `pos > upto`, counted on the partial index
  `message(project_id, intent_id, thread_root, pos) WHERE recipient = 'human'`.
- **A read position never moves back**: a mark-read below the stored `upto` changes nothing.
- Only the user has a read position.
- **Unread is counted and listed over the projects asked for** (section 4: `unread`,
  `Within::Projects`): each project's places in the index's order, a seek to each
  project's first place, so a project not asked for is not visited.

### 3.4 Messages between agents

A message is **between agents** when its recipient is an agent or a role and its author is not
the user, whatever record it carries and whether an agent or workriver wrote it
(`Message::between_agents`). What the user wrote, what is to the user and what is to nobody is
not. The page folds them (page.md 7.1; the user, 2026-12-26: «agent → agent：一样 默认收起来»);
nothing else depends on it: not what is delivered, not who may read, not what is unread. A
folded root stays in its channel only when its thread has a reply that is shown, so chat counts
those beside all replies (section 4), on the partial index `message_shown`, whose words are the
rule's.

## 4. The interface **[one-way]**

Written as Rust to fix the boundary; it is not the implementation.

```rust
/// Who acts, what it may read and where it may post, as the database says now. `access`
/// builds it, anew at every call.
pub struct Scope { who: Who, read: Places, post: Places }
pub enum Who { Human, Agent { id: AgentId, role: Role }, System }
/// A set of places, as a rule and not a list (section 5's table).
pub enum Places {
    All,                                             // the user; workriver itself
    Project(ProjectId),                              // a manager: the project channel and every intent channel of it
    Intent(IntentId),                                // a teamlead, a worker
    Thread { intent: IntentId, root: MessageId },    // a blind worker
}
/// The one fact of others chat needs: an intent channel's project, once the intent is
/// delegated; None before, and None for an id that names no intent (a channel nobody may
/// reach: its read is refused as out of scope, its post as not delegated). After the intent
/// ends or is abandoned, `work` still answers.
/// `node` supplies the function.
pub type TeamOf<B> = fn(&B, &<B as Backend>::View<'_>, &IntentId)
    -> Result<Option<ProjectId>, Fault>;

/// The recipient, as facts the caller has authorized and resolved; chat does not look them
/// up. A post to an agent or a role has a delivery; one to the user or to nobody has none.
pub enum Addressee { Agent(AgentId), Manager, Teamlead }
pub enum Quiet { Human, Nobody }

/// A message that has an agent or a role as its recipient, as `delivery` needs it to
/// write the message's delivery row in the same unit.
pub struct Addressed { message: MessageId, recipient: Recipient, place: Place, order_no: u32, void: bool }

/// What writes a post's delivery, called by chat in the unit of the post with the chat it
/// is called from. It may hold state, and it may post (the notice to a sender), which calls
/// it again. `node` supplies it (`delivery::deliverer`).
pub struct Deliver<B>(Arc<dyn Fn(&Chat<B>, &mut B::Unit<'_>, &Addressed) -> Result<()>>);

impl<B: ChatStore> Chat<B> {   // ChatStore: Backend, chat's own port
    pub fn new(backend: Arc<B>, team_of: TeamOf<B>, deliver: Deliver<B>) -> Chat<B>;
    /// A chat that only reads: it has no `Deliver` and no function that posts.
    pub fn reader(backend: Arc<B>, team_of: TeamOf<B>) -> Reader<B>;

    // Writes take the caller's open unit of work.
    // `draft`: the page's draft id (section 2); the same again is the message it posted.
    pub fn post_to(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, text: &str,
                   to: Addressee, record: Option<RecordRef>, draft: Option<&str>) -> Result<MessageId>;
    pub fn post_quiet(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, text: &str,
                      to: Quiet, record: Option<RecordRef>, draft: Option<&str>) -> Result<MessageId>;
    pub fn request_void(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId) -> Result<()>;
    /// As `request_void`, of a message workriver sent for the user on a record of `kind`, a
    /// schedule's run: `request_void` refuses it. Who may is the caller's to check.
    pub fn ask_back(&self, tx: &mut B::Unit<'_>, message: &MessageId, kind: &str) -> Result<()>;
    pub fn mark_read(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, upto: Pos) -> Result<()>;

    /// For `delivery`, which acts as workriver: the message, whose `form(role, blind, said)` is
    /// the one it is given in (3.2). `role`: the sender's, from the records. `said`: a line of
    /// workriver's own.
    pub fn given(&self, read: &B::View<'_>, message: &MessageId) -> Result<Option<Message>>;

    // Reads. A long message comes with its beginning only; `full` fetches it.
    pub fn read(&self, read: &B::View<'_>, scope: &Scope, place: Place, before: Option<Cursor>,
                limit: u32) -> Result<Page>;
    pub fn read_older_than(&self, read: &B::View<'_>, scope: &Scope, place: Place, at: MessageId,
                           limit: u32) -> Result<Page>;
    /// A page around a message of the place, wherever it is in the place's order.
    pub fn read_around(&self, read: &B::View<'_>, scope: &Scope, place: Place, at: MessageId,
                       limit: u32) -> Result<Page>;
    /// A page forward from a page's `newer` or `upto`.
    pub fn read_after(&self, read: &B::View<'_>, scope: &Scope, place: Place, after: Cursor,
                      limit: u32) -> Result<Page>;
    /// The user's unread messages themselves, in pages (`unread` counts them).
    pub fn unread_messages(&self, read: &B::View<'_>, scope: &Scope, within: Within,
                           after: Option<UnreadAt>, limit: u32) -> Result<Unreads>;
    pub fn full(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Message>;
    /// Several messages by id, each as a page gives it: a long one as its beginning.
    pub fn beginnings(&self, read: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<Message>>;
    /// For a search (section 10): `f` gets each message in scope, or of `channel` alone, the largest
    /// id first, until it gives false. `Words` is its phrases: what each matches, and the excerpt.
    pub fn pass(&self, read: &B::View<'_>, scope: &Scope, channel: Option<Channel>, sought: &Sought,
                f: &mut dyn FnMut(Passed) -> Result<bool, Fault>) -> Result<()>;
    /// The user's unread messages in these projects, per place that has any.
    pub fn unread(&self, read: &B::View<'_>, scope: &Scope, projects: &BTreeSet<ProjectId>) -> Result<Vec<Unread>>;
}
```

- **A scope is a rule, not a list of channels.** Why: it is built at every call, and the
  user's, a manager's and workriver's own would otherwise list every intent the project
  ever had, read from `work`'s tables each time. A rule is tested against a place or a
  stored message (which carries its project, intent and root) with no lookup. What chat
  still needs of an intent channel, its project, it asks for one channel at a time through
  `team_of`, in the view or unit of the call. `Places::Project(p)` holds an intent channel
  when `team_of` says its project is `p`. An intent `team_of` answers none for has no
  usable channel (3.1). A stored message whose project is not the one `team_of` gives its
  intent is a fault: rows that contradict each other are wrong, not out of scope.
- **The types here are chat's, and `access` builds them**: `Scope`, `Who`, `Role`, `Places`,
  `Place`, `Recipient`, `Addressee`, `Quiet`. `access` keeps no types of its own for them
  but `Routed`, which of the two a routing is; it keeps
  the rules (who may reach whom, the owner of a channel). The ids (`AgentId`, `MessageId`,
  `ProjectId`, `IntentId`) are one type each for chat and the binary, in `workriver-unit`
  beside `MachineId` ([code.md](code.md) section 4.2).
- `B::Unit` is the caller's unit of work and `B::View` a consistent read: opaque handles of
  the backend ([code.md](code.md) section 4.5). Chat passes them to its own storage port and
  can do nothing else with them. The port, `ChatStore`, is a trait on the backend, so
  `Chat<B>` holds the backend and no port object, and a caller that writes an input and
  posts in one unit is generic over `B: InputsStore + ChatStore`. A unit carries no
  principal: who acts is in `Scope`.
- **Outside the crate `ChatStore`'s methods cannot be called**: each takes chat's
  witness, which only chat makes ([code.md](code.md) section 4.5 item 2). Its SQLite implementation, with its SQL, is in the store package
  ([services.md](services.md) U6). The functions above are the whole interface.
- A caller's unit may be rolled back whole ([code.md](code.md) section 4.5 item 3), so
  nothing here has an effect outside the unit: the page hears of a post from the
  backend's change notice after the commit, not from the post.
- A post looks nothing up but `team_of` and the channel's highest `pos`: the caller passes
  the place and the one recipient. `access` builds `Scope` and the routing in the same
  unit.
- **A post gives the message its `pos`** (3.1) **and writes the order number.** The order
  number is from `scope.who`: the user and the system 1000, a manager 2000, a teamlead
  3000, a worker 4000; none when the recipient is the user or nobody. It is the writer's
  role at that moment and is never computed again.
- **`post_to` calls `Deliver` with `Addressed`**, in the unit of the post, for a message
  with an agent or a role as its recipient, also for a role (which agent a role is, is not
  chat's to know): chat calls what it was given, and `delivery` writes the message's
  delivery row in the same unit ([delivery.md](delivery.md) R1). A post returns the
  message's id. `post_quiet` cannot be given an agent or a role, nor `post_to` the user or
  nobody. `request_void` sets `void_at` and calls `Deliver` with `void` in the same unit.
  `TeamOf` is a function and holds no state; `Deliver` holds what `delivery` needs (the
  agents' objects and rows) and is not a function of the backend alone.
- `form` works on a message by id and is `delivery`'s alone.
- **A position is a place and a `pos`** ([services.md](services.md) 4.3). `Cursor` is
  opaque and comes from the `Page` before. With one writer `pos` only grows and is never
  given twice, so a reading needs nothing else.
- `read` returns at most `limit` messages (clamped to 1..=200), back from the newest or
  from a cursor, by `pos`. A page says whether older ones remain.
- **A page says where it stands both ways** (page.md 21.2 rule 4): `older`, where the next
  older page starts (none: nothing older); `newer`, where the next newer page starts, only
  when more remains (none: the page reaches the newest); and **`upto`, always**, where it
  was read up to. Every one of them is read in the page's one view. A forward page gives
  the messages above its cursor by `pos`, each once. **Catching up** is `read_after` from
  the `upto` held, then from each answer's `newer` until an answer has none, holding the
  last answer's `upto`: it gives every message written since, once, in order.
- **No read of a page visits a place's history** (perf.md 3 item 1): each is a seek and at
  most the page's rows, on the place index `message(project_id, intent_id, thread_root,
  pos)`; a thread's replies among them (limited before the root joins them), the reply
  counts on the same index, the unread rows on the index of section 3.3.
- **`read_older_than`** reads strictly before a message id. It checks the
  caller, channel, thread and anchor as `read_around` does, then reads back
  as `read` does. The thread's own root is a valid anchor. Only one of
  `before`, `older_than`, `around` and `after` may be given.
- **`read_around`**: the message is in its page, wherever it is: about half the page older
  than it, it, and the rest newer; fewer on one side, more on the other. The page has
  `older`, `newer` and `upto` as any page. A message the scope may not read, one of
  another place (another channel, thread or the main line) and one that does not exist are
  all "no such message"; a place the scope may not read is refused as `read` refuses it.
- A page read forward has as `older` where its first message stands, read back; going back
  from it may give an empty page, which says no `older`.
- **`read_after`** takes a forward cursor only, and `read` a backward one only: the other
  is refused by chat (`Refusal::WrongWay`). The route refuses a position from another place
  because its tag binds it to its list, channel and thread (`http/wire.rs`, page.md 21.2 rule 4).
- **`unread_messages`**: the user's alone (`NotTheUser` otherwise; permissions.md R15:
  which messages those are). `within` is one place (`Within::Place`), one project
  (`Within::Project`: its channel and its intents' channels, with their threads) or a set
  of projects, each as one (`Within::Projects`). There is no "everything": chat knows no
  project's state, and the user's every place is the open projects' (page.md 7.2, decided
  by the user 2026-12-09), a set its caller reads and passes; `unread` counts over such a
  set too. A position in a project that is no longer in the set goes on after it (its
  rows are not the set's now), where one project's position in another is refused
  (`WrongWay`). Which messages: what `unread` counts, the messages to the user
  after the user's read position. **Each is read as any message (R14)**: one the scope may
  not read is left out. The order is the unread index's own key: project, intent, thread
  root, `pos`; so by conversation (a channel, then its threads), oldest first inside one,
  and no order across conversations by time. `UnreadAt` is opaque: the place and `pos`
  of the last row given; `next` is there only when more remains. Each row as a
  page gives it (a long text as its beginning). Limit clamped to 1..=200.
- **A root carries `replies` in every page** (`read`, `read_older_than`, `read_around`, `read_after`,
  `unread_messages`) and in `beginnings`: the count of its thread's replies, and beside it
  (`shown`; `replies_shown` on the wire) the count of those that are not between agents
  (section 3.4). A reply has none, and `full` gives none.
  **The user is also told whether one of those replies is unread** (the user, 2026-12-10;
  `unread`; `replies_unread` on the wire, there only when so): one to the user after the
  thread's read position, the rule of section 3.3, so a message between agents never is.
  An agent is not told it: only the user has a read position. All three are one read for
  the page. The channel shows no preview of the latest reply (page.md 7.1).
- A long text (over 4096 bytes) comes in a page as its beginning, the first 1,200
  characters and at most 12 lines, marked long; `full` returns it whole.
- **`beginnings`** returns the messages named, each as `read` gives it in a page (a long
  text as its beginning, marked long; `full` returns it whole; a root with its count of
  replies). **The scope is checked for
  each message on its own**: a message the scope may not read, and one that does not
  exist, are left out, and nothing says which of the two it was; neither is an error. The
  answer is in the order asked, without the ones left out. At most 200 ids; more is
  refused. It is for a caller that holds ids in its own rows (the delivery notes of a page
  of tasks) and would otherwise call `full` once per message and carry every text whole.

**State the module owns**: `message` and `chat_read`. Nothing in memory.
The delivery row is `delivery`'s ([data.md](data.md) section 6.1). The crate exports no
table name and holds no SQL: the SQLite implementation of its port is in the store package
(`impl ChatStore for Sqlite`; [code.md](code.md) section 4.5). The caller names the
backend when it supplies `team_of` (`Chat::<Sqlite>::new(b, work::team_of::<Sqlite>, deliver)`).

| Caller | Uses | For |
|---|---|---|
| Page service | `read`, `read_around`, `read_after`, `full`, `post_to`, `post_quiet`, `mark_read`, `request_void`, `unread`, `unread_messages` | The user reads and speaks. A message's state it reads from `delivery` |
| An agent's command line, through its machine service | `post_to`, `post_quiet`, `read`, `full` | An agent speaks and looks back |
| Work rules, merges | `post_to` or `post_quiet` with a record, inside their own transaction | Every notice (section 7); they store the returned id in their own row |
| Work rules, for a list of tasks | `beginnings`, with the reader's scope | The texts of the messages their rows name |
| Input handlers | `post_to` or `post_quiet` with a record, inside their own transaction | A gate answered, an approval settled |
| `agents`, for a schedule | `post_to` with the schedule as its record (X27); `ask_back` (W42); each in the unit that writes the schedule | A run to the project's manager; a run that has not ended, asked back by a change, a pause or a deletion |
| `delivery`, recording an end | `post_to` or `post_quiet` with a record, in the unit that records it | The notice to the sender under [delivery.md](delivery.md) section 9. (The message a close leaves in the agent's place is written by `agents`, in the unit that records the agent closed, also for a close the machine service ended; a stop that took effect leaves none as built: [permissions.md](permissions.md) X7) |
| `delivery` | `Addressed`, through the `Deliver` it built; `form`; `Places::holds` for the recipient's scope | A message's delivery row, in its unit; the prompt's text when it is given |
| `node` | `new` with `work`'s `team_of` and `delivery::deliverer`; `reader` for the modules not built yet | Assemble |
| The view of a search | `pass`, `beginnings`, `Words`, with the caller's scope | `chat find` (section 10) |
| `access` | builds `Scope` (the caller's, or an agent's from its row) and the routing (`Routed`) | Section 5 |

## 5. Who reads, who posts **[one-way]**

`access` builds the `Scope`; the module filters `read`, `full`, `beginnings`
and `unread` with the same function, and `delivery` asks it when a message is written. That
function is chat's, `Places::holds`, and `access` authorizes a read or a post of a place
with it too: the rule is written once.

**The scope of an agent that is not the caller.** A message's delivery row needs the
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
- A message elsewhere that @s it is `not_done`, `not_visible`, when written, and its author is
  told by the notice of every `not_done`, written in that same unit
  ([delivery.md](delivery.md) section 9). Nothing from elsewhere can be waiting for it: it did not exist before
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
| Delivery | `task deliver` | System message: the delivery note; one for each other text it hands in | The teamlead; the others nobody (the first says what came with it), and the page draws no card of them |
| Findings | The review's delivery, one each | Record cards: system messages with no recipient | Nobody (the delivery's message prompts the teamlead once) |
| An addition to a finding | `finding note` | By its reviewer: a system message of its text, in the review's thread. To whoever works on a task it caused: a fixed sentence naming that task, in the task's thread | The teamlead; that task's agent |
| A gate waiting / answered | The system | Waiting: a record card. Answered: a notice | Waiting: nobody. Answered: the teamlead; of a gate put before a task, the agent that waits ([task-panel.md](task-panel.md) 2.15) |
| A reminder, a quota notice, a close (a stop leaves no message as built, [permissions.md](permissions.md) X7) | The system | System message | [runtime.md](runtime.md) section 6 |

## 7. Every notice is a message with an @

There is **one mechanism**: a message, with at most one recipient, delivered as
[delivery.md](delivery.md) says. **Every system message is of level 1**
(order number 1000, the user's decision 108). Nothing has a route of its own. A delivery, a handoff, a merge request, a
reminder, a prompt to an agent are all that.

The structured records stay what they are. A system message shows one in a channel:
`kind = system`, `record_kind`, `record_id`, one sentence of `text`. It is written in the
transaction that writes the record. The page draws it as a card.

**Two kinds of system message, told apart by the recipient column and nothing else.**
A **record card** has no recipient: it is published in its place, makes no delivery row, and
prompts nobody, now or later (a task's root, each finding, an approval). A **notice**
has its one recipient and is delivered like any message (a delivery, a handoff, a merge
request). A review's delivery is one notice and as many cards as it has findings.

| Record | Where | Recipient |
|---|---|---|
| A task made | The intent channel (it becomes the thread's root) | None |
| A task's delivery | The task's thread | The teamlead |
| An addition to a finding (`finding_noted`) | The review's thread; and the thread of each task the finding caused that is `todo` or `doing` and not blind | The teamlead, unless it wrote it (the user's in a blind review: in the intent's channel, for its reviewer reads the thread), told whoever wrote it which open tasks of its own must meet it: before the user's words, and after a reviewer's in a message of workriver's own (in a blind review: in the intent's channel); that task's agent, unless it wrote it or is the teamlead |
| An addition to what a task asks (`task_noted`), with its text: by the teamlead or the user | The task's thread | Its agent, while it is `doing`, unless it wrote it; the teamlead too when the user wrote it. The teamlead that does the task itself: once, as its agent |
| A task dropped (`task_dropped`), with when, as the task has it, and why: by the teamlead or the user | The task's thread | Its agent, if it has one that is not closed; the teamlead too when the user dropped it: one that does the task itself, once, to stop and to plan again. Never the one who did. What the teamlead is told of the agent is what was sent: told to stop, closed and not told, or nothing when there is none |
| The user's decision on a finding (`finding_decided`), while the intent is under way: the decision, the one it changes with the tasks made for it and their states, what is next, the user's note | The review's thread; a blind review's: the intent's channel, for its reviewer reads the thread | The teamlead |
| Findings put off that the user picked to do together: each by its name, id and review, what is next; and who decides the intent's findings, when the user changes it | The intent's channel | The teamlead |
| The title, the goal or the brief of an intent under way, changed (W9): that one of them did, by the user or by the manager, and that `workriver brief` shows them; never what they say. One message an edit, with who decides the findings when the same edit changes that; none when nothing changed, or in a draft | The intent's channel | The teamlead |
| A line's handoff | The intent channel | The manager |
| **An intent's handoff** | **The intent channel** | The manager |
| A merge request | The intent channel | The manager |
| A merge's result (merged, or failed and why) | The intent channel | The manager |
| A line's change found in its base without the user's yes (`found_merged`, [README.md](README.md) 5.6): the record is the line; what the text says is in `said` too, for the page to say in the reader's language | The intent channel | The user. No agent is prompted |
| A gate put before a task (`task_held`), by its agent or the teamlead: the record is the gate | The held task's thread | The teamlead, or the task's agent: the one who did not put it. None on a blind task |
| A gate waiting | The task's thread | None. Its own row and number tell the user ([page.md](page.md) sections 4 and 7.2) |
| An approval waiting | A blind worker: always its review's thread, including after delivery. Otherwise the agent's current task's thread; with no task, its intent channel; a manager's, the project channel. **Its text says only that an approval waits** (below) | None. Its own row and number tell the user ([page.md](page.md) sections 4 and 7.2) |
| **A question its agent does not wait for** (`question`): asked with `chat post --ask`, or Codex's `request_user_input_async` ([sidecar.md](sidecar.md) section 5.5). The record is the agent, the text what it asks. Signed by the agent. Codex's is written once, when its output row arrives, whatever its age, before the row's copy counts as stored. Where its text shows nothing, the first title that shows something is the card's text; a row in which nothing shows has no card | `--ask`: a topic of its own, where the agent says. Codex's: as an approval's | None. Its own row and number tell the user, until it is answered or settled (below) |
| An approval settled; a classifier's refusal (**the refusal's is not built**: [permissions.md](permissions.md) S8) | The same place | None |
| An agent stopped, closed, recovered (but by the next row), waiting for quota (its harness cannot be used, reason `quota`) | Its task's thread, or its intent channel; a manager's, the project channel. For a blind worker's quota notice, always its review's thread | The teamlead; for a teamlead, the manager; for a manager, the user. **"An agent stopped" is not written while that teamlead or manager is closed**; the others are (below). A quota used up is also a row of "needs you" while a message waits for the agent (the user, 2026-12-13; [page.md](page.md) 7.2) |
| A manager or a teamlead that ended by itself is started again (X10) | Its intent's channel (its task's thread while it does one); a manager's, the project channel | None: it is there to be seen later. **That it stopped is not written too** |
| A manager or a teamlead ended soon after its start five times in a row and is not started again ([runtime.md](runtime.md) section 7) | The same place | A teamlead's: the manager. A manager's: none, since the user has a row of it in "needs you" |
| An expired sign-in (its harness cannot be used, reason `sign_in`) | No message. The fact is on the agent's row and in "needs you" ([runtime.md](runtime.md) section 6). For both reasons above, Claude sets the fact only before model output. The CLI's words stay in the agent's output | — |
| An idle reminder | [runtime.md](runtime.md) section 6 | As said there |
| An intent abandoned or superseded | The intent channel | The teamlead |
| A to-do started, by the user or the manager (decision 134) | The project channel | None |
| A change of one of the project's texts of rules suggested (`rules`, W2c): the manager's own message, its text the reason, its record the suggestion | The project channel | None. Its own row tells the user, until it is answered or out of date |
| A text of the rules in force by the user's save (`rules`, W2b); a suggestion accepted or declined (W2d) | The project channel; an answer: the suggestion's thread | The manager |
| The rules for everyone, or for running the work, in force by the user's save or by an accepted suggestion (`rules`). Not a declined one | The channel of each intent that takes work (delegated, its team not finished or stopped for good) on a machine that is not removed, whatever became of its teamlead's process or its machine's connection | The teamlead |
| Something the user or an agent sent that did not get through (`delivery_failed`: a delivery that ended `not_done` or `unknown`, except for a stop with `turn_ended`, [delivery.md](delivery.md) section 9) | Where the sender did it (decision 127): a failed message, its own place (channel or thread); an answer, the thread of the approval or question card it answers; a stop, a close, the channel where its agent is (its intent's; the project's for a manager), in no thread | Whoever sent it. (A message the system wrote tells nobody) |
| A schedule suggested (`schedule_suggestion`, W43): the manager's own message, its text the reason, its record the suggestion | The project channel | The user |
| A suggested schedule accepted or declined (`schedule_suggestion`, W44). Its record kind is never a run's, so nobody asks it back | The suggestion's thread | The manager, also a closed one |
| A schedule's run (`schedule`, its record the schedule): the paragraph of [runtime.md](runtime.md) 6.1, then the instruction. Written by X27 alone, so no agent's post has that author and record, and an agent's copy of one stands under `from agent` | The project channel; the manager answers in its thread | The manager |
| An agent restarted (the user's decision 90) | [sidecar.md](sidecar.md) section 9 | The restarted agent |

In the manager's reading (2026-12-14), the fixed sentence rule covers what workriver
signs (`author = system`), while `kind = system` also marks cards an agent signs with
its own words (a delivery, handoff, finding, merge or question).

**A question to the user** has a row beside its card, `question` ([inputs.md](inputs.md) 2.1), which
`inputs` owns. Nothing else says how it stands: not that the card was read, nor what stands in its thread.

| From | To | By |
|---|---|---|
| – | open, at opening 1 | Its agent: `--ask`, or Codex's tool; in the unit of its card |
| open | answered | The user, in the form, and only so; in the unit of their message |
| open | settled | Who asked it with `--ask`, by `chat settle`: the user answered in words, or it is no longer needed. Final |
| answered | open, at the next opening | The delivery of that answer ended `taken_back` or `not_done`, in the unit that records it, and only while it is still the question's answer. `unknown`, and a take-back that is only asked for, change nothing |

- **Settled claims no answer**: not that the user agreed, nor to what. Nothing is posted and nobody is told.
  It gives no right, starts nothing and never stands for a gate's answer. What the user wrote and what the
  agent made of it stand in the thread, each in its own words. Words there settle nothing by themselves.
- **Whether an open question still waits is not stored, it is asked**: `inputs::question`'s `may_wait`. Its
  agent is not closed, its card's intent is under way, its project is open. Every list, number and refusal asks
  it. So nothing is written when one of these ends, and a question waits again when its intent is opened again
  or its manager or teamlead is started again (the same agent). On the wire a card's `question` is what it asks
  with its `state`, its `opening` and the `answer` that stands; an open one that does not wait is `over`.
  `GET /api/needs` lists those that wait (`questions`).
- **One answer to one opening.** The answer is a message of the user to who asked, in the thread the card is in,
  its draft the card's id, and `CARD:2`, `CARD:3` from the second opening on. The same words again under the
  draft of the answer that stands are that message: the reply had been lost. Anything else is refused and says
  how the question stands. A question that is open again takes an answer under its new opening alone, so what a
  window cut off sends late never answers it. Codex's own is answered into the turn the agent is in
  ([delivery.md](delivery.md) section 5); one of `--ask` when the agent is free.
- **`--ask` is held to bounds**, Codex's own is not: one matter in one line of 1 to 200 characters, 2 to 8 different
  options or none (the rule a gate's options have), not the same title while it waits, and no new one while 8 of
  the agent's wait. One that opens again is never held back, so more than 8 can wait.
  Of Codex's own, each run of line ends and control characters in a title and an option becomes one space.
  Nobody settles Codex's own: it is answered, or over with its agent or its intent.
- **Who put a question of `--ask` or a gate before the user writes them no second message in its thread** while it
  waits, unless the user wrote there after its card: by the place in the channel, not by the clock. Everyone else
  does as ever. The refusal names a way its reader may go: to settle the question and ask again; to add a note to
  the gate; for a worker, which may add none to a gate (T10), to write to the teamlead there. A thread of another
  channel is refused as one that is not there, and nothing says what waits in it.
- **What is refused says which**, by its code and what it names:

  | `inputs.` | When | Names |
  |---|---|---|
  | `question_invalid` | `--ask` outside its bounds, in a thread or to somebody | – |
  | `question_open` | The same title waits already | `question` |
  | `questions_full` | 8 of the agent's wait | `questions`, all of them |
  | `waits_in_thread` | A second message to the user beside what waits | `question` or `gate` |
  | `question_answered` | An answer or a settling, and an answer stands | `question`, `message` (the answer) |
  | `question_settled` | An answer, and it is settled | `question` |
  | `question_opening` | An answer written for an earlier opening | `question` |
  | `question_over` | An answer or a settling of one that is over; `--ask` where nothing waits for the user | `question`, of a card |

  What is elsewhere, is no question, or is not there is `chat.root_elsewhere`, and the answer never says which.
- A card from before the table got its row by the schema's step: open, or answered by the message under its
  draft unless that came to nothing.

**A system message is a fixed sentence and carries no text an agent wrote** (the user,
2026-12-13, «a»). The rule keeps an agent's words from workriver's name. It has two
exceptions, each after a fixed attribution: **the user's own note, to a gate, a task or a
finding** (the manager's decision of 2026-12-14: the notice of a gate's answer adds it after the
result; the notices of an addition and of a decision on a finding do so after "The user added"
and what the user decided), **and the text of a schedule's run as stored, which the user wrote,
or was shown whole and accepted** ([runtime.md](runtime.md) 6.1). Whatever shows a run's
instruction shortened, its card too, keeps "put in force by the user" with it. Workriver chooses
the fixed sentence by a code in the record (a delivery's reason code, a kind of failure). What a
harness, a sidecar or a model wrote stays in the record's row, where the page reads it.
**The message of an approval says only that one waits**: the command or the question asked is
drawn by the page, on the card, from the approval's row, which the message names (`record_kind`, `record_id`). A reason code
workriver does not know gets the sentence without a reason. A notice identifies its agent
by id and the page draws the name. A sidecar's reason, a harness's start error and an
approval's summary stay in their rows.

**The notices of the rules** are fixed and quote nobody. `RULES` in them is "rules for
everyone", "rules for running the work" or "rules for the manager"; the number is the version's.

| When | To | The sentence |
|---|---|---|
| The user saves | The manager | ``The user changed this project's RULES: they are version 5 now. Run `workriver brief` to read them.`` But for the manager's own text, also: `The teamleads at work are told too.` If a suggestion for it was open, also: `Your suggestion was not answered and no longer stands.` |
| The user accepts | The manager | ``The user accepted your change: this project's RULES are version 5 now. Run `workriver brief` to read them.`` and the line on the teamleads as above |
| The user declines | The manager | `The user declined your change. This project's RULES stay as they were.` |
| The rules for everyone come in force, either way | The teamleads | ``The user changed this project's rules for everyone: they are version 5 now. Run `workriver brief` to read them. They hold for what you do from now on. Tell your workers at work, by a note on the task, to run it too. A blind worker does not see them: note what changes for its task.`` |
| The rules for running the work, either way | The teamleads | ``The user changed this project's rules for running the work: they are version 5 now. Run `workriver brief` to read them. They hold for what you do from now on. Your workers do not see them: note on a task what changes for it.`` |

They are written in the write that changes the rules, which fails when one of them does: `projects`
posts through its port `RulesPosts`, which `work` implements, for it knows the teamleads at work.
One suggestion of each text waits at a time, but each new one is a new row for the user. Finished
work is not done again because of a change: the user says so in the channel when it should be.

A change written before a delegation is in the brief the teamlead starts with; one after it is told,
also when the team has not started. A team that finished is told nothing: when its intent is opened
again, that notice says to run `workriver brief` first. Workers are told by their teamlead, who
knows which work a change touches and can stop a turn. Not by the service: its message would wait
for the end of the worker's turn, and a worker mostly does its task in one. The intent's ordinary
workers can read the notice there (R14), and so learn that the rules changed and their version,
never their text.

**A role that is closed is not written the system's "an agent stopped" notices of that
time** (the user, 2026-12-12, «a», after asking what the rule adds). The decision is of
those notices and of no other: that an agent of the role's stopped (its harness exited;
its process is gone). While the manager or teamlead that would receive one is closed (its
close accounted for), `tell_stopped` in `agents/consumer.rs` skips the notice where it
would be written.
Nothing is kept to send later. At its next start the role's brief lists each of its agents
with its present state, so it learns what is so and not what happened one notice at a
time. What the brief does not show is kept: the user's answer to a gate that the stopped agent was
not given ([task-panel.md](task-panel.md) 2.15) is told, without the stop. A message of the user or of an agent to a closed role still waits for it (decision
171). The test: a teamlead closed while thirty workers stop gets none of those notices,
and its brief shows all thirty stopped.

**The other notices of that row are not in the decision, and as built they are written to
a closed role and wait for it like any message**: an agent was closed, was ended by its
machine service's restart and is being started again, cannot be used now (quota), could
not start or is not started again; and so do an idle
reminder and the notice of the role's own delivery that did not get through. **Open, not
the user's word**: whether any of these is to be held back from a closed role too. The
brief's list of present states would cover "closed", "started again" and "out of quota"
as it covers "stopped"; it would not cover a delivery of the role's own that failed.

**A handoff is a message.** A task's, a line's and a team's rows hold only the id of the
message. The three commands write it themselves, in their own transaction, and store its
id: `task deliver --note`, `line close --handoff-file`, `team finish --handoff-file`. No
command takes the id of an existing message. The product checks that the text is not empty.

A teamlead's handoff is in its own intent's channel, written in one transaction with the
record; it prompts the manager.

## 8. What the backend does, and what it does not

**Does**: messages; threads; reading by channel and thread, in pages; the order number of a
message and the form it is given in; the user's read position; system messages.

**Does not, in this version, and keeps no place for:**

- more than one @ recipient in a message
- reactions
- editing, edit history, deleting
- direct messages
- a search box for the user (an agent's search: section 10)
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

The input box, the bubbles and the status line of the present
`conversations/` are material; a conversation's list is real rows, bounded to the pages
within a view's height of the view and one page more below them, asked for early, scrolled by shadcn's message scroller (**`@shadcn/react`
0.3.1** with upstream's unmerged correction, built from a fork, MIT; the user's decisions of
2026-12-13 and 2026-12-30; [page.md](page.md) sections 7.1 and 21.4); the
agent's output is windowed with **`react-virtuoso` 4.18.24** (MIT; approved; not the
commercial `@virtuoso.dev/message-list`; no chat component library);
N4 starts by measuring a 10,000-message channel; the @ picker is the existing `popover` and
picks one recipient. The owner appears once, as the default. The page hides messages
signed by workriver to an agent or role by default, preserving links and thread roots
([page.md](page.md) 7.1 and 8.1, the user, 2026-12-24). This is a display choice only.
The messages, their positions and their deliveries stay the same.

## 10. Searching by words

`workriver chat find` finds a message, or a gate, by words that stand in it, for a manager or a
teamlead whose memory was cut down and who needs what was decided, word for word. It ranks
nothing, sums up nothing and keeps nothing of its own: no index, no second copy of a text.

**Who** (permissions.md R29): a manager in its project, a teamlead in its intent, by role. Without
a place it searches all its caller reads; `--intent` is one intent's channel with its threads,
`--project` the project's own channel without its intents. Only rows of those places leave the
query, so no count, time or place to go on from tells of another.

**What is searched**

| | Default | `--by user` | `--all` |
|---|---|---|---|
| What the user and the agents post; questions of `--ask` with their titles and options | yes | the user's | yes |
| The notices that may hold the user's words | yes | yes | yes |
| A gate's title, text and options | yes | no | yes |
| Deliveries, findings, handoffs, notes, workriver's other notices, a schedule's runs | no | no | yes |

- **The notices that may hold the user's words** are workriver's, of six kinds of record:
  `gate_answered`, `finding_decided`, `finding_noted`, `task_noted`, `task_dropped`, `intent`. What
  the user writes with such an act stands in them unchanged. The kinds are a filter, no proof of who
  wrote: an agent's act can cause one. So each is shown as workriver's notice, "which may hold the
  user's words", and only the user's own post is shown as theirs.
- `--by agent:ID` is that author's alone: of the default's kinds, or with `--all` of every kind.
- A gate's words are in its task alone. It is matched at the message of its making, the root of its
  thread, and only if its intent and its root are that message's. An option picked is said to be an
  agent's words.
- **Two marks keep a post of the user's from being taken for an instruction**: it was asked back;
  or it answers a question, whose words and choices are the asking agent's. The post's draft names
  the question, also once that is open again.
- Ended and abandoned intents are searched like any other.

**What is never found**, also not with `--all`, and the command that shows it. So nothing found is no
proof that the user never decided it.

| | |
|---|---|
| To-dos, goals, briefs, the project's rules | `todo list`, `todo show`, `intent show`, `brief` |
| A note on a finding, and a decision of one changed, once its intent has ended; why a finding that was put off is dropped | `task show --full` |
| The note with an intent that is done, abandoned or replaced | `intent show` |
| What was answered to an approval | – |
| The names of files and what they hold | a hit says how many files it has, as in `chat read` |

**What matches.** One to five phrases of at most 100 characters; all must stand in the same message or
gate, none from a title into the text or from one option into another.

- Upper and lower case are the same. So are full and half width of Latin letters, digits and signs
  (`ＰＲ`, `pr`), not of kana.
- Between two characters of which one is Chinese, Japanese or Korean, blanks, the marks `* _ ~`, the
  backtick and one line end, with the `>` after it, are skipped, in any order. Between two others only
  the marks are, and a space in the phrase stands for a blank or a line end, with any more blanks and
  marks around it and at most one line end.
- What hides in a text or turns its order of reading is taken out of a gate's and a question's words
  before, as it is of a post when it is written.
- Nothing reaches over an empty line or from one cell of a table into the next. Simplified and
  traditional characters are not the same, nor are two words of one meaning.

Each phrase is a pattern of the crate `regex`, every character escaped, so its time is linear in the
text. Turned down: SQLite's trigram index, which finds no word of two characters, the usual length
in Chinese, and says no error; `instr` and `LIKE`, which miss a word with a mark or a line end in it.

**The answer**

- Newest first, 10 hits, `--limit` up to 50. One message is one hit: where its gate matches, the gate.
  Of a title or an option the answer holds the beginning; it is matched whole.
- A hit has its head as in `chat read` (a gate its id, time, title and how it was answered), the marks,
  the intent's title and the record's name, and one line of at most 120 characters around the
  first place of the first phrase. What others wrote is behind the prefix or in quotes.
- The end says how many were found and shown, how far back was read, what was left out, and with
  more to come `Older: the same command with --before ID`.
- `--since` and `--until` are a day or a minute in UTC, the last one whole, and go by the time written.

**How it reads**

- **One order for reading, showing and going on: the id.** It is the search's alone, for a project's
  rows have no common `pos`. `--before` is a bound on it: the last hit shown, if more were found; else
  the last message read, when the time was over. So every hit comes once.
- It reads for about 10 seconds, one message at least, then answers with what it has. Of a hit it keeps
  what is shown, never the text. A gate or a question that cannot be read is a fault, not a miss.
- **One search at a time** in the data service, the making of its patterns with it. The next waits up
  to 10 seconds, without a thread or a connection, then is told that another runs
  (`chat.find_busy`). The permit ends with the reading, not with the request.
- The phrases are in no log and no error.

**When an index pays**: when a usual search often ends before the beginning. On made-up messages and
a busy Mac the default took 5 to 11 ms over 36 hours of them, about 0.7 s over six months (725,000
messages, 1.5 GB), and the first search of all from the disk 8 to 13 s. Then, first a partial index of
the rows with the user's words, and after it pairs of characters as a sieve before the pattern.
