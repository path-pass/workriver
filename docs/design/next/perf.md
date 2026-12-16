# next: performance on a large data set

**Whose numbers.** The user accepted the first numbers as aims and left the blocking tier to
the manager (2026-11-30: «数值可以 我希望你定两档 这个作为努力目标 达不成以后改善不强制阻塞
另一档作为阻塞目标»). The numbers the user fixed explicitly stay the user's: decision 41
(switching to a large intent 200 ms / 500 ms, the graph's first layout 1 s / 1.5 s with a
placeholder; items 2 and 16) and decision 148 (the page idle in WebKit at most 1 % of one
core, [page.md](page.md) section 21). The others are the manager's and can be adjusted. The
way of measuring is direction; what it needs
of the tables is fixed now (section 3). The main document is [README.md](README.md); the
architecture is [services.md](services.md).

**One machine and across machines.** "One machine" is an agent whose machine service runs
on the always-on machine, beside the data and page service. "Across machines" is an agent
on another machine, whose machine service reaches the data service through the API
(`/api/v1` through ssh, [services.md](services.md) 4.1).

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

The development seed copies the first machine's histories with the sender's page
reader and the output store's writer, leaving its first file unsent for the walk
on connection. Generating the copy uses the fixture's flush settings.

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
| 7 | "Not delivered" becomes "in progress" (begun), one machine | Send → the mark changes | 100 ms | 300 ms |
| 8 | The same, across machines | Send → the mark changes | round trip + 100 ms | round trip + 500 ms |
| 9 | Someone else's new message, written → shown, one machine | The writer's commit → drawn | 300 ms | 1 s |
| 10 | The same, across machines | The same | 500 ms | 1.5 s |
| 11 | Paging up one page of history (50 messages) | Trigger → drawn, the anchor holding | 300 ms | 1 s |
| 12 | Scrolling (a long channel, a long thread, the sidebar) | 10 s of scrolling | No dropped frame | Never under 30 frames a second over any 1 s window; no single frame over 100 ms |
| 13 | First open to usable (cold, signed in) | Navigation start → the sidebar and the current view usable | 2.5 s | 5 s |
| 14 | An agent's live output, produced → shown (one machine, and across) | The sidecar's write → copied and committed → drawn | 500 ms | 2 s |
| 15 | **Partial refresh**: a task's state changes → that node changes on the page | The commit → drawn | As 9 and 10 | As 9 and 10 |
| 16 | **The workflow graph's first layout** of the large intent; a placeholder shows until then | The data arrives → laid out | 1 s | 1.5 s |

- "Usable" means the expected elements are in the DOM with their content and take a click.
- With the lists measuring their first row at the requested position, item 2 on `year` in WebKit takes about 500–530 ms p95 against the 500 ms limit. The user accepted this on 2026-12-10 pending the performance unit's investigation.
- **The mark in 7 and 8 changes when the delivery is `begun`** ([delivery.md](delivery.md)),
  not when the message is written. The path measured is: the unit that writes the message
  and its delivery, `give`, the sidecar's durable "begun", its `entry`, the unit that
  records it; across machines, `give` and `entry` travel the machine service's WebSocket.
  The scenario uses a scripted agent whose sidecar is bound and free. The moments before
  it are reported too: drawn optimistically, written (`waiting`). An agent in a turn is a
  separate scenario with no target: its message waits, and the page shows its place and
  how long.
- **A waiting message's place among its agent's** is read on the index of `delivery`
  ([data.md](data.md) section 6.1), whatever the number waiting: asserted by query plan
  with 10,000 waiting for one agent.
- Item 15's script counts the requests each change makes and reports them: a notice
  carries only the kind of what changed, and every open view of that kind reads again
  ([services.md](services.md) 4.3).
- **"Many things changing at once" has no number of its own.** It is a test condition: 60
  intents making 20 changes a second in all, for 60 seconds. Under it items 1, 2, 3 and 12
  are measured again against their own tiers.
- The sidebar has its own scripted checks: its request, what it draws, and its update when an
  intent starts or stops needing the user; timed under items 13 and 15.

## 3. What this requires — FIXED NOW where it touches tables

1. **Channels and threads are read in pages**, 50 at a time, by `pos`, on an index of
   `(project_id, intent_id, thread_root, pos)`; `pos` is given when a message is written
   ([services.md](services.md) 4.3). No call reads a whole channel. Every other list is
   returned whole.
2. **Only what is visible is rendered**: the sidebar, task lists and the agent's output are
   windowed ([chat.md](chat.md) section 9); a conversation's list holds the pages within a
   view's height of the view, as real rows ([page.md](page.md) section 7.1).
3. **"Needs you" and unread counts come from indexes, never from a scan.**
   - Unread is "messages whose recipient is the user, after the read position": a partial
     index of the messages by `(project_id, intent_id, thread_root, pos) WHERE
     recipient = 'human'` ([chat.md](chat.md) section 3.3).
   - A waiting gate: `task(updated_at, id) WHERE kind = 'gate' AND state = 'waiting'`, read
     whole, oldest first, with no sort ([data.md](data.md) 6.1).
   - A pending approval: `approval(agent_id) WHERE state = 'pending'`.
   - The sidebar reads intents under way only:
     `intent(project_id, rank) WHERE state IN ('draft', 'delegated')`.
   - The two machine kinds of "needs you" (a machine cut off, a sign-in expired) come from
     bounded tables, `machine`, `machine_harness` and `agent`, read whole
     ([services.md](services.md) U8), with no index.
4. **A long message shows as a summary in a list**: its first 12 lines or 1,200 characters,
   with "expand". `read` returns only the beginning of a text over 4 KB and says it is long;
   `full` fetches the rest. A task's detail shows delivery notes and handoffs whole.
5. For the frequent queries the acceptance checks the index used, the rows returned, and
   the curve from the small set to the year set. The hard gates are the tiers of section 2.

## 4. The data service and across machines (direction)

Items 19, 21 and 22 are measured across the API: a machine service on another machine,
through ssh ([services.md](services.md) 4.1).

| # | Item | How | Target |
|---|---|---|---|
| 18 | Database growth | After generating the year set: each of the two files' size (the main data, the agents' output), rows and bytes per table and index | Measured and reported |
| 19 | A machine cut off for a day comes back | Reconnect → its kept commands applied, its notices and its output stored up to its machine's last row | Measured and reported |
| 20 | Write throughput | 200 messages a second on one machine for 60 s | Meanwhile items 6, 7 and 9 hold their blocking tier (the page half is measured in N4) |
| 21 | Output behind everything else | A day's output held back on a machine, then connected while short messages, a command and a close are given | Items 8 and 10 hold their blocking tier; how far the output falls behind is reported |
| 22 | A close across the API | The close's commit → the machine service writes it to the sidecar's connection | Measured and reported |

## 5. How it is measured (direction; scripted and repeatable)

**Generating**: `workriver dev seed --profile small|year --seed N`, in development builds
only. It writes through the owners' functions into the data service's two files. The same
seed gives the same content.

**Catching up after a disconnect**. The manager chose a made-up day of
continuous output, not a measured average. Neither set in section 1 says how
many rows one agent writes per day. Use the development sample's 400 ms
spacing for 24 hours, one delta in eight and one large message just before
the last row. That makes 216,000 rows, 27,000 deltas and 31,842,177 bytes of
JSON bodies per agent (128 bytes each except one of 4 MiB plus one byte).

Run `bash crates/workriver/tests/output-day.sh` with the locked crates cached.
It measures one machine with one agent and then with twenty at once, in
release mode with the output writer's usual flush settings checked. On the
same boot clock, time from the machine sending its opening on reconnection
to the output writer returning from the commit of the preselected agent's
marked last row. Count ordinary pages, pieces, commits and body bytes across
all agents up to and including that commit. Each piece takes a commit of
its own. Check the agents' order in every round and give the times of the
first and last to finish too. Report the numbers without a pass mark.
The user wants to see both machines' results before the page changes.

**The page**: Playwright scripts under `frontend/web/perf/`, headless Chromium, a fixed
window, a fixed 60 Hz frame clock.

- One **trace id** follows an action through the write's commit, the output's append and
  the page's mark, so start and end belong to the same event. The start is the commit's own
  timestamp, not the moment the API call returned.
- The page marks (`performance.mark`, only with `?perf=1`) after the expected DOM is there;
  the script then asserts that DOM's content.
- Frames come from `requestAnimationFrame` intervals and long tasks.
- Across machines the two clocks' offset is estimated before and after each condition; the
  report gives the error bound and the round trip, taken as a ping on the machine
  service's WebSocket itself. A sample whose error bound exceeds its tier's margin is
  void.
- 50 valid samples an item, 3 warm-ups not counted, p95 the 48th.
- A cold first open is reset the same way each time (a new browser context, the data and
  page service restarted, the OS file cache as left by a fixed warm-up read).
- Two cross-machine environments: a second machine service on the same computer, with its
  own data directory, reaching the data service through `ssh localhost` (repeatable; if no
  sshd answers, the batch is void, not passed), and a real remote (run by hand).
- **The page's items once more with the application on another computer**: the page's
  scripts through an ssh forward of the page service's port, against a real remote and on
  one computer with a fixed added delay; per item, with the count of requests.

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
| Across machines ([services.md](services.md) 11.3, steps 5 to 8) | 8, 10, 18, 19, 21, 22; items 14 and 15 across machines; the page's items with the application on another computer |
| N6 | Everything once more, as the whole system's acceptance |

A segment re-runs the items of the paths it changed. A blocking tier missed fails the
segment. An aim missed is recorded as "to improve" with how far and in which layer (the
call, the transport, the drawing). A tier is not met by removing a feature or shrinking the
data set.
