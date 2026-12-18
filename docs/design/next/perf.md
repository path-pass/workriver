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
same boot clock, time from the machine sending its opening on reconnection
to the output writer returning from the commit of the preselected agent's
marked last row. Count ordinary pages, pieces, commits and body bytes across
all agents up to and including that commit. Each piece takes a commit of
its own. Check the agents' order in every round and give the times of the
first and last to finish too. Report the numbers without a pass mark.
The user also asked how long an approval actually waits on screen. The
time to drain a file alone cannot answer that question.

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
- For 6 and 7, time Enter to the visible message and to the actual in-progress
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

**Linux, one computer.** The build rig has no browser. Use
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
