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
(`dist/index.cjs` is left as it was: nothing here `require`s the package). a diff of 82 lines
whose change is 12 lines added and 7 removed, in four places, all on the way rows are put
above the list (a lower
`firstItemIndex`, a "prepend"):

1. **The rows put above take the heights given.** When `firstItemIndex` goes down by `n`
   and `heightEstimates` holds at least `n` heights, rows `0..n-1` take
   `heightEstimates[0..n-1]`; otherwise, as before, each takes the size of the last measured
   range.
2. **The list moves the view by their sum** (plus the gap) instead of `n` times that last size.
3. **`heightEstimates` is published before `firstItemIndex`** when the props change, so the
   prepend sees the heights given with it (before, the props were published in an order
   that put `heightEstimates` after it).
4. **No measurement is taken while a prepend is being put in.** From the render in which
   `firstItemIndex` goes down until the list has drawn itself again without the prepend's
   margin (its "deviation" back at 0), the item list's measurements are dropped. During
   that time it still shows the old rows under their old indexes, and a measurement the
   list put off to the next animation frame would write the old rows' sizes onto the new
   rows at those indexes. Once it draws the new rows they are measured as usual.

Why: the conversation's list (`src/next/chat/Channel.tsx`, page.md "When a page comes
above") puts each older page of 50 messages above the view. Without (1) and (2) the rows
come at an estimated height and the row at the top of the view moves by the difference
when they are drawn (measured on the 60,000-message channel: p95 10.5 px, up to 301 px in
WebKit). Without (4) a page put above while the top rows are drawn gets some of the old rows'
sizes (seen moving the view 274 px in WebKit). The list measures the page's rows itself
before it gives them (drawn hidden at the list's width), so the heights are the real ones.
`heightEstimates` keeps its documented meaning for the first drawing; the patch adds the
prepend.

`src/next/chat/virtuoso.test.tsx` fails without the patch (the rows put above and the
list's move) and when the installed or pinned version is not 4.18.24. The e2e
`the_view_moves_only_by_the_reader_while_a_page_comes_above` (e2e/chat.spec.ts) and perf
item 11 (perf/channel.perf.ts) check the effect in both browsers.

Upstream (read on GitHub without an account, 2026-12-05): related, not this change:
issues #1405 (open, "Preserve scroll position when prepending variable-height items before
initial scroll"), #1538 (open, chained upward compensation after a `firstItemIndex`
prepend), #1230 and #596 (closed, a prepend still jumps); PR #1310 added `heightEstimates`
for the first drawing only; PR #1544 ("preserve the reading anchor during upward size
compensation") appears open. Nothing found on (4). The README welcomes contributions
(CONTRIBUTING.md asks for tests and a changeset); the change has not been offered.

**At an upgrade of react-virtuoso:** pnpm refuses the old patch for a new version. Read the
new version's prepend path (the size system's `unshiftWith` reducer, the handler of
`beforeUnshiftWith` that sets the deviation, the order of the list's optional props, and
the item list's measurement) and whether it takes heights for prepended rows by itself (then
drop the patch, and this note). Otherwise make the patch anew (`pnpm patch
react-virtuoso@<version>`, edit `dist/index.mjs`, `pnpm patch-commit <dir>`), change the
version in `virtuoso.test.tsx`, and run it, the chat e2e and perf item 11 in both browsers.
