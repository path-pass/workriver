# next, revision 3.5: performance on a large data set

**Status: the numbers are the user's and are fixed.** The way of measuring is direction for
N4 (one machine) and N5 (across machines); what it needs of the tables is fixed now
(section 3). The main document is [README.md](README.md).

Two tiers, measured on the large data set, at p95:

- **Aim**: missing it does not block; it is recorded as "to improve".
- **Blocking**: missing it fails that segment's acceptance.

## 1. The large data set

The user's definition: about 500,000 messages in all (10 to 40 times today's conversation
volume); at least one channel over 10,000 messages; at least one task thread of several
hundred; dozens of intents under way at once; every other object at a year's volume.

Today's database gathered in about two weeks: 13,600 events, a hundred-odd units, five
hundred-odd messages, about 16 MB. A year is 26 times that.

| | The "year" set |
|---|---|
| Projects / machines | 6 / 4 |
| Intents | 1,500 |
| Lines | 3,500 |
| Tasks | 30,000 |
| Findings | 45,000 |
| **Messages** | **500,000** |
| Agents ever started | 12,000 |

Shapes built into it:

| Shape | Content |
|---|---|
| Long channels | One intent channel of 60,000 messages; five more over 10,000 |
| Long threads | One task thread of 800; twenty more over 300 |
| Long messages | 5% of messages are delivery notes or handoffs of 2 to 20 KB |
| Many at once | 60 intents under way on 4 machines, 200 live agent rows, 30 intents "needing you" |
| A large intent | 120 lines, 1,500 tasks, 4,000 findings |

A "small" set (today's two weeks) is the control: it tells "slow because of volume" from
"slow anyway".

## 2. What is measured, and the tiers

| # | Item | From → to | Aim | Blocking |
|---|---|---|---|---|
| 1 | A click, typing, @ completion, expand and collapse | The input event → the frame that shows it | 100 ms | 200 ms |
| 2 | Switching to an intent: its title, its task list and the last screen of its channel usable. **Also for the large intent** | Click → usable | 200 ms | 500 ms |
| 3 | Opening a channel (the long one) | Click → usable | 200 ms | 500 ms |
| 4 | Opening a task thread (the long one) | Click → usable | 200 ms | 500 ms |
| 5 | Opening a task's detail | Click → usable | 200 ms | 500 ms |
| 6 | My own message appears in the channel, marked "not delivered" | Send → drawn | 100 ms | 200 ms |
| 7 | "Not delivered" becomes "in progress" (handed), one machine | Send → the mark changes | 100 ms | 300 ms |
| 8 | The same, across machines | Send → the mark changes | round trip + 100 ms | round trip + 500 ms |
| 9 | Someone else's new message, written → shown, one machine | The writer's commit → drawn | 300 ms | 1 s |
| 10 | The same, across machines | The same | 500 ms | 1.5 s |
| 11 | Paging up one page of history (50 messages) | Trigger → drawn, the anchor holding | 300 ms | 1 s |
| 12 | Scrolling (a long channel, a long thread, the sidebar) | 10 s of scrolling | No dropped frame | Never under 30 frames a second over any 1 s window; no single frame over 100 ms |
| 13 | First open to usable (cold, signed in) | Navigation start → the sidebar and the current view usable | 2.5 s | 5 s |
| 14 | An agent's live output, produced → shown (one machine, and across) | The sidecar's write → drawn | 500 ms | 2 s |
| 15 | **Partial refresh**: a task's state changes → that node changes on the page | The commit → drawn | As 9 and 10 | As 9 and 10 |
| 16 | **The workflow graph's first layout** of the large intent; a placeholder shows until then | The data arrives → laid out | 1 s | 1.5 s |

- "Usable" means the expected elements are in the DOM with their content and take a click.
- **The mark in 7 and 8 changes when the delivery is `handed`** ([delivery.md](delivery.md)),
  not when the message is placed in the channel. The path measured is: arrival, `more`,
  the sidecar's `take`, the unit that writes `handed`. The scenario uses a scripted agent
  whose sidecar is bound and says free. The moments before it are reported too: drawn
  optimistically, placed in the channel, arrived (`waiting`). An agent in a turn is a
  separate scenario with no target: its message waits, and the page shows its place and
  how long.
- **"The next for this agent that fits" is one seek** on the partial index of `delivery`
  ([data.md](data.md) section 6.2), whatever the number waiting: asserted by query plan
  with 10,000 waiting for one agent.
- Item 15 also requires that only requests belonging to that view are made; the script
  counts them.
- **"Many things changing at once" has no number of its own.** It is a test condition: 60
  intents making 20 changes a second in all, for 60 seconds. Under it items 1, 2, 3 and 12
  are measured again against their own tiers.
- The sidebar has its own scripted checks: its request, what it draws, and its update when an
  intent starts or stops needing the user; timed under items 13 and 15.

## 3. What this requires — FIXED NOW where it touches tables

1. **Channels and threads are read in pages**, 50 at a time, by `pos`, on the key
   `(project_id, intent_id, thread_root, orderer, pos)` of the placed messages that are here
   (chat's derived `chat_placed`, data.md 6.3): an order row whose message has not come is
   not a row a page passes. A read and a mark-read carry the
   page machine number the page was loaded under; one with another number is refused. No call reads a whole channel.
2. **Only what is visible is rendered**: message lists, the sidebar, task lists are windowed
   ([chat.md](chat.md) section 9).
3. **"Needs you" and unread counts come from indexes, never from a scan.**
   - Unread is "messages whose recipient is the user, after the read position": the partial
     index `chat_placed(project_id, intent_id, thread_root, orderer, pos, message_id) WHERE
     at_human = 1` of the placed messages that are here (an order row whose message is not
     here is not in it, so not counted).
   - A waiting gate: `task(intent_id) WHERE kind = 'gate' AND state = 'waiting'`.
   - A pending approval: `approval(agent_id) WHERE state = 'pending'`.
   - The sidebar reads intents under way only:
     `intent(project_id, rank) WHERE state IN ('draft', 'delegated')`.
4. **A long message shows as a summary in a list**: its first 12 lines or 1,200 characters,
   with "expand". `read` returns only the beginning of a text over 4 KB and says it is long;
   `full` fetches the rest. A task's detail shows delivery notes and handoffs whole.
5. For the frequent queries the acceptance checks the index used, the rows returned, and
   the curve from the small set to the year set. The hard gates are the tiers of section 2.

## 4. The sync side (direction, N5)

| # | Item | How | Target |
|---|---|---|---|
| 17 | A new machine receives everything (whole contents of every stream of the year set) | An empty machine joins → in step. Loopback and a real remote | Measured and reported, no target yet. Meanwhile items 6 to 10 must hold their blocking tier on the page machine |
| 18 | Database and packet growth | After generating the year set and after packets are trimmed: file size, rows and bytes per table and index, the `packet` table before and after trimming | Measured and reported |
| 19 | A machine a day behind catches up | Reconnect → in step | Measured and reported |
| 20 | Write throughput | 200 messages a second on one machine for 60 s | Meanwhile items 6, 7 and 9 hold their blocking tier (the page half is measured in N4) |
| 21 | One connection for notices and data | A backlog and a whole content being sent while short messages are written | Items 8 and 10 hold their blocking tier |
| 22 | Publishing a close while sidecar notices arrive, including during whole-content replacement | The close's commit → the dispatch writes that close to the bound connection | Measured and reported |

## 5. How it is measured (direction; scripted and repeatable)

**Generating**: `workriver dev seed --profile small|year --seed N`, in development builds
only. It writes through the store's write function, so every row has its packet. The same
seed gives the same content. In N1 it makes one database with a valid project stream and
valid machine streams; bringing four machines in step with it is N5's.

**The page**: Playwright scripts under `frontend/web/perf/`, headless Chromium, a fixed
window, a fixed 60 Hz frame clock.

- One **trace id** follows an action through the write's commit, the output's append and
  the page's mark, so start and end belong to the same event. The start is the commit's own
  timestamp, not the moment the API call returned.
- The page marks (`performance.mark`, only with `?perf=1`) after the expected DOM is there;
  the script then asserts that DOM's content.
- Frames come from `requestAnimationFrame` intervals and long tasks.
- Across machines the two clocks' offset is estimated before and after each condition, as the
  sync probe did; the report gives the error bound and the link's round trip, taken as a
  light ping on the sync connection itself. A sample whose error bound exceeds its tier's
  margin is void.
- 50 valid samples an item, 3 warm-ups not counted, p95 the 48th.
- A cold first open is reset the same way each time (a new browser context, the daemon
  restarted, the OS file cache as left by a fixed warm-up read).
- Two cross-machine environments: two data directories on one machine through
  `ssh localhost` (repeatable; if no sshd answers, the batch is void, not passed), and a real
  remote (run by hand).

**The server**: each read call's time goes to the page performance log.

**Output**: one JSON and one Markdown table: p50 and p95 per item, both tiers, which tier was
met, the data set's real size, the environment. Attached to that segment's task.

**The present page performance log is kept as a mechanism and re-pointed.** Today the page
reports the first load's Resource Timing by route template, the service logs it, and
`workriver perf` summarizes (`server/http/page_load.rs`, `api/initial-requests.ts`,
`common/diagnostics/`). The route templates are replaced by the new read calls; reporting,
logging and summary stay; the interaction marks are added. No outside monitoring service.

## 6. Where each item is accepted

| Segment | Items |
|---|---|
| N1 | The generator; the write half of item 20; section 3's indexes and curves on the read calls |
| N4 (page, one machine) | 1–7, 9, 11–13, 15, 16; item 14 on one machine; the page half of item 20; "many things changing at once" |
| N5 (two machines) | 8, 10, 17–19, 21, 22; item 14 across machines; item 15 across machines |
| N6 | Everything once more, as the whole system's acceptance |

A segment re-runs the items of the paths it changed. A blocking tier missed fails the
segment. An aim missed is recorded as "to improve" with how far and in which layer (the
call, the transport, the drawing). A tier is not met by removing a feature or shrinking the
data set.

**Known ceilings for the N4/N5 performance pass.** Recheck both on real data.

- **N4, the unqueued tail of the merge queue.** Reading one page walks the requests of the
  intents it passes over (about 27,000 SQLite VM steps at 2,000 requests). An index on
  either synced table alone cannot say which requests have no merge row. If this becomes
  too costly, the store can run an owner's derive step inside an apply, and merges can then
  keep a local table of unqueued requests that the page can seek.
