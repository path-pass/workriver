# next: rows that do not move

Status: a proposal, nothing built. Its rules go into [page.md](page.md) (4, 5.1, 5.3, 6.1, 6.2, 7,
10, 11) before the branch is merged, and this file is removed.

## 1. In one page

A click counts only when press and release land on the same element. On this page the data changes by
itself, rows grow, come, go and change order, and what is under the pointer moves. Three known faults:

1. A click on a line's button is **lost** when a line above it changes height during the press.
2. A click aimed at Close lands on Stop turn, because the buttons' places depend on the state.
3. On the machines, "Remove" in an open "⋯" menu leaves the window when the card above fills in.

**The one rule: nothing the user can press changes its place unless the user acts.** Five rules carry it:

| | Rule | Settles |
|---|---|---|
| R1 | **A row has one height.** It has the same lines in every state; an absent text leaves its line empty, a long one is cut | 1 |
| R2 | **Each act has one place.** An act not offered leaves its place empty; no other act ever stands there | 2 |
| R3 | **A list keeps its rows while it is open.** What arrives waits behind "N new"; what leaves stays in its place, settled; the order is that of the opening | 1 |
| R4 | **What fills in late has its room from the start.** A region of fixed height that scrolls within itself | 3 |
| R5 | **What must move moves only when nothing is pressed.** Only for lists that follow their end | 1, there |

Measured on a drawing of R1 and R2 made from the page's own lines, seven agents, one change of data,
three languages, two widths, Chromium and WebKit: today 16 of 16 rows and buttons compared move; in the
drawing 0 of 35. For R4: today "Remove" moves by 306 to 362 px, out of the window, in every run; in the
drawing by 0.

## 2. How others do it

Read in their documentation on 2026-12-25; **no product was observed in use**.

| Source | Its words | What it gives us |
|---|---|---|
| [web.dev, CLS](https://web.dev/articles/cls) | "A layout shift is only bad if the user isn't expecting it." "Layout shifts that occur within 500 milliseconds of user input will have the hadRecentInput flag set" | The rule itself: only the user's act may move things |
| [web.dev, Optimize CLS](https://web.dev/articles/optimize-cls) | "layout shifts can be avoided by reserving the space for them in the initial layout" | R1, R4 |
| [GitHub Primer, data table](https://primer.style/product/components/data-table/guidelines) | "Ideally, the height of the cell will not change once the data is loaded." "Content truncation is available as a last resort when column widths are set." | R1; a warning on cutting |
| [GitHub Primer, loading](https://primer.style/product/ui-patterns/loading) | "Avoid creating a jarring layout shift when the loaded content replaces the loading indicator." | R4 |
| [IBM Carbon, disabled states](https://carbondesignsystem.com/patterns/disabled-states/) | "In a temporarily disabled scenario the component should never fully disappear from the user's view." | R2; against our empty place |
| [IBM Carbon, overflow content](https://carbondesignsystem.com/patterns/overflow-content/) | "Truncation should not be used on page headers, titles, labels, error messages, validation messages, or notifications." | Against cutting a failure's text |
| [GitLab Pajamas, table](https://design.gitlab.com/components/table/) | "A table row can include additional actions in the far-right column." "These actions should be visible at all times rather than showing on-hover." | R2: a fixed place, always shown |
| [PatternFly (Red Hat), table](https://www.patternfly.org/components/table/design-guidelines) | "If a row includes actions (like an options menu), they should always be placed in the final column." | R2 |
| [Elastic EUI, table layout](https://eui.elastic.co/docs/components/tables/layout-guidelines/) | "Predefined value columns like status badges displaying one of the known values, should set minWidth to fit the longest possible value without truncating." | R1: size for the longest known value |
| [Grafana, live tail](https://grafana.com/docs/grafana/latest/explore/logs-integration/) | "Click Pause to pause live tailing and explore previous logs without interruptions." | R5 |
| [Google Cloud Logging, streaming](https://docs.cloud.google.com/logging/docs/view/streaming-live-tailing) | "Logs continue streaming until you select the scroll bar on the logs panel." | R5: the reader's touch stops the movement |
| [VS Code, status bar](https://code.visualstudio.com/api/ux-guidelines/status-bar) | "When needing to show discreet progress (progress happening in the background), it's recommended to show a Status Bar item" | The connection bar: a strip that is always there |

What they answer to the five questions: **row height**: one per table (Primer, Carbon's fixed sizes).
**Row acts**: a fixed column at the end, always shown. **Long text**: they differ; cut as a last resort,
the whole a step away; not for errors (Carbon). **New rows**: none of these guidelines says; the practice
followed is this page's own, the user's rule of 2026-12-11 for "needs you". **Late content**: its space reserved.

The browser gives no help: it corrects the scroll only for "changes outside of the viewport"
([MDN](https://developer.mozilla.org/en-US/docs/Web/CSS/Guides/Scroll_anchoring/Overview)), in Safari only
from version 27 (MDN's compatibility data).

**Where this design departs from them, and why**
- *An act not offered is not dimmed but absent, its place kept.* Both were drawn. Dimmed, every line
  carries four buttons, two or three of them dead, and the one that works is hard to find.
- *A failure's text is cut in the list.* A reason can be a paragraph; room for it on every line would
  halve the list. The whole text is one act away (3.1).

## 3. The agents list

### 3.1 The line (R1)

Always these four, 113 px at the default width (today 97 to 189):

1. **Name**: mark, name, role, start number, "copy id" on hover. As today.
2. **State**: the state's words in their colour. One line, cut with "…".
3. **One fact, and what waits.** On the left the first that holds, cut with "…"; "+N" when more hold. At
   the right end, in its own place, "N waiting", which opens the waiting list as today.
   The order: the refusal of the user's last act on this line; "may be stuck"; held at an unconfirmed
   message; the machine cut off; its harness cannot be used; its file is older; leftovers; the last stop or
   close; the note; blind.
4. **The acts** (3.2).

**The whole text**: hover or focus on the name shows every fact in full, in today's hint. A click on the
name opens the output, whose head gets a **state block**: every fact in full, the held message as a link,
in a region of fixed height (four lines) that scrolls and takes the focus. For a screen reader nothing is
cut: the line's text is whole, only its drawing is cut; "+N" is read with the facts it stands for.

What changes for the user: the link to the held message moves from the line to the state block, one click
further. Links inside a sentence have no fixed place, since the words before them change.

### 3.2 The acts (R2)

Four places, in this order: **Close, Stop turn, Start again, End processes**. Close first because most
states offer it. When each is offered does not change (page.md 5.3, 10).

- "End its processes" and "End these processes" become one act, **"End processes"**: both open the output,
  where the processes are ended. Japanese "もう一度起動" becomes "再起動". So the four fit on one line at the
  default width in all three languages. Where they do not (en and ja in a narrow window) they take two
  lines on **every** line of the list (141 px): the place never depends on the state.
- All four buttons are always laid out; one not offered is invisible and takes no focus or click. So the
  places need no measured widths and hold in any language.
- **A button that has the press or the focus stays until it loses it**, though no longer offered
  (`:active`, `:focus-visible`; checked in both browsers by mouse and by Space). Its click is sent and
  refused in place, as page.md 10 has it, and the keyboard's focus is never lost.

### 3.3 The list (R3)

- **"live (7) | closed (6)"** at the top, a switch, in place of the fold under the live lines: the closed
  list is no longer pushed by the live one.
- While a list is shown its lines stay. An agent that closes stays, with its state; one that starts waits
  behind **"N new: show it"**, at the right end of that top row, its place kept from the start.
  Showing them, the switch, or opening the view again draws the list anew in its order (teamlead first,
  then by name). The counts change at once.
- The states of the lines shown stay live.

## 4. The machine cards (R1, R4)

- **A card's head has one height**: its name row, one line for the connection, cut. A refused connection
  or command takes that line, with "+N"; the whole is in the open card.
- **The open card's content is a region of fixed height** (380 px drawn; at most 60 % of the window) that
  scrolls within itself. Only the user opens a card, so only the user moves the cards below it.
- **Inside**: the load has fixed room, its failure in the same room; each part's buttons stand in its
  head row, above what grows; output files, without buttons, come last.
- The user's decision that an open menu follows its button stays. Its button no longer moves.

Turned down: reserving each part's height without a region (the number of processes has no bound), and a
list with the card beside it (a larger change of the page, no better against the fault).

## 5. Every other place

Places are those of the survey made before this design; "lost" was measured in both browsers.

| Place | What moved it | Rules | Answer |
|---|---|---|---|
| Left column, projects | the manager's line grows | R1, R3 | The manager's line is one line and one fact, cut |
| Left column, intents | the same; rank; new ones | R1, R3 | The picked row keeps room for one line of note or refusal |
| To-dos; archived to-dos | rows come and go; one or two lines of text | R1, R3 | Two lines for every row; the user's own change is drawn at once |
| Merges | newest above; names wrap | R1, R3 | People cut to one line |
| Project settings, repositories | rows go | R3 | As the list was when the dialog opened |
| Recipients' menu; go to | rows come while open | R3 | As opened; typing draws anew |
| Needs you | a settled row is 10 px lower | R1 | It keeps its rows already; a settled one keeps its height |
| Output, what waits | first in line taken | R3 | A taken row stays, settled, until the list is opened again |
| Title line's machine | the title's length | R2 | The machine at the right end, before the switch |
| Line key | entries grow and wrap | R1 | Entries of one width, cut |
| "Take back" on a message | the words before it | R2 | The button before the words |
| **Conversation; output** | they follow their end | **R5** | Following waits while a button inside is pressed, and catches up at the release |
| **Flow** | a new task lays it out anew | its own | The node under the pointer, else the picked one, keeps its place on the screen; the rest moves around it. New tasks are not held back: the graph is the live picture |
| **Connection bar** | pushes the whole page 26 px | its own | A strip of its height at the foot of the page, always there, empty while all is well (question 3) |

R5 changes a tested rule: `e2e/chat.spec.ts` ("a_pointer_held_on_a_control_in_a_row_…") requires today that
the conversation follows during a press (question 2). R3's rows of a list are one shared piece, the one
"needs you" has today (`useKept`), moved out of it.

**What R3 costs the user**: a list left open for hours is not in its order and holds settled rows, until
"N new" is pressed or the view opened again.

## 6. What it replaces

**The hold of a pressed line (`useHeldWhilePressed`, about 45 lines) is removed.** It did two things:

- It kept the button in place: R1 and R2 do that, and also for the lines above, which it never covered.
- It kept the target: the start and turn the user saw. That is still needed, since turn 8 can begin during
  a press on "Stop turn" of turn 7. The act takes its target when the press begins (pointer or key down).

## 7. How it is held: one test of the rule

One page test, in both browsers, over a table of places: open the place, take the box of every control
(`getBoundingClientRect`, keyed by row and act), change the data without any input, take them again:

- a control in both has the same box, to half a pixel;
- no control stands where another one stood.

A new list is a new row of the table, not a new test. For R5 the same with a control pressed. Boxes, not the
browser's layout-shift entries: those exist only in Chromium (MDN's compatibility data: Firefox and
Safari none). For the agents list this measure was taken of today's page: 16 of 16 moved, so the test
is red there. It has not been written as a test yet.

## 8. What it costs

Estimates, with tests:

| Slice | Files | Lines changed |
|---|---|---|
| 1. The rule's test; the agents list; the state block | `agents/AgentLine.tsx`, `acts.tsx`, `View.tsx`, `line.ts`, `output/Output.tsx`, a shared `kept`; three dictionaries | about 500 |
| 2. The machine cards | `machines/Machines.tsx`, `Card.tsx`, `Load.tsx`, `Processes.tsx` | about 150 |
| 3. The other lists by R1 to R3 | `projects/`, `chat/`, `app/GoTo.tsx`, `attention/Needs.tsx`, `intents/LineKey.tsx` | about 500 |
| 4. Conversation, output, flow, connection bar | `chat/`, `agents/output/`, `intents/Flow.tsx`, `app/` | about 250 |

Slices 1 and 2 settle the three known faults. Tests that change: `e2e/agents.spec.ts` and
`e2e/menus.spec.ts` (what a line shows, the closed fold, the tests of the hold), `agents/view.test.tsx`,
`e2e/manager.spec.ts`, `e2e/machine-states.spec.ts`, and in slice 4 the test named in section 5.

## 9. Questions for the user

1. **A new agent while the list is open**: behind "1 new: show it", or at the end of the list at once?
   *Recommended: behind "1 new"*, as "needs you" does. At the end moves nothing either and shows it
   sooner, but breaks the order.
2. **Conversation and output while a button in them is pressed**: may they wait for the release?
   *Recommended: yes.* Otherwise a click there stays lost whenever something arrives during it.
3. **The connection bar**: a strip of 26 px always kept at the foot, or left as it is?
   *Recommended: the strip.* Left as it is, a click can be lost at the moment the connection goes or comes back.
