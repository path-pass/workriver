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
| 9a | Approval during replay on one computer (5.1) | First visible card → accept usable on that card with its request and any change | Report each wait and the median | No limit set |
| 10 | Item 9 across machines | The same as 9 | 500 ms | 1.5 s |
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
   - An open question: `question(agent_id, id) WHERE state = 'open'`. Those of closed agents and ended
     intents stay in it, and are left out when it is read ([chat.md](chat.md) section 7).
   - The sidebar reads intents under way only:
     `intent(project_id, rank) WHERE state IN ('draft', 'delegated')`.
   - The two machine kinds of "needs you" (a machine cut off, a sign-in expired) come from
     bounded tables, `machine`, `machine_harness` and `agent`, read whole
     ([services.md](services.md) U8), with no index.
4. **A long message shows as a summary in a list**: its first 12 lines or 1,200 characters,
   with "expand". `read` returns only the beginning of a text over 4 KB and says it is long;
   `full` fetches the rest. A task's detail shows handoffs whole. Show a delivery note
   inline up to 1,200 characters and 12 lines. A longer note opens from its output
   link (the user, 2026-12-28, [page.md](page.md) 5.1a).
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
| 21 | Traffic during replay | A day's output held back on a machine, then connected while short messages, a command and a close are given | Items 8 and 10 hold their blocking tier; how far the output falls behind is reported |
| 22 | A close across the API | The close's commit → the machine service writes it to the sidecar's connection | Measured and reported |

**Item 20, manager's decision, 2026-12-17.** The manager corrected the
earlier wording. The writer keeps up when all 12,000 posts start in the
minute and are written, each 20-second third sends 4,000 posts give or
take one, and the median outstanding count over the last third is at most
one above that over the first. At the end of each second the outstanding
count is cumulative sends minus cumulative commits. Report the last
post's start-to-commit time, the waits by third and the holds as
measurements.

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
same boot clock, time from `connected` on reconnection (tests/link/day.rs)
to the output writer returning from the commit of the preselected agent's
marked last row. Count ordinary pages, pieces, commits and body bytes across
all agents up to and including that commit. Each piece takes a commit of
its own. Check the agents' order in every round and give the times of the
first and last to finish too. Report the numbers without a pass mark.
Measure the approval wait on screen separately. The time to drain a
file alone cannot tell when the card becomes usable.

**Output, approval and messages on one computer.** The manager chose to
run the page on the Mac in both of the repository's Playwright browsers.
Use `frontend/web/perf/copy.perf.ts` with the release development binary
and a fresh seed for each condition. The measuring directory enables the
development callbacks. Leave the service's flush settings on. A frame
counts when the item is visible at its point on screen.

- For 14, pair a unique reply with its source file, sequence and body in
  the copy and its displayed block. Mark the successful sidecar commit,
  the output writer's commit and the first frame. Hold the send once to
  check the added time. Time the same frame from the previous reply's
  actual commit too. The body check must reject that pairing.
- For a tool approval and separately a file change, start a request behind
  zero, one or twenty agents' histories. Restart after the test writer has
  appended the histories. The manager requires a full backlog when the
  card commits. Hold the first send of any of these histories, post the
  request, see the commit of its card and release the sender. Record the
  time from reconnect to that commit each round. Count this agent's page
  commits after it and before the page with the request, the agents that
  actually sent pages, and the rows and bytes ahead. Match the pending
  card and its request. Measure from the first visible card until the
  button with option id `accept` can be hit and the material needed to
  answer has arrived. A missing card,
  a stopped output or an incomplete copy invalidates the run.
- For 6 and 7, time the send key (⌘↵ or Ctrl+Enter; Enter alone until
  2026-12-31) to the visible message and to the actual in-progress
  state. For 9 start at the main file's commit of the other session's message.
  Run with no backlog, during verified progress of a backlog, and during 20.
  Run one API minute at 200/s. Measure the page at 200/s and separately
  at 100/s. Count the distinct messages in the main file, commits within
  the minute and samples completed in it. In each browser repeat whole
  minutes on fresh data as needed. For each item take its first 50
  completed samples. Hold the simulated turn through both observations,
  then stop that turn. A finished turn cannot stand in for seeing it work.
- The manager chose five rounds per browser and card kind for a round
  taking over a minute (twenty histories). List each value. Give no p95
  for those or for fewer than 50 samples in the minute. For 12 record the
  old top row's displacement after allowing for the actual scroll and
  count older pages. Write the figures first. A missed blocking tier fails
  the script, including for the extended scroll. Fewer than 50 samples
  for 6, 7, 9, 12 or 14 fails as unmeasured.

**The user's decisions on these figures (2026-12-17).** Each was asked
with the figures below and answered in the manager's terminal.

- The wait for an approval behind a backlog (0.25 s with none, about 4 s
  with one agent a day behind, 58 to 84 s with twenty): no rule that
  sends first for an agent with an open approval («可以»). While the
  data service is away an agent that needs an approval stops there, so
  only an agent that met none all day gathers such a backlog.
- Item 7's misses of the 300 ms blocking tier under load (314 ms beside
  a catch-up, 302 ms at 100 messages a second, 505 and 887 ms at 200):
  accepted as they stand («第二件接受现状»); this segment is accepted
  with them. The improvement, a notice that names the conversation that
  changed, is a later item of its own and not scheduled.
- Item 20: nothing changes («可以 保持现状»). 200 messages a second is
  this machine's edge with a forced flush for each message; every run
  wrote all 12,000 and none was lost. The tier, the flush settings and
  one flush per message stay.
- The reconnect with many instance directories (17 s at 12,000, one
  position query for each, ended agents included) was changed before
  the commands across a cut («可以»). The machine now
  compares heads in batches and skips ended agents stored to their end.
  Across machines each query is a round trip through ssh.

**One Mac, one disk.** These are headless page measurements with the
development harness, without a real model or another machine. In the
calibration the hold added 1,150 ms in Chromium and 1,160 ms in WebKit
for measured holds of 1,144 and 1,143 ms. Both rejected the previous
reply's mark. The earlier check only incremented the sequence number.

The earlier method let histories drain before posting and counted even
pages sent before the card existed. It could understate the wait on
both the page and the Linux HTTP run. The two Mac runs were separate,
so the difference also includes variation in copy speed. Each simulated
day had 216,000 rows. With sending held, 434 page commits of the asking
agent preceded its request after the card committed. All twenty agents
sent pages in every twenty-agent round. Figures for one agent are median
and p95. For twenty, the five values in each column are in run order.

| Browser and card | Agents | Earlier method (s) | Held until commit (s) | Reconnect to card (ms) |
|---|---|---|---|---|
| Chromium tool | 1 | 2.816 / 3.748 | 3.415 / 3.633 | 1122 / 1152 |
| Chromium file | 1 | 2.628 / 3.647 | 3.018 / 4.030 | 1113 / 1140 |
| WebKit tool | 1 | 2.648 / 3.738 | 3.679 / 3.697 | 1144 / 1166 |
| WebKit file | 1 | 2.814 / 3.243 | 3.647 / 3.850 | 1147 / 1172 |
| Chromium tool | 20 | 71.230, 72.396, 76.813, 77.898, 74.165 | 63.513, 70.579, 63.146, 68.061, 63.126 | 1137, 1103, 1118, 1881, 1105 |
| Chromium file | 20 | 73.314, 73.796, 73.605, 75.259, 75.564 | 70.579, 62.533, 63.375, 63.030, 62.409 | 1259, 1116, 1108, 1105, 1100 |
| WebKit tool | 20 | 74.968, 74.179, 75.461, 71.598, 75.681 | 74.724, 72.487, 58.360, 68.972, 81.981 | 1231, 1089, 1118, 1155, 1114 |
| WebKit file | 20 | 74.215, 72.342, 73.757, 73.607, 77.011 | 68.972, 80.108, 83.719, 72.171, 63.096 | 1177, 1142, 1149, 1129, 1133 |

With twenty histories the button was usable 10 to 225 ms after the
request reached the output store. With no history the original median
and p95 in seconds were 0.201 / 0.217 for both Chromium cards, 0.247 /
0.250 for WebKit tool and 0.212 / 0.217 for WebKit file.

| Condition | Chromium p95 in ms | WebKit p95 in ms |
|---|---|---|
| Small, items 6 / 7 / 9 | 14 / 98 / 209 | 8 / 107 / 210 |
| Small, six histories of 90,000 rows each in progress, 6 / 7 / 9 | 13 / 260 / 210 | 18 / **314** / 208 |
| 14, small / year | 248 / 267 | 252 / 271 |

WebKit missed item 7's 300 ms limit during catch-up. At the 48th
sample in order the message committed 77 ms after Enter, appeared as
written at 110 ms and showed progress at 314 ms. The user accepted it as it stands (2026-12-17, below).

The year had 504,132 messages and a longest channel of 61,844.
Its longest local file had
only 112 rows. For item 12 the test writer added 3,000 messages in a
separate seed. All 50 ten-second scrolls per browser at 120 pixels a
frame read an older page and kept the old top row within one pixel.

**Item 20.** The manager chose writes without deliveries. Each is a
separate `POST /api/chat/post` with a unique short text, no addressee,
draft or attachments. A user would address the channel owner by default.
Use the other teamlead of the small seed, on its held turn, in its own
intent channel. Check the author, absent recipient and absence of a
delivery for every post. Use 32 keep-alive sockets, one start every 5 ms,
no retries. Count starts, requests handed to the OS, answers and commits
per second. Drain all requests and verify distinct messages in the main
file. The load's share is the sum of its holds on commits within the
minute divided by 60 seconds. Other writes also use the writer.

| API, 200/s | Commits in each 20 s | Last commit (ms) | Load share | Median wait / hold / COMMIT (ms) | Hold p95 (ms) |
|---|---|---|---|---|---|
| Mac | 4,000 / 4,000 / 3,999 | 60,001 | 72.58% | 0 / 3.5 / 3.4 | 4.4 |
| Linux | 3,999 / 4,000 / 4,000 | 60,003 | 71.12% | 0 / 3.5 / 3.0 | 4.1 |

Both API runs met the write rule. Each started and wrote all 12,000
posts and sent 4,000 per third. The median outstanding count had zero
growth on both machines. Outstanding at the first and last
boundaries went from zero to one on the Mac and stayed at one on Linux.
The original script failed both because only 11,999 committed within
the minute. Neither log recorded the last actual start or waits by third.

| Mac page, 200/s | Minutes | Samples per item by minute | 6 / 7 / 9 p95 (ms) |
|---|---|---|---|
| Chromium | 1 | 50 | 15 / **505** / 192 |
| WebKit | 2 | 43 + 7 | 16 / **887** / 183 |

Both missed item 7's blocking tier. The user accepted it as it stands (2026-12-17, below).
In the 48th sample in sorted order, Chromium committed at 12 ms
and showed “written” at 73 ms after Enter.
WebKit committed at 45 ms and showed “written” at 253 ms. No stage
timings were taken at 200 writes per second.

| Page minute | Commits in each 20 s | Median waits (ms) | Last start to final commit (ms) | Hold p95 (ms) | Load share |
|---|---|---|---|---|---|
| Chromium | 3,997 / 4,001 / 4,000 | 5.1 / 4.2 / 3.1 | 10 | 5.9 | 83.54% |
| WebKit 1 | 3,998 / 3,999 / 3,991 | 6.3 / 7.1 / 15.4 | 54 | 6.0 | 87.27% |
| WebKit 2 | 3,999 / 4,000 / 4,000 | 7.4 / 1.1 / 1.0 | 14 | 5.9 | 83.55% |

Each minute sent 4,000 per third, started the last post at 59,995 ms
and wrote 12,000. The median outstanding count fell by 1.5 in Chromium
and by two in the second WebKit minute. Both met the write rule. In
the first WebKit minute the median rose from three to six, missing the
rule. At the first and last boundaries Chromium had three and two
outstanding, and the second WebKit minute had one at both. In the first
WebKit minute the three boundaries had two, three and twelve. The old
logs give the last start and the final commit, which may belong to
different posts.

| Separate 100/s comparison | 60 s windows | Load commits in time | Load share of writer | 6 / 7 / 9 p95 in ms |
|---|---|---|---|---|
| Chromium | 1 | 6,000 | 38.42% | 15 / 297 / 208 |
| WebKit | 1 | 6,000 | 38.65% | 17 / **302** / 210 |

WebKit missed item 7. Its 48th sample committed at 10 ms, appeared as
written at 100 ms and showed progress at 302 ms. The user accepted it as it stands (2026-12-17, below).

The page reads a view at most once every 200 ms (`READ_EVERY_MS` in
`frontend/web/src/next/api/live.ts`). Notices carry only record kinds,
so unrelated message writes keep the channel reader on that interval.
At 100 writes per second without deliveries, the median “begun” committed
at 83–93 ms and appeared on screen about 200 ms later. The read's own
duration was not split out.

**Earlier load, one manager receiving faster than it can take messages.**
These runs include a delivery per post in the project channel. They are
kept separately from item 20. Two unrestricted Chromium runs (open-file
limits 1,024 and 8,192) committed 11,081 and 11,071 within the minute,
with 249 and 271 timeouts. With 32 sockets all 12,000 eventually committed.

| Earlier 200/s load | In 60 s | Last commit in s | Samples of 6 / 7 / 9 |
|---|---|---|---|
| Chromium | 11,194 | 65.047 | 2 / 1 / 1 |
| WebKit | 10,986 | 66.788 | 1 / 1 / 1 |
| Mac API diagnostic | 11,980 | 60.103 | — |
| Mac API with both main forced flushes off | 12,000 | 59.997 | — |
| Linux API | 10,437 | 71.363 | — |

With one delivery per post to one agent, the page runs committed about
185 posts per second (Chromium 186.6, WebKit 183.1). The Mac API alone
committed 199.7 per second with the writer about 92.9% busy (reported
load share 92.85%). Linux averaged 174 per second.

The Mac API diagnostic had a median hold of about 4 ms across all ten
groups of 1,200. Median COMMIT was 3.9 ms overall, 0.1 ms in the single
control with both forced flush settings read back off and synchronous
still FULL. No product setting changed. At queue positions within 50 of
100 / 1,000 / 10,000, median time from commit to reply was 1 / 2 / 7 ms.
Each waiting receipt constructs the agent's line from its unfinished
deliveries. After all replies 182 had taken effect and 11,818 waited.
Linux committed 199.05 / 177.95 / 144.85 per second in successive thirds.
Its median hold / COMMIT were 4.8 / 4.0 ms. Its log lacks individual
write times. The reason for the fall on Linux is unknown.

At 100/s the first trials missed the working frame before the simulated
turn ended. With held turns, five windows per browser gave p95 for
6 / 7 / 9 of 17 / 3,761 / 197 ms in Chromium and 16 / 4,443 / 207 ms in
WebKit. The measured post addresses a free teamlead in another channel.
One further Chromium window traced ten completed samples. Median times
from send in ms follow. The consumer handles both outgoing deliveries
and incoming statements. The longest delay in this trace came after the
sidecar had begun and before the main file recorded that fact.

| Created by the load | Consumer takes delivery | Sidecar begins | Main file records begun | Page shows progress |
|---|---|---|---|---|
| 100 deliveries/s, Chromium | 655.5 | 656.5 | 2,824 | 2,946.5 |
| 100 writes/s without deliveries, Chromium | 31 | 34 | 82.5 | 280.5 |
| 100 writes/s without deliveries, WebKit | 69 | 72 | 93 | 278 |

**Linux, one computer, HTTP only.** This run used the rig without a browser. Use
`bash crates/workriver/tests/output-cost.sh` with one case at a time.
With `ACCEPT_PAGE=1`, `prepare` builds the page and binaries. Node runs
the HTTP cases without starting a browser. For 14 (`output small` and
`output year`) end at the ordinary output page containing that reply.
For `approval N tool` or `approval N file` start at the card's commit and
end when the service returns the whole request including the file change
where needed. These include the local read and are reported apart from
paint. `traffic` measures the main writes of 20. `overlap` sends a short
message and closes a second agent during catch-up, timing the close from
commit to the write on the sidecar connection.

`memory` compares twenty files empty, an hour behind and a day behind,
with a further marked row on the last file. The writer is a separate
process. Record each service's resident size and high-water mark, longest
wait for and hold of the output writer and time to the last commit.
`directories` measures two successive reconnects at 20, 1,000 and
12,000 directories. The last agent by id is a tracked child. It writes one
new row while offline each time. The others have either empty files without
launch records (the original sample) or recorded launches with one row
already copied per file. Begin with no local marks. Count position
requests, items, page requests and source opens through an empty queue.
Time the first commit from confirmation of M1, and M1 separately from
the start of the successful attempt. Report times without a pass limit.
Run `output year` once for both disk and HTTP. The shell makes the
sample before Playwright starts and owns its lifetime. The disk check
finishes the first history left for the walk, checks every local file's
position and reports both databases, WALs, table and index sizes and the
share of delta bodies. The HTTP run opens that same directory. Use
`disk` alone only for a disk-only run. The earlier Linux run spent
16 min 27 s on disk including setup. A second setup hit the 15-minute
hook limit before any HTTP sample. The small sample gave 202 ms p95.
The combined command checked 405 files on each machine. The Linux
rerun generated the year in 908.56 s. Its 50 HTTP reads took 202 ms
at the median and 203 ms at p95. For item 14 the sidecar reports a new
head 200 ms after a commit (`HEAD` in `crates/workriver-sidecar/src/core/mod.rs`),
which accounts for the 196–200 ms from write to copy in each Linux sample.
On the Mac the p95 was 215 ms.

On the Linux rerun the card committed before the sender resumed. In
each round the requesting agent had 434 pages ahead of the request.
All twenty sent pages in the twenty-agent rounds. These times end at
the complete HTTP read.

| Card | Agents | Samples | Median / p95 or five rounds in order (s) |
|---|---|---|---|
| Tool | 1 | 50 | 3.477 / 3.621 |
| File | 1 | 50 | 3.488 / 3.672 |
| Tool | 20 | 5 | 72.255, 72.492, 72.228, 72.109, 72.221 |
| File | 20 | 5 | 75.517, 75.073, 72.625, 72.947, 72.522 |

Before the change, on Linux at 20 / 1,000 / 12,000 directories, the last
file's live row committed 33 / 1,397 / 17,052 ms after reconnect, one
position query per directory. `pairs` repeats the output commits
of machines.md 11. None of these estimates the cost of a remote link.

**Reconnects on one Mac after the change.** Both passes include a
working child. The other files are empty without launches, or belong
to ended agents with their rows already copied. The first pass starts
without marks. Requests count comparisons only. Each pass also sends
one page. Opens count source files through the end of the walk. The
live row is timed from the end of M1. Each pair gives the first and
second reconnect, in that order.

| Other files | Directories | Requests | Opens | Live row (ms) | M1 (ms) |
|---|---:|---:|---:|---:|---:|
| Empty | 20 | 1 / 1 | 2 / 2 | 8.060 / 7.627 | 1.807 / 1.761 |
| Empty | 1,000 | 1 / 1 | 2 / 2 | 7.412 / 7.262 | 2.721 / 2.839 |
| Empty | 12,000 | 1 / 1 | 2 / 2 | 7.002 / 5.923 | 2.718 / 1.011 |
| Ended | 20 | 2 / 1 | 21 / 2 | 8.437 / 7.503 | 3.859 / 2.217 |
| Ended | 1,000 | 3 / 1 | 1,001 / 2 | 9.033 / 9.333 | 26.623 / 22.005 |
| Ended | 12,000 | 25 / 1 | 12,001 / 2 | 18.269 / 12.346 | 134.115 / 130.970 |

These measurements used the first version of the change, and `cost.rs`
checks that the later final read after a file's last page adds no open
in these samples.

**The same two reconnects on Linux** (a throwaway EC2 machine, 2026-12-17, the same
samples and columns as above). Before the change (the measurement alone, 36306e3d):

| Other files | Directories | Requests | Opens | Live row (ms) | M1 (ms) |
|---|---:|---:|---:|---:|---:|
| Empty | 20 | 20 / 20 | 40 / 40 | 32.347 / 30.734 | 1.337 / 1.223 |
| Empty | 1,000 | 1,000 / 1,000 | 2,000 / 2,000 | 1,410.133 / 1,381.108 | 1.442 / 1.208 |
| Empty | 12,000 | 12,000 / 12,000 | 24,000 / 24,000 | 17,003.074 / 16,486.735 | 1.440 / 1.375 |
| Ended | 20 | 20 / 20 | 40 / 40 | 33.805 / 30.564 | 1.836 / 1.594 |
| Ended | 1,000 | 1,000 / 1,000 | 2,000 / 2,000 | 1,393.732 / 1,380.626 | 24.196 / 23.218 |
| Ended | 12,000 | 12,000 / 12,000 | 24,000 / 24,000 | 17,126.071 / 16,551.593 | 272.958 / 269.990 |

After it (the change as merged, d2f3a9b7):

| Other files | Directories | Requests | Opens | Live row (ms) | M1 (ms) |
|---|---:|---:|---:|---:|---:|
| Empty | 20 | 1 / 1 | 2 / 2 | 4.360 / 4.267 | 1.357 / 1.253 |
| Empty | 1,000 | 1 / 1 | 2 / 2 | 5.807 / 6.446 | 1.433 / 1.219 |
| Empty | 12,000 | 1 / 1 | 2 / 2 | 5.585 / 5.849 | 1.421 / 1.205 |
| Ended | 20 | 2 / 1 | 21 / 2 | 4.016 / 3.767 | 1.868 / 1.728 |
| Ended | 1,000 | 3 / 1 | 1,001 / 2 | 7.352 / 7.479 | 24.386 / 23.424 |
| Ended | 12,000 | 25 / 1 | 12,001 / 2 | 22.538 / 17.827 | 276.869 / 270.956 |

**The page**: Playwright scripts under `frontend/web/perf/`, headless Chromium
and WebKit, a fixed window and the observed animation frame clock.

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
- For items with a p95, 50 valid samples, 3 warm-ups excluded, p95 the 48th.
  Item 9a has three rounds per group (5.1).
- A cold first open is reset the same way each time (a new browser context, the data and
  page service restarted, the OS file cache as left by a fixed warm-up read).
- Two cross-machine environments: a second machine service on the same computer, with its
  own data directory, reaching the data service through `ssh localhost` (repeatable; if no
  sshd answers, the batch is void, not passed), and a real remote (run by hand).
- **The page's items once more with the application on another computer**: the page's
  scripts through an ssh forward of the page service's port, against a real remote and on
  one computer with a fixed added delay; per item, with the count of requests.

**The server**: a call is timed by the script that makes it or from the browser's Resource
Timing. The service keeps no log of its calls' times.

**Output**: one JSON and one Markdown table: p50 and p95 per item, both tiers, which tier was
met, the data set's real size, the environment. Attached to that segment's task.

**The page reports nothing of its speed.** What it has is the interaction marks above, set
only with `?perf=1` (`src/next/app/perf.ts`) and read by the scripts. The plan was to keep the old
page's log of its first load (its report to the service, the service's log and the command
`workriver perf`) for the new calls. It was not carried over: the service's half went with the
old binary, the page's with the old page. No outside monitoring service.

### 5.1 Approval during replay

**Item 9a, one computer.** The step's plan proposed showing the user
the measured card waits before switching the agent entry. See
[machines.md section 3.3](machines.md#33-how-the-machine-is-known-and-the-two-checks-c2)
for the user's decisions and [services.md section 8.1](services.md#81-its-path-u4-u5)
for how commands and output take turns.
The pre-switch measurement used the machine entry
in the process test. Both builds now use it. The two services, development
hosts, fake harnesses and headless Chromium run together with a fresh
small seed each round. Run [the offline jobs](accept-ec2.md#102-approval-and-replay-jobs)
from the checkout root. No model is involved.

- Measure a tool and a file change separately. With zero agents behind,
  wait for the requesting agent's head to be copied before posting.
  Output and mixed at zero repeat this control. With one or twenty,
  give each source the day in section 5. Include the requesting teamlead
  and other live starts. Retired files already copied need no scan.
- Output has no prepared commands. Mixed adds 1,440 per writer (28,800
  for twenty), with a different teamlead and its workers writing to a
  separate intent in the mix of 5.2. Refusal deliveries add output.
  Continuous adds one producer of undirected messages, as fast as
  acknowledged from release, 1,440 more for zero or one and 28,800 for
  twenty. Count direct answers as gaps and record whether accept worked by
  its last receipt. Check the work, refusals, deliveries, every saved
  answer and output independently.
- Hold the walk until the card commits so the whole backlog precedes the
  request. Without a backlog use card commit as release. A card partway
  through replay may wait less. The opening-send and connected intervals
  include the test's own hold for page load, posting and card commit with
  a backlog. The product has no such hold. Record binding and receipt of
  `opened` separately. Count output pages and pieces at commit.
- In `requestAnimationFrame` use `Date.now()` in ms. Start at the first
  frame whose centre hit test finds the card. End when accept on **that
  card** is enabled and hittable, with the matching request and, for a
  file, its change available. Match the message, pending request, start,
  copied row and HTTP answer. A zero requires both observations at the
  same timestamp. Report the delay from first viewport intersection to
  centre hit and the mean frame interval and rate per round. At 60 Hz
  resolution is about 16.7 ms, coarser across missed frames.
- Calibrate commit to paint with a held reply and a wrong pairing.
  For each kind hold two fresh cards. Release one at first paint and
  check accept. Decline the other while accept is disabled. Check the
  recorded decline, its effect and the request still absent from the
  copy. Save `decline.json` before release. No extra prompt unblocks a
  card. Exclude calibration and smoke from the three fresh rounds per
  group. A disappearance, interrupted run, missing or mismatched sample,
  failed exchange or retry invalidates the group. Never infer readiness
  from replay finishing or from time passing. Report all three and their
  median. No p95 applies here.

**Linux on 2026-12-21.** Commit `3df44f41`, one EC2 c7g.2xlarge in
us-east-1, Ubuntu 24.04, arm64, 8 logical cores, optimized development
build (`--release --features dev`, which includes the `stand-in` test
entry; never the product). The system had 15.3 GiB available and ran
Chromium 159.0.8154.6. Main, output and machine writers each reported
`journal_mode=wal`, `synchronous=2` (FULL), `fullfsync=0`,
`checkpoint_fullfsync=0`. The independent Chromium calibration at
02:16:21.389 UTC held 1,124 ms and observed 1,094 ms extra.
Mean frame intervals per round were 15.4–25.6 ms (39–65 Hz) with zero
behind and 16.7–17.2 ms (58–60 Hz) with one or twenty. First viewport
intersection to centre hit took 0 or 1 ms. With zero behind a wait spans
a few frames, so its resolution is about one frame interval.

The 18 group reports (`summary.zh-CN.md`, `checked.json` and
`wall-seconds`) give 54 valid samples. Wait is **visible card to usable
accept** in seconds. Last answer is **release to the data service's last
command response** (`data-end`) in ms. It includes the extra producer.
A dash means no commands. Wall time includes preparation and stopping
for the three rounds.

| Behind | Load | Card | Wait, s in run order | Median, s | Last answer, ms in run order | Wall, s |
|---:|---|---|---|---:|---|---:|
| 0 | output | tool | 0.226 / 0.06 / 0.039 | 0.06 | — | 54 |
| 0 | output | file | 0.027 / 0.229 / 0.229 | 0.229 | — | 55 |
| 0 | mixed | tool | 0.019 / 0.225 / 0.028 | 0.028 | — | 55 |
| 0 | mixed | file | 0.227 / 0.23 / 0.215 | 0.227 | — | 56 |
| 0 | continuous | tool | 0.257 / 0.029 / 0.065 | 0.065 | 27742 / 26382 / 27210 | 135 |
| 0 | continuous | file | 0.068 / 0.061 / 0.253 | 0.068 | 25690 / 26790 / 26667 | 133 |
| 1 | output | tool | 3.822 / 3.424 / 3.421 | 3.424 | — | 68 |
| 1 | output | file | 3.419 / 3.421 / 3.617 | 3.421 | — | 67 |
| 1 | mixed | tool | 6.059 / 5.65 / 5.842 | 5.842 | 23186 / 20852 / 21057 | 137 |
| 1 | mixed | file | 5.858 / 5.872 / 5.872 | 5.872 | 21590 / 22410 / 22024 | 138 |
| 1 | continuous | tool | 6.492 / 6.878 / 6.887 | 6.878 | 44055 / 48690 / 44981 | 211 |
| 1 | continuous | file | 6.706 / 6.873 / 6.485 | 6.706 | 44421 / 44082 / 44034 | 205 |
| 20 | output | tool | 75.214 / 77.758 / 76.701 | 76.701 | — | 360 |
| 20 | output | file | 75.513 / 76.866 / 73.74 | 75.513 | — | 355 |
| 20 | mixed | tool | 113.246 / 113.429 / 116.75 | 113.429 | 413414 / 405599 / 422843 | 1663 |
| 20 | mixed | file | 121.303 / 114.784 / 122.904 | 121.303 | 431401 / 401069 / 436756 | 1687 |
| 20 | continuous | tool | 126.345 / 128.18 / 130.788 | 128.18 | 821025 / 850187 / 821059 | 2913 |
| 20 | continuous | file | 123.652 / 129.904 / 134.425 | 129.904 | 798268 / 820101 / 854375 | 2894 |

With twenty behind, the mixed groups took 401,069–436,756 ms to the
last answer and the continuous groups 798,268–854,375 ms. After seeing the waits on
2026-12-21, the user said «继续吧» (continue). The switch followed.
Item 9a has no blocking tier.

**Mac checks, 2026-12-21.** Apple M4, arm64, 10 cores, 32 GiB, local
disk, optimized `stand-in` build. The earlier file-card checks used the
same Chromium version and **6,000 rows** per source, with ten prepared
commands per writer in mixed and continuous. Continuous supplied ten more at zero or one and 200 at
twenty. One observation per cell, in seconds from first display to
accept. A dash marks a group without a sample. The Mac reports give WAL, FULL and both full sync switches on.
These early card traces lack per-writer settings. The write summary
below covers the main and machine writers.

| Behind | Output | Mixed | Continuous |
|---:|---:|---:|---:|
| 0 | 0.214 | — | 0.201 |
| 1 | 0.212 | 0.214 | 0.412 |
| 20 | 2.266 | 4.716 | 5.014 |

**Local write calibration (Mac).** `bash crates/workriver/tests/approval.sh writes`
after prepare. Each group warmed once then measured 201 writes. Each cell
gives median / p95 / maximum in ms (sorted ranks 101, 191 and 201), from
the Mac write report. Main and machine used WAL, FULL, `fullfsync=1` and
`checkpoint_fullfsync=1`. File adds a different 64 KiB attachment each time.

Receipt starts when the machine has the complete request. Local is its
insert commit, main the decision commit and save the local result commit.
The empty queue answers after save. With one plain message held before
its main write, release it after the measured write gets a number. In
the cut group return every number before reconnecting once. Local to
main thus includes the wait for reconnection and earlier work. Reject
a second cut or answers that disagree with work rows.

| Queue | Message | Receipt → local | Local → main | Main → save | Answer ready → caller | Receipt → caller | Receipt → save | Checkpoints main / machine |
|---|---|---|---|---|---|---|---|---|
| Empty | Plain | 3.795 / 4.029 / 9.341 | 4.057 / 5.230 / 15.045 | 4.808 / 5.042 / 5.868 | 0.132 / 0.206 / 0.432 | 12.822 / 13.863 / 23.973 | 12.691 / 13.733 / 23.541 | 1 / 0 |
| Empty | File | 3.633 / 4.317 / 7.804 | 12.209 / 13.703 / 18.104 | 4.839 / 5.259 / 8.852 | 0.148 / 0.261 / 0.347 | 20.790 / 22.891 / 29.748 | 20.631 / 22.668 / 29.602 | 2 / 4 |
| One ahead | Plain | 3.460 / 4.324 / 8.441 | 12.983 / 14.277 / 19.055 | 4.917 / 5.122 / 5.642 | 0.130 / 0.185 / 0.310 | 3.589 / 4.488 / 8.589 | 21.353 / 23.482 / 30.221 | 3 / 1 |
| One ahead | File | 4.187 / 4.422 / 8.198 | 21.830 / 25.630 / 34.102 | 4.794 / 5.188 / 10.741 | 0.145 / 0.272 / 1.241 | 4.338 / 4.637 / 8.348 | 30.194 / 34.934 / 45.014 | 4 / 5 |
| Cut | Plain | 4.012 / 4.970 / 11.613 | 1501.177 / 1823.475 / 1853.948 | 4.051 / 5.767 / 10.888 | 0.451 / 0.726 / 1.760 | 4.525 / 5.580 / 11.776 | 1510.978 / 1831.676 / 1863.356 | 1 / 0 |
| Cut | File | 4.472 / 7.236 / 23.800 | 4326.831 / 5271.063 / 5375.662 | 4.820 / 5.150 / 11.033 | 0.481 / 0.770 / 1.552 | 5.031 / 7.390 / 24.722 | 4343.626 / 5280.446 / 5384.186 | 2 / 4 |

Read-only NOOP observations count checkpoint advances and WAL restarts,
including work ahead. A restart after a full checkpoint counts only once.
Several advances between reads can appear as one. Keep raw microseconds.

Separate empty-queue batches with and without timing, 201 each, gave the
following caller times including encoding and transfer (ms, same ranks).

| Message | On | Off | Median difference |
|---|---|---|---:|
| Plain | 12.93 / 13.971 / 24.14 | 11.122 / 12.996 / 16.006 | +1.808 |
| File | 20.986 / 23.113 / 29.932 | 21.031 / 25.99 / 34.793 | −0.045 |

Batch drift affects the difference. A positive value gives only a rough
upper estimate of observation cost. A negative one shows no speedup.
Neither includes opening, appending and closing the event log for each
card observation. Subtract nothing from browser waits.

### 5.2 Commands and output together

**Item 19 on one computer.** After
prepare, run `bash crates/workriver/tests/approval.sh resend SIZE AGENTS MODE`
for none, hour and day, 1 and 20 agents, output alone (`output`),
commands alone (`commands`) and both (`mixed`). Use three fresh rounds
each. Report each and the median. For a short check use `smoke 1 mixed`
or `smoke 20 mixed` (6,000 rows and ten commands per agent). At zero
there is still startup and system output. An hour adds 9,000 rows and
60 commands per agent, a day 216,000 and 1,440. The synthetic command rate is one a minute. Interleave
writers by number while disconnected. Of every ten, send eight short
intent messages that wake nobody, add one task note and try to start an
already running task once. Twenty agents a day behind give 4,320,000 rows, 636,843,540
body bytes, 28,800 commands and 2,880 refusal notices in a mixed round.
Measure `file 1 attachment` separately with a single 31 MiB attachment,
no synthetic output and a byte-for-byte read back.

Generate history in the test process with the same writer as the
approval and traffic runs. Keep the last sequence it returns for each
source, including the preselected agent. Separate generation, preparation,
restart and replay. Binding and opening overlap startup. From **both**
opening send and connected, report the last main decision (`decided`),
last local answer (`saved`), last due notice written (`notice`), the
preselected agent's final row (`target`) and all sources through their
final rows (`output`). The end is the latest of connection, local answers,
output and notices. Divide each queue's count by its own time to finish
for the two rates. Omit a rate when its interval is zero. Check each original
request, author, work row, outcome, notice and delivery, cleared payload,
output rows, pieces, lengths, bytes and final sequences. A written notice proves
no read. Count a success at commit, a refusal by its notice, an answer at
`stored-answer` and output at the successful copy. The checker must reject
an omitted final agent, a pre-commit event in place of commit, a wrong
number, a missing notice and a refusal counted as success. An unexpected
service exit fails the round even after binding.

Both checkers verify startup, command order, outcomes and commits, one
command choice per command and every history reaching its end. Count
choices and the longest consecutive run of each kind (command, output
page, Compare batch) in event order. Use the whole trace here and stop
at the request copy for approval. Give the event line count per round.
Marks use whole wall-clock milliseconds. Each opens, appends to and
closes the event file. Allow for that work and the clock resolution
when reading short intervals.

Report rates, each service's starting and peak resident memory, each
page's wait and longest writer hold, index and attachment sizes and
changes in the three databases and their WALs. Measure growth from
before restart to after both services stop. Keep the snapshot taken
while running as well. Some data can still be in the WAL, even at
shutdown. File differences do not measure cumulative writes. The first
sample after binding may already include replay. Linux reads VmHWM for
peak. Mac sampling every 250 ms and at the end can miss peaks.
Compare hour and day at fixed mode and agent
count. If memory grows with the backlog, locate the whole read and report
it before changing the run. Investigate long holds before reducing a
page and repeating. There is no separate pass line for either.

#### Linux replay and regression, 2026-12-22

Dates in this section are Japan time; the records' UTC times fall on 2026-12-21.
One EC2 c7g.2xlarge in us-east-1 ran both services on Ubuntu 24.04
(arm64, eight cores, 16425922560 bytes of memory), commit `4a0de212`.
Replay used an optimized development build (`cargo build --release --features dev`,
which turns on the `stand-in` test entry and is never the product),
simulated writers on the fake harness and the rig's headless Chromium.
No model ran. In all groups the main, output and machine writers each
reported `journal_mode=wal`, `synchronous=2` (FULL), `fullfsync=0` and
`checkpoint_fullfsync=0`. Each wall-clock mark has whole-millisecond
resolution and pays for opening, appending to and closing the event
file. No correction was subtracted.

With twenty agents a day behind and both queues present, the median
from connection to the last output was 99834 ms and to the last
local answer 324348 ms. In all three rounds the last answer ended
replay. The medians to the end with only output and only commands
were 72923 and 326176 ms respectively.

Each group names the size, agent count and mode passed to `resend`.
The 18 combinations of none, hour and day gave 54 rounds. The file
and smoke groups had three more each. Each cell gives the three
rounds in report order and the report's median in parentheses.
A dash means the report has no such value. At zero backlog the end
is connection itself. Where a refusal notice was due, its last write
coincided with the last decision in every round at this resolution.

**From connected (ms).**

| Group | End | All output | Selected agent | Last decision | Last local answer |
|---|---:|---:|---:|---:|---:|
| smoke 1 mixed | 216, 246, 298 (246) | 216, 246, 298 (246) | 216, 246, 298 (246) | 87, 125, 147 (125) | 93, 128, 156 (128) |
| file 1 attachment | 207, 335, 189 (207) | — | — | 186, 305, 170 (186) | 207, 335, 189 (207) |
| none 1 output | 0, 0, 0 (0) | — | — | — | — |
| none 1 commands | 0, 0, 0 (0) | — | — | — | — |
| none 1 mixed | 0, 0, 0 (0) | — | — | — | — |
| none 20 output | 0, 0, 0 (0) | — | — | — | — |
| none 20 commands | 0, 0, 0 (0) | — | — | — | — |
| none 20 mixed | 0, 0, 0 (0) | — | — | — | — |
| hour 1 output | 303, 304, 271 (303) | 303, 304, 271 (303) | 303, 304, 271 (303) | — | — |
| hour 1 commands | 751, 753, 760 (753) | — | — | 748, 750, 757 (750) | 751, 753, 760 (753) |
| hour 1 mixed | 738, 770, 603 (738) | 386, 398, 291 (386) | 386, 398, 291 (386) | 735, 765, 598 (735) | 738, 770, 603 (738) |
| hour 20 output | 4081, 4104, 4241 (4104) | 4081, 4104, 4241 (4104) | 3634, 3228, 3301 (3301) | — | — |
| hour 20 commands | 13583, 13708, 13944 (13708) | — | — | 13579, 13703, 13941 (13703) | 13583, 13708, 13944 (13708) |
| hour 20 mixed | 13054, 13669, 13454 (13454) | 5183, 5289, 5160 (5183) | 4304, 5105, 4207 (4304) | 13051, 13666, 13450 (13450) | 13054, 13669, 13454 (13454) |
| day 1 output | 3688, 3481, 3452 (3481) | 3688, 3481, 3452 (3481) | 3688, 3481, 3452 (3481) | — | — |
| day 1 commands | 16004, 16139, 15906 (16004) | — | — | 16000, 16136, 15903 (16000) | 16004, 16139, 15906 (16004) |
| day 1 mixed | 16270, 16125, 16166 (16166) | 4874, 4851, 4910 (4874) | 4874, 4851, 4910 (4874) | 16267, 16122, 16163 (16163) | 16270, 16125, 16166 (16166) |
| day 20 output | 72923, 69752, 73492 (72923) | 72923, 69752, 73492 (72923) | 72270, 68671, 72674 (72270) | — | — |
| day 20 commands | 323967, 331504, 326176 (326176) | — | — | 323963, 331501, 326173 (326173) | 323967, 331504, 326176 (326176) |
| day 20 mixed | 324665, 322592, 324348 (324348) | 100697, 99834, 98713 (99834) | 100391, 99702, 98529 (99702) | 324661, 322588, 324345 (324345) | 324665, 322592, 324348 (324348) |

**From opening send (ms).**

| Group | End | All output | Selected agent | Last decision | Last local answer |
|---|---:|---:|---:|---:|---:|
| smoke 1 mixed | 223, 252, 305 (252) | 223, 252, 305 (252) | 223, 252, 305 (252) | 94, 131, 154 (131) | 100, 134, 163 (134) |
| file 1 attachment | 211, 340, 194 (211) | — | — | 190, 310, 175 (190) | 211, 340, 194 (211) |
| none 1 output | 7, 8, 7 (7) | — | — | — | — |
| none 1 commands | 7, 7, 8 (7) | — | — | — | — |
| none 1 mixed | 7, 7, 8 (7) | — | — | — | — |
| none 20 output | 19, 18, 17 (18) | — | — | — | — |
| none 20 commands | 17, 19, 17 (17) | — | — | — | — |
| none 20 mixed | 18, 18, 19 (18) | — | — | — | — |
| hour 1 output | 311, 310, 277 (310) | 311, 310, 277 (310) | 311, 310, 277 (310) | — | — |
| hour 1 commands | 758, 760, 769 (760) | — | — | 755, 757, 766 (757) | 758, 760, 769 (760) |
| hour 1 mixed | 745, 777, 609 (745) | 393, 405, 297 (393) | 393, 405, 297 (393) | 742, 772, 604 (742) | 745, 777, 609 (745) |
| hour 20 output | 4100, 4123, 4259 (4123) | 4100, 4123, 4259 (4123) | 3653, 3247, 3319 (3319) | — | — |
| hour 20 commands | 13600, 13723, 13960 (13723) | — | — | 13596, 13718, 13957 (13718) | 13600, 13723, 13960 (13723) |
| hour 20 mixed | 13069, 13685, 13470 (13470) | 5198, 5305, 5176 (5198) | 4319, 5121, 4223 (4319) | 13066, 13682, 13466 (13466) | 13069, 13685, 13470 (13470) |
| day 1 output | 3694, 3487, 3458 (3487) | 3694, 3487, 3458 (3487) | 3694, 3487, 3458 (3487) | — | — |
| day 1 commands | 16013, 16151, 15916 (16013) | — | — | 16009, 16148, 15913 (16009) | 16013, 16151, 15916 (16013) |
| day 1 mixed | 16277, 16131, 16173 (16173) | 4881, 4857, 4917 (4881) | 4881, 4857, 4917 (4881) | 16274, 16128, 16170 (16170) | 16277, 16131, 16173 (16173) |
| day 20 output | 72942, 69770, 73510 (72942) | 72942, 69770, 73510 (72942) | 72289, 68689, 72692 (72289) | — | — |
| day 20 commands | 323979, 331515, 326187 (326187) | — | — | 323975, 331512, 326184 (326184) | 323979, 331515, 326187 (326187) |
| day 20 mixed | 324680, 322608, 324361 (324361) | 100712, 99850, 98726 (99850) | 100406, 99718, 98542 (99718) | 324676, 322604, 324358 (324358) | 324680, 322608, 324361 (324361) |

**Rates.** Commands run to the last local answer and rows to the last
source copied. Groups without either rate are omitted.

| Group | Connected, commands/s | Connected, rows/s | Opening send, commands/s | Opening send, rows/s |
|---|---:|---:|---:|---:|
| smoke 1 mixed | 107.53, 78.13, 64.1 (78.13) | 27777.78, 24390.24, 20134.23 (24390.24) | 100, 74.63, 61.35 (74.63) | 26905.83, 23809.52, 19672.13 (23809.52) |
| file 1 attachment | 4.83, 2.99, 5.29 (4.83) | — | 4.74, 2.94, 5.15 (4.74) | — |
| hour 1 output | — | 29702.97, 29605.26, 33210.33 (29702.97) | — | 28938.91, 29032.26, 32490.97 (29032.26) |
| hour 1 commands | 79.89, 79.68, 78.95 (79.68) | — | 79.16, 78.95, 78.02 (78.95) | — |
| hour 1 mixed | 81.3, 77.92, 99.5 (81.3) | 23316.06, 22613.07, 30927.84 (23316.06) | 80.54, 77.22, 98.52 (80.54) | 22900.76, 22222.22, 30303.03 (22900.76) |
| hour 20 output | — | 44106.84, 43859.65, 42442.82 (43859.65) | — | 43902.44, 43657.53, 42263.44 (43657.53) |
| hour 20 commands | 88.35, 87.54, 86.06 (87.54) | — | 88.24, 87.44, 85.96 (87.44) | — |
| hour 20 mixed | 91.93, 87.79, 89.19 (89.19) | 34728.92, 34032.9, 34883.72 (34728.92) | 91.82, 87.69, 89.09 (89.09) | 34628.7, 33930.25, 34775.89 (34628.7) |
| day 1 output | — | 58568.33, 62051.13, 62572.42 (62051.13) | — | 58473.2, 61944.36, 62463.85 (61944.36) |
| day 1 commands | 89.98, 89.22, 90.53 (89.98) | — | 89.93, 89.16, 90.47 (89.93) | — |
| day 1 mixed | 88.51, 89.3, 89.08 (89.08) | 44316.78, 44526.9, 43991.85 (44316.78) | 88.47, 89.27, 89.04 (89.04) | 44253.23, 44471.9, 43929.23 (44253.23) |
| day 20 output | — | 59240.57, 61933.71, 58781.91 (59240.57) | — | 59225.14, 61917.73, 58767.51 (59225.14) |
| day 20 commands | 88.9, 86.88, 88.3 (88.3) | — | 88.89, 86.87, 88.29 (88.29) | — |
| day 20 mixed | 88.71, 89.28, 88.79 (88.79) | 42900.98, 43271.83, 43763.23 (43271.83) | 88.7, 89.27, 88.79 (88.79) | 42894.59, 43264.9, 43757.47 (43264.9) |

**Resident memory (KiB).** The first reading follows binding and may
include some replay. Peaks use the Linux kernel’s `VmHWM`.

| Group | Data start | Data peak | Machine start | Machine peak |
|---|---:|---:|---:|---:|
| smoke 1 mixed | 16656, 16632, 16640 (16640) | 33480, 33996, 33704 (33704) | 15032, 14944, 14960 (14960) | 29380, 29588, 29700 (29588) |
| file 1 attachment | 16680, 16672, 16624 (16672) | 80752, 80812, 80764 (80764) | 15444, 15604, 15476 (15476) | 80344, 80164, 80228 (80228) |
| none 1 output | 16684, 16632, 16684 (16684) | 16684, 16632, 16684 (16684) | 14956, 15064, 15020 (15020) | 15016, 15076, 15080 (15076) |
| none 1 commands | 16688, 16616, 16624 (16624) | 16688, 16676, 16624 (16676) | 15068, 15004, 15020 (15020) | 15068, 15012, 15076 (15068) |
| none 1 mixed | 16632, 16616, 16568 (16616) | 16632, 16676, 16568 (16632) | 15012, 14952, 15020 (15012) | 15072, 15012, 15080 (15072) |
| none 20 output | 16748, 16680, 16752 (16748) | 16748, 16680, 16752 (16748) | 15024, 15036, 15036 (15036) | 15056, 15092, 15088 (15088) |
| none 20 commands | 16744, 16752, 16688 (16744) | 16744, 16752, 16688 (16744) | 15040, 14964, 14964 (14964) | 15092, 15060, 15016 (15060) |
| none 20 mixed | 16680, 16680, 16744 (16680) | 16680, 16680, 16744 (16680) | 14976, 14900, 14968 (14968) | 15028, 14996, 15056 (15028) |
| hour 1 output | 16636, 16556, 16644 (16636) | 33720, 33476, 33600 (33600) | 15016, 15020, 14892 (15016) | 29444, 29604, 29412 (29444) |
| hour 1 commands | 16640, 16612, 16688 (16640) | 20584, 21556, 20564 (20584) | 14964, 14832, 14960 (14960) | 17420, 17208, 17452 (17420) |
| hour 1 mixed | 16648, 16644, 16580 (16644) | 35084, 35076, 34948 (35076) | 14960, 14960, 15040 (14960) | 29572, 29572, 29572 (29572) |
| hour 20 output | 16740, 16744, 16744 (16744) | 90928, 89960, 73844 (89960) | 15032, 15036, 15040 (15036) | 38128, 37876, 37528 (37876) |
| hour 20 commands | 16744, 16760, 16616 (16744) | 21936, 22776, 22648 (22648) | 14980, 14908, 14976 (14976) | 21912, 22308, 22448 (22308) |
| hour 20 mixed | 16740, 16748, 16752 (16748) | 84568, 84072, 92312 (84568) | 15044, 15032, 15032 (15032) | 38388, 38008, 38236 (38236) |
| day 1 output | 16616, 16564, 16628 (16616) | 33908, 33968, 34320 (33968) | 14956, 14956, 15020 (14956) | 29952, 29824, 29732 (29824) |
| day 1 commands | 16644, 16612, 16692 (16644) | 21700, 22908, 21652 (21700) | 15028, 15020, 15048 (15028) | 17676, 17760, 17784 (17760) |
| day 1 mixed | 16684, 16628, 16644 (16644) | 36144, 36788, 37172 (36788) | 14828, 14996, 15032 (14996) | 29980, 29892, 30084 (29980) |
| day 20 output | 16744, 16744, 16664 (16744) | 98008, 81592, 73628 (81592) | 15044, 15036, 14968 (15036) | 37692, 37712, 37808 (37712) |
| day 20 commands | 16676, 16660, 16740 (16676) | 28348, 30076, 26320 (28348) | 14912, 15044, 15036 (15036) | 23972, 23704, 23924 (23924) |
| day 20 mixed | 16684, 16748, 16700 (16700) | 85352, 85924, 101964 (85924) | 14908, 15040, 15032 (15032) | 36828, 36836, 37512 (36836) |

**Hour and day peaks (KiB).** Each pair is data / machine. The last
column subtracts the hour median from the day median for each service,
as in `comparison.zh-CN.md`.

| Agents and mode | Hour, three rounds | Day, three rounds | Difference |
|---|---|---|---|
| 1 output | 33720 / 29444, 33476 / 29604, 33600 / 29412 | 33908 / 29952, 33968 / 29824, 34320 / 29732 | 368 / 380 |
| 1 commands | 20584 / 17420, 21556 / 17208, 20564 / 17452 | 21700 / 17676, 22908 / 17760, 21652 / 17784 | 1116 / 340 |
| 1 mixed | 35084 / 29572, 35076 / 29572, 34948 / 29572 | 36144 / 29980, 36788 / 29892, 37172 / 30084 | 1712 / 408 |
| 20 output | 90928 / 38128, 89960 / 37876, 73844 / 37528 | 98008 / 37692, 81592 / 37712, 73628 / 37808 | -8368 / -164 |
| 20 commands | 21936 / 21912, 22776 / 22308, 22648 / 22448 | 28348 / 23972, 30076 / 23704, 26320 / 23924 | 5700 / 1616 |
| 20 mixed | 84568 / 38388, 84072 / 38008, 92312 / 38236 | 85352 / 36828, 85924 / 36836, 101964 / 37512 | 1356 / -1400 |

The prepared queues grew by a factor of 24. Median peaks rose for
both services with one agent and with twenty sending commands alone.
With twenty sending output alone both fell. With twenty sending both,
the data peak rose and the machine peak fell. These samples show no
proportional rise in resident memory. Within one size the rounds spread
more than the medians moved: with twenty sending output, the data service
peaked at 73844–90928 KiB for an hour and 73628–98008 KiB for a day.
Three rounds at two sizes cannot
establish a memory bound or explain the differences.

**Output writer and event file.** Wait and hold are the longest for a
single copy in each round, in ns. A round with no copies reports zero.

| Group | Copies | Longest wait | Longest hold | Event lines |
|---|---:|---:|---:|---:|
| smoke 1 mixed | 18, 17, 17 (17) | 124, 162, 212 (162) | 34658150, 36594295, 34090849 (34658150) | 345, 347, 345 (345) |
| file 1 attachment | 3, 2, 1 (2) | 80, 51, 83 (80) | 52092542, 3448958, 3116778 (3448958) | 117, 105, 108 (108) |
| none 1 output | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 38, 38, 39 (38) |
| none 1 commands | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 38, 38, 37 (38) |
| none 1 mixed | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 38, 38, 39 (38) |
| none 20 output | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 65, 63, 65 (65) |
| none 20 commands | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 65, 65, 65 (65) |
| none 20 mixed | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 65, 65, 65 (65) |
| hour 1 output | 25, 24, 24 (24) | 240, 93, 80 (93) | 27989998, 28792140, 30526638 (28792140) | 260, 254, 250 (254) |
| hour 1 commands | 8, 7, 6 (7) | 174, 110, 84 (110) | 5870548, 6018857, 5907059 (5907059) | 1166, 1158, 1144 (1158) |
| hour 1 mixed | 27, 28, 27 (27) | 134, 130, 201 (134) | 29304889, 29255253, 29038740 (29255253) | 1224, 1239, 1233 (1233) |
| hour 20 output | 428, 427, 428 (428) | 207, 208, 297 (208) | 34614863, 40331827, 36871977 (36871977) | 3334, 3325, 3336 (3334) |
| hour 20 commands | 138, 137, 137 (137) | 154, 165, 239 (165) | 12180573, 9287866, 10640284 (10640284) | 21893, 21886, 21911 (21893) |
| hour 20 mixed | 507, 503, 508 (507) | 268, 252, 16423 (268) | 41551665, 37952940, 42392691 (41551665) | 23156, 23187, 23197 (23187) |
| day 1 output | 443, 441, 442 (442) | 216, 249, 203 (216) | 44447254, 56147191, 34733199 (44447254) | 3221, 3202, 3207 (3207) |
| day 1 commands | 76, 77, 76 (76) | 161, 192, 164 (164) | 6104654, 5843904, 6034419 (6034419) | 25168, 25190, 25162 (25168) |
| day 1 mixed | 494, 491, 493 (493) | 217, 206, 279 (217) | 33084207, 32820260, 37700039 (33084207) | 26812, 26765, 26810 (26810) |
| day 20 output | 8707, 8709, 8708 (8708) | 24205, 292, 11517 (11517) | 90065508, 72047967, 61407252 (72047967) | 61275, 61291, 61284 (61284) |
| day 20 commands | 2912, 2909, 2918 (2912) | 241, 210, 297 (241) | 11374407, 11826909, 11551795 (11551795) | 516955, 516984, 517233 (516984) |
| day 20 mixed | 10727, 10725, 10726 (10726) | 14053, 8056, 6445 (8056) | 123654109, 214599746, 89418897 (123654109) | 544281, 544308, 544313 (544308) |

**Mixed turns.** Count each choice, including a page chosen without a
copy. A run counts successive choices of that kind.

| Group | Commands | Longest run | Pages | Longest run | Compare batches | Longest run |
|---|---:|---:|---:|---:|---:|---:|
| smoke 1 mixed | 10, 10, 10 (10) | 1, 1, 1 (1) | 22, 23, 22 (22) | 13, 10, 13 (13) | 1, 1, 1 (1) | 1, 1, 1 (1) |
| none 1 mixed | 0, 0, 0 (0) | 0, 0, 0 (0) | 1, 1, 1 (1) | 1, 1, 1 (1) | 1, 1, 1 (1) | 1, 1, 1 (1) |
| none 20 mixed | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 1, 1, 1 (1) | 1, 1, 1 (1) |
| hour 1 mixed | 60, 60, 60 (60) | 26, 28, 16 (26) | 33, 33, 33 (33) | 3, 4, 3 (3) | 1, 1, 1 (1) | 1, 1, 1 (1) |
| hour 20 mixed | 1200, 1200, 1200 (1200) | 171, 161, 171 (171) | 532, 529, 533 (532) | 18, 19, 20 (19) | 1, 1, 1 (1) | 1, 1, 1 (1) |
| day 1 mixed | 1440, 1440, 1440 (1440) | 28, 28, 26 (28) | 499, 496, 499 (499) | 3, 2, 2 (2) | 1, 1, 1 (1) | 1, 1, 1 (1) |
| day 20 mixed | 28800, 28800, 28800 (28800) | 174, 172, 174 (174) | 10751, 10749, 10750 (10750) | 20, 20, 20 (20) | 1, 1, 1 (1) | 1, 1, 1 (1) |

**Database growth after shutdown (bytes).** These differences exclude
WALs. The attachment column is the total size after shutdown, including
the seed. The file group checked the 31 MiB attachment byte for byte.

| Group | workriver | agents/machine | output | Attachments |
|---|---:|---:|---:|---:|
| smoke 1 mixed | 0, 0, 0 (0) | 0, 0, 0 (0) | 6365184, 6365184, 6365184 (6365184) | 463117, 463117, 463117 (463117) |
| file 1 attachment | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 32968973, 32968973, 32968973 (32968973) |
| none 1 output | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 463117, 463117, 463117 (463117) |
| none 1 commands | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 463117, 463117, 463117 (463117) |
| none 1 mixed | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 463117, 463117, 463117 (463117) |
| none 20 output | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 463117, 463117, 463117 (463117) |
| none 20 commands | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 463117, 463117, 463117 (463117) |
| none 20 mixed | 0, 0, 0 (0) | 0, 0, 0 (0) | 0, 0, 0 (0) | 463117, 463117, 463117 (463117) |
| hour 1 output | 0, 0, 0 (0) | 0, 0, 0 (0) | 7421952, 7421952, 7421952 (7421952) | 463117, 463117, 463117 (463117) |
| hour 1 commands | 53248, 53248, 61440 (53248) | 0, 0, 0 (0) | 0, 0, 0 (0) | 463117, 463117, 463117 (463117) |
| hour 1 mixed | 57344, 53248, 61440 (57344) | 0, 0, 0 (0) | 7421952, 7421952, 7421952 (7421952) | 463117, 463117, 463117 (463117) |
| hour 20 output | 0, 0, 0 (0) | 0, 0, 0 (0) | 146948096, 146915328, 146657280 (146915328) | 463117, 463117, 463117 (463117) |
| hour 20 commands | 614400, 598016, 598016 (598016) | 110592, 110592, 114688 (110592) | 348160, 339968, 331776 (339968) | 463117, 463117, 463117 (463117) |
| hour 20 mixed | 598016, 602112, 598016 (598016) | 110592, 114688, 110592 (110592) | 146890752, 146681856, 147038208 (146890752) | 463117, 463117, 463117 (463117) |
| day 1 output | 0, 0, 0 (0) | 0, 0, 0 (0) | 79872000, 79872000, 79872000 (79872000) | 463117, 463117, 463117 (463117) |
| day 1 commands | 708608, 696320, 708608 (708608) | 20480, 20480, 20480 (20480) | 0, 0, 0 (0) | 463117, 463117, 463117 (463117) |
| day 1 mixed | 712704, 708608, 708608 (708608) | 20480, 20480, 20480 (20480) | 79872000, 79872000, 79872000 (79872000) | 463117, 463117, 463117 (463117) |
| day 20 output | 0, 0, 0 (0) | 0, 0, 0 (0) | 1592938496, 1586495488, 1583751168 (1586495488) | 463117, 463117, 463117 (463117) |
| day 20 commands | 14016512, 14016512, 14028800 (14016512) | 294912, 294912, 294912 (294912) | 5283840, 5312512, 5230592 (5283840) | 463117, 463117, 463117 (463117) |
| day 20 mixed | 14323712, 14024704, 14340096 (14323712) | 294912, 294912, 294912 (294912) | 1599815680, 1596542976, 1598066688 (1598066688) | 463117, 463117, 463117 (463117) |

**Regression on the same build machine and commit.** The manager ran
these stages separately. Times are the stage summaries' wall seconds.
The Rust tests used the test profile. The product check compared the
development binary with a release built without default features.

| Stage | Seconds | Result |
|---|---:|---|
| dev | 57 | Development build passed |
| disk | 91 | 4/4 passed |
| page | 25 | Type check passed, 1058/1058 unit tests passed |
| product.sh | 125 | 2 passed, 0 failed, 0 ignored, 150 filtered out |
| links | 1260 | 37 controls and 58 cases passed |
| workspace | 1567 | 1552 passed including 167 consumer process tests, 101 ignored. Includes the same 4/4 disk cases |

The link counts (controls / cases) were L1 16 / 30, O 6 / 8, report
3 / 6 and K 12 / 14. Each K entry counts once after both shared and
separate directories passed. The manager left page end-to-end tests
out of this run. The rig had Chromium only and lacked the sqlite3
command. CI runs the suites in Chromium and WebKit.

#### Traffic during replay

**Items 6, 7, 9, 21 and 22 on one computer.**
`bash crates/workriver/tests/approval.sh traffic full` calibrates in
Chromium and gives twenty writers 324,000 rows and 2,160 commands
each (6,480,000 rows and 43,200 commands in all). For `traffic smoke`
use six writers with 72,000 rows and 480 commands each. Report the
actual sizes with the samples. Smoke uses
three warm-ups and one measured pair to check the method.

Both queues must outlast the pairs. In the first Linux smoke run
(commit `cc46850a`) on eight cores without fullfsync, six writers had 18,000 rows and 120
commands each. From the new command's start, all six histories caught
up in 3.366–3.419 s. The four pairs ended at 1.003, 2.842, 4.663 and
6.278 s. The last of 721 answers including the new one was stored at
10.953 s. This run had passed prepare, smoke and file before stopping
at traffic smoke.

In the next Linux run (commit `4a0de212`), full used twenty writers
with 216,000 rows and 1,440 commands each. From the same start, output caught up in
115.258–115.409 s. The 53 pairs took 122.975 s (about 2.3 s each).
The last four started with no output behind. The last of 28,801 answers
was stored at 408.463 s. The overlap check rejected both runs. Neither
gives a p95. At the observed rate of about 37,432 rows per second,
increasing both queues by half would give about 173 s of output.
This is a sizing estimate. Check actual progress and remaining work
on every run.

`two.sh` (two machine services on one computer) keeps the same rule: 53 samples, 50 of them with
both queues waiting. A day of rows was too few there as well. Its full run on Linux has twenty
agents with 540,000 rows (two and a half days) and 1,440 commands each, its page run one agent with
4,320,000 rows (twenty days) and 4,320 commands. The sizes are chosen for the time the samples
take, not as what anyone writes in a day. A run that is short of samples says which queue was gone.

On Linux the backlog is measured before the costs of joining with 1,000 and 12,000 past agents.
Each of those two has a time limit: one that passes it is stopped and reported as not finished,
and the other parts and the report stand.

That second run completed replay and regression on 2026-12-22.
Traffic smoke completed its method check with one measured pair and
judged no tier (its one item 7 sample was 499 ms against the 300 ms tier).

During replay send a new command, close a different agent and measure
short messages in other conversations. Count earlier results still
unsaved at the new local insert, under the same lock. Time the new call
to its number and to its saved answer. Give rows still behind at insert,
close commit, last paint and final answer. Match close by id from commit
to the completed write to the sidecar.

Use the send key to own paint and to the actual in-progress mark, and the other
message's commit to its own paint. Discard three warm-ups. Require 50
valid pairs and take the 48th sorted time for each p95. The limits are
200, 300 and 1,000 ms respectively. Check both output and saved answers
advance between the first measured send and last paint, with both
original backlogs still present at that paint. Check final results and
all endings. A missing sample invalidates the run. A measured miss keeps
its report and fails. Earlier exceptions do not cover this run. Items
19, 21 and 22 over ssh still belong to L8.

**Linux full traffic, 2026-12-22.** Commit `db6577e6`, one EC2
c7g.2xlarge in us-east-1, Ubuntu 24.04, arm64, eight cores,
16425918464 bytes of memory, the same optimized development build (never the
product), simulated writers on the fake harness and headless Chromium.
No model ran. Main, output and machine each reported `journal_mode=wal`,
`synchronous=2` (FULL), `fullfsync=0` and `checkpoint_fullfsync=0`.
The same whole-millisecond marks open, append to and close the event
file each time. Calibration held for 1128 ms, observed 1096 ms extra
and rejected the wrong row.

The full rerun returned exit code 1. The group took 817 wall
seconds with 20 writers, each with 324000 rows and 2160 commands. The overlap check found both queues
still behind at the last paint (2045523 rows and 35392 commands).
After three warm-ups, each item has 50 observations. Times are in ms.
The median averages the 25th and 26th sorted values. The page helper's
p50 takes the 25th. The p95 is the 48th.
Minimum, 25th, 26th, median and maximum, the differences below, the rows
behind at the first measured send and the commands still waiting at the
last paint come from `traffic.json` and `events` (pairs 4–53). The summary
gives only each p95.

| Item | Minimum | 25th | 26th | Median | p95 | Maximum | Aim | Blocking |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 6, Enter to own message | 9 | 16 | 16 | 16 | 19 | 33 | 100 | 200 |
| 7, Enter to in progress | 384 | 619 | 624 | 621.5 | 1393 | 1482 | 100 | 300 |
| 9, other commit to paint | 124 | 177 | 177 | 177 | 192 | 192 | 300 | 1000 |

The checker reported “not passed” solely because item 7 measured
1393 ms against its 300 ms blocking tier.
**The user's decision on this figure (2026-12-22).** The manager put three
choices to the user: (a) merge the segment with this figure and look for
what makes the 200 ms steps below as an item of its own, bringing its fix
to the user when found; (b) find and fix that first; (c) accept it without
looking. The user answered «a». The segment is accepted with item 7 over
its blocking tier during a replay of this size. The cause of the steps is
not known yet and nothing about it is scheduled beyond that item.

For each of the same 50 messages, subtract the first frame showing
the written message (`written`, no longer a draft) from the first
frame showing work in progress (`progress`). The differences fell
near multiples of 200 ms. What causes these steps is unknown.

| Nearest multiple (ms) | Observed range (ms) | Pairs |
|---:|---:|---:|
| 200 | 200–277 | 14 |
| 400 | 399–442 | 20 |
| 600 | 610–648 | 4 |
| 800 | 800–816 | 3 |
| 1000 | 1015–1032 | 4 |
| 1200 | 1195–1213 | 5 |

The new command had 43196 earlier results outstanding at local insert.
From the call it took 3 ms to receive its number and 615538 ms to store
its final result locally. Closing another agent took 215 ms from commit
to the completed write to its sidecar. Between the first measured send
and the last paint, replay copied 8406 pages and stored 7399 answers.
At that paint 35392 of the original commands still awaited local results.

| Observation | Output rows still behind |
|---|---:|
| New command inserted locally | 6479507 |
| Close committed | 6478009 |
| First measured send | 6248523 |
| Last paint | 2045523 |
| New command's result stored locally | 0 |

## 6. Where each item is accepted

| Segment | Items |
|---|---|
| N1 | The generator; the write half of item 20; section 3's indexes and curves on the read calls |
| N4 (page, one machine) | 1–7, 9, 11–13, 15, 16; item 14 on one machine; the page half of item 20; "many things changing at once" |
| Across machines ([services.md](services.md) 11.3, steps 5 to 8) | 8, 10, 18, 19, 21, 22; items 14 and 15 across machines; the page's items with the application on another computer |
| L3 (one computer) | 9a, local runs of 19, 21 and 22 with 6, 7 and 9. The across-machine runs remain due |
| N6 | Everything once more, as the whole system's acceptance |

A segment re-runs the items of the paths it changed. A blocking tier missed fails the
segment. An aim missed is recorded as "to improve" with how far and in which layer (the
call, the transport, the drawing). A tier is not met by removing a feature or shrinking the
data set.
