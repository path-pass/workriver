# Patches of dependencies

pnpm applies each file here to its package at install (`patchedDependencies` in
`../pnpm-workspace.yaml`; the lock file records the patch's hash). A plain `pnpm install` in
`frontend/web` is the one build path of the page: the daemon embeds that build, and the
desktop client loads the page from the daemon, so neither builds the page another way. If a
patch file is missing or no longer applies, `pnpm install` fails; it is never skipped
silently.

## react-virtuoso@4.18.24.patch

For **react-virtuoso 4.18.24 exactly** (MIT), pinned exactly in `../package.json`. It
changes `dist/index.mjs` only, the file the page's bundler and the tests load
(`dist/index.cjs` is left as it was: nothing here `require`s the package). A diff of 67
lines whose change is 14 lines added and 6 removed, in three places, all on the way rows
are put above the list (a lower `firstItemIndex`, a "prepend"); every other path is the
library's own:

1. **The rows put above take the heights given.** When `firstItemIndex` goes down by `n`
   and `heightEstimates` holds at least `n` heights, rows `0..n-1` take
   `heightEstimates[0..n-1]`; otherwise, as before, each takes the size of the last measured
   range. The heights are those `heightEstimates` holds when the index goes down: the
   library publishes `heightEstimates` after `firstItemIndex` within one render, so they are
   given in a render before (while the list has sizes, the library itself ignores a new
   `heightEstimates`, which is for a first drawing only). The order of the size props is not
   changed: a first mount keeps the library's precedence.
2. **The list moves the view by their sum** (plus the gap) instead of `n` times that last
   size.
3. **No measurement is taken while such a prepend is being put in.** Only a prepend that
   moves the view (its offset, the list's "deviation", not 0) arms it: from then until the
   deviation is back at 0 and the list has drawn again, the item list's measurements are
   dropped. During that time it still shows the old rows under their old indexes, and a
   measurement the list put off to the next animation frame would write the old rows' sizes
   onto the new rows at those indexes. Once it draws the new rows they are measured as
   usual. A prepend with nothing to move (offset 0, e.g. before anything was measured) arms
   nothing.

Why: it was made for the conversation's list, which put each older page of 50 messages
above the view through `firstItemIndex`. Without (1) and (2) the rows came at an estimated
height and the row at the top of the view moved by the difference when they were drawn
(measured on the 60,000-message channel: p95 10.5 px, up to 301 px in WebKit). Without (3) a
page put above while the top rows were drawn got some of the old rows' sizes (seen moving
the view 274 px in WebKit). The conversation's list no longer uses react-virtuoso: it draws
real rows (page.md 7.1, `src/next/chat/hold.ts`). The agent's output
(`src/next/agents/output/Output.tsx`) still puts older pages above through `firstItemIndex`,
without `heightEstimates`: (1) and (2) do not act there, (3) does. Whether the patch is still
needed is open: dropping it needs the output's paging measured without it in both
browsers.

Tests: `src/next/agents/output/virtuoso.test.tsx` fails without the patch (the rows put above and
the list's move) and when the installed or pinned version is not 4.18.24.
`e2e/virtuoso.spec.ts` builds a small page twice, with the installed library and with the
unpatched one (this patch taken back), and runs both in Chromium and WebKit: a first mount
with `fixedItemHeight` and `heightEstimates`, and a hidden list whose index goes down before
anything is measured, then shown, behave as unpatched; a prepend the reader scrolls into
holds the view only with the patch. The chat e2e and perf item 11 check the effect on the
page.

Upstream (read on GitHub without an account, 2026-12-05): related, not this change:
issues #1405 (open, "Preserve scroll position when prepending variable-height items before
initial scroll"), #1538 (open, chained upward compensation after a `firstItemIndex`
prepend), #1230 and #596 (closed, a prepend still jumps); PR #1310 added `heightEstimates`
for the first drawing only; PR #1544 ("preserve the reading anchor during upward size
compensation") appears open. Nothing found on (3). The README welcomes contributions
(CONTRIBUTING.md asks for tests and a changeset); the change has not been offered.

**At an upgrade of react-virtuoso:** pnpm refuses the old patch for a new version. Read the
new version's prepend path (the size system's `unshiftWith` reducer, the handler of
`beforeUnshiftWith` that sets the deviation, and the item list's measurement) and whether it
takes heights for prepended rows by itself (then drop the patch, and this note). Otherwise
make the patch anew (`pnpm patch react-virtuoso@<version>`, edit `dist/index.mjs`, `pnpm
patch-commit <dir>`), change the version in `virtuoso.test.tsx`, and run it,
`e2e/virtuoso.spec.ts`, the chat e2e and perf item 11 in both browsers.
