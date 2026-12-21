# Approval timing before switching the agent entry

Run from the checkout root. One computer runs the two services, development
hosts, fake harnesses and headless Chromium. No account, external service,
model or product mode switch is needed. The process test alone enables the
machine's agent routes. All directories used for seed data are new.

## Prepare once

Use the page-enabled build rig with its locked Rust and web dependencies,
Node 24 and a short local TMPDIR. Plan for 4 or more cores, 16 GiB of RAM
and 20 GiB free on both the temporary and checkout filesystems **after**
building. These are allowances, not measured minima. Twenty days of source
bodies alone are 636,843,540 bytes, before the copy, SQLite rows, indices,
WAL and browser. Only one sample is live at a time. Keep room separately
for the build cache. The runner retains traces and reports, not the data
directories of completed runs.

On the [disposable Ubuntu builder](accept-ec2.md#10-build-a-local-commit-on-linux-manager-only)
create with `ACCEPT_PAGE=1 ACCEPT_BROWSER=1 ACCEPT_INSTANCE_TYPE=c7g.2xlarge`
and `ACCEPT_MAX_MIN=420`. Allow 20 minutes for setup, 15 for put, 60 for
prepare, 10 for check and smoke together and about 186 for the 18 groups
below. That leaves 129 minutes for boot, transfers, inspection and drift.
The rig sets `PLAYWRIGHT_BROWSERS_PATH`. `put` installs Chromium and checks
a blank page offline. Keep browser.sha256 with each group and compare it
with the three executable digests in the rig's steps/put.out.

Prefix each invocation below with `ACCEPT_SECONDS=N rig run --`. Reserve
3600 seconds for prepare, 900 each for check, smoke and groups with zero
or one agent behind. For twenty use 1800 for output, 3600 for mixed and
5400 for continuous. These are job bounds, never a limit on a passing
approval. Before each run the remaining lifetime must exceed N + 120 + 300
seconds. A fetch needs more than 180 + 120 + 300 seconds. Leave time to
fetch the evidence even on failure and always destroy and verify.

From here on use the offline rig. No other listener is required. The script
owns the services, ports, login, browser and teardown. Do not run groups
concurrently. Use the same checkout and target directory throughout.

```sh
set -e
runner=crates/workriver/tests/approval.sh
bash "$runner" prepare
bash "$runner" check
bash "$runner" smoke mixed 1 tool
```

Prepare builds the page, release development executable and release process
test and records the exact test executable in .local/perf/approvals/process.
Check runs the checker controls, the existing commit-to-paint calibration
(including the intentionally held reply and wrong pairing), and two fresh
held cards per kind (tool and file). Release the first at its first paint
and wait for accept to work. On the second click decline while accept is
disabled. Check that this request settled as answered with decline, that
the answer reached effect and that the request row is still absent from
the copy. Save the answer in decline.json before releasing the walk. Smoke runs one ordinary round with 6,000 rows and ten commands
per agent. Exclude both from full-size results.

## Full run

Run each invocation as its own rig job if desired. A group includes three
fresh rounds. The manager compares the individual waits and median, with
no p95 inferred from three. For other page performance measurements keep
the separate warm-up and sample counts in perf.md.

```sh
set -e
for mode in output mixed continuous; do
  for agents in 0 1 20; do
    for kind in tool file; do
      bash crates/workriver/tests/approval.sh group "$mode" "$agents" "$kind"
    done
  done
done
```

- Zero means no prepared history or commands. The two non-continuous
  zero groups are repeated controls. The requesting agent's existing
  head must be copied before posting.
- One and twenty give each selected source 216,000 new rows, 27,000
  deltas and one body just over 4 MiB using the same writer in all modes.
  Use the requesting teamlead and the other test workers' starts. A file
  whose last start was already copied and retired need not be scanned.
- Output has no queued commands. Mixed adds 1,440 commands per writer
  (28,800 for twenty). A different teamlead and its workers send in turn
  to a separate intent. Each ten per writer are eight undirected messages,
  one note and one attempt to start an already running task. Check the
  refusal reason and delivery, the business rows and every stored answer.
- Continuous adds a single producer sending undirected messages as fast
  as acknowledged from release (from the card commit for zero). Supply
  1,440 more for zero or one, 28,800 more for twenty. Count direct answers
  as gaps. Record whether the button worked by the last producer receipt.
  Wait for the remaining answers and output independently.
- Except for calibration, release the held walk when the card commits.
  The headline is the browser interval from first visible frame to the
  same card's enabled, hit-testable accept with the required material.
  A duration of zero is possible only if both observations really share
  a timestamp. No probe sends an extra message to make the card work.
  Sample both instants in requestAnimationFrame with Date.now in ms.
  Count the first frame whose centre hit test finds the card. Also give
  the delay from the first intersection of its box with the viewport.
  Report the observed mean frame interval and rate for each run (about
  16.7 ms per frame at 60 Hz, coarser across missed frames). Holding
  until commit puts the entire backlog ahead of the request, the upper
  case. A request partway through replay could wait less. In mixed and
  continuous runs the writers reacting to refusal notices add output.
  The first two milestone columns start at opening send and connection.
  With a backlog both include the test's own pause of the walk while it
  loads the page, posts the message and waits for the card. The product
  makes no such pause. The third starts at release (at card commit when
  there is no backlog).
  A page counts at commit, including each piece. The raw events preserve
  every choice, including Compare as one turn even for a batch.

Each group prints its own directory under .local/perf/approvals. Keep
summary.zh-CN.md, wall-seconds and the per-round folders together. run.json
names the conditions. For cards and write samples, run.json and raw.json
include journal_mode, synchronous, fullfsync and checkpoint_fullfsync
queried on each actual writer (main, output and machine) at open. A
reader's settings would describe a different connection.
setup and events are ordered service marks, commands.json
the generated requests, raw.json the observed identities, times and decisions,
checked.json the checked measurements. The calibration also writes
.local/perf/report.jsonl. Keep its calibration row as calibration.json
with each group. Cite the time, imposed hold and extra observed delay
from that row. For example the Mac Chromium calibration at
2026-12-21T01:22:03.111Z held 1,142 ms and measured 1,156 ms extra.
Record provisioning, compilation and teardown separately. An error, disappearance or interruption invalidates the whole
group. Preserve failure.txt or pending.json and the actual reason. If the
outer run was interrupted, regenerate the report with
`node crates/workriver/tests/approval-report.mjs "$group_directory" 3`.
Never replace missing observations with completion of replay. There is no
time-based success condition. Investigate product failures before another run.

## Planning time

These are estimates for reserving the Linux rig, using **Mac** costs until
Linux has its own numbers. Each cell is minutes per group of three for
**one** approval kind. Allow the same for tool and file. Do not shorten a
run to fit a reservation.

| Agents behind | Output | Mixed | Continuous |
|---|---:|---:|---:|
| 0 | 0.3 | 0.3 | 1.5 |
| 1 | 0.7 | 2 | 3 |
| 20 | 5 | 32 | 48 |

About 186 minutes for both kinds at those rates, plus setup and calibration.
The earlier 30 to 60 minutes is a budget. Update the estimate from the
first Linux groups. Linux uses FULL without the Mac's fullfsync. No
cross-platform speedup has been assumed. The extrapolation is especially
uncertain for the longest queues, where refusal deliveries add work.

The optimized Mac file sample with twenty agents, 6,000 rows and ten
commands apiece took 12.834, 15.999 and 16.080 seconds respectively,
one round each. The pure output portion from release to request copy was
2.319 seconds. Scale that portion by 36 for a day as an allowance (the
large body occurs only once). Initial admissions cost about 4 ms each.
From release to last answer the two command runs took 3.441 seconds for
200 and 5.610 seconds for 400. Allow about 17 and 14 ms respectively per
command, counting the extra producer in continuous. Output and commands
can be in flight together. Count the longer of those replay estimates
after preparation. The zero continuous case has direct replies at about
13 ms each. These estimates concern elapsed job time, not approval latency.

## Local write calibration

After prepare, `bash crates/workriver/tests/approval.sh writes` runs the
six message cases and two empty-queue controls without command taps.
Each seed gives one warm-up and 201 measured samples. Attachments are
distinct 64 KiB bodies. The held predecessor is a plain message. A cut
lasts through all admissions in that group, then replay drains once.
The caller gets the number first in those two cases. Only the empty
queue returns the final answer directly. Keep the raw microseconds and
the median, nearest-rank p95 and maximum in milliseconds. NOOP reads
observe checkpoint progress and WAL restarts without forcing a flush.
Multiple advances between reads may be indistinguishable.

The control and timed batches are separate. Use a positive difference
only as a rough upper estimate of observation cost subject to batch drift.
A negative difference does not establish a speedup. Neither covers the
open, append and close for every event in the card runs. Do not subtract
these differences from a browser wait.
