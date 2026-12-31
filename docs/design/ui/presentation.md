# Presentation: colour, type, space and states

How everything on the page looks, whatever it shows. The tokens are in
`frontend/web/src/index.css` and `src/next/app/next.css`; what each view holds is in
[page.md](../next/page.md).

## Colour means one thing: the state of a piece of work

| Role | Meaning | Where |
|---|---|---|
| Water (`--water`) | It has flowed: done | Done nodes, lines that have flowed |
| Amber (`--amber`) | Flowing now: someone is on it | Running nodes, the line into them |
| Orange (`--hold`) | Look at this: it cannot be confirmed, cannot complete or cannot be reached | A machine cut off, wherever it is named; a delivery that cannot be confirmed |
| Violet (`--you`) | What waits for you, and where you act | Gates waiting for the user and the line from them to the work they hold up, the count of findings waiting for a decision, the needs-you number, the primary button, a link, the one action a state line offers |
| The ink mark (`--ink`; on the dark left column `--rail-ink`) | What is picked, and focus | The bar of a picked row, a picked node's ring, the file picked in the tree, a switch's picked choice (its text and its line), the focus ring |
| Neutrals | Not started, or just ground | Everything else |

Three things have a channel of their own, never a colour of these:

- **Who raised it** is an icon: an eye for a review, flask for tests. Every review (code,
  security, architecture) has the same eye: which kind it is stands in the node's text
  ("Security review"), so a new kind of review needs a name, not a new icon to learn.
- **What kind of work** is a shape: square corners for implementing, a pill for a review,
  a double frame with sharp corners for a gate (work only the user can do). Design work is
  drawn as implementing with a compass icon; its output is its design note, and it never
  carries the "no tests run" mark. A gate that asks for a decision has a scale icon.
- **Which agent** appears only on the agent's mark. Its colour is derived from the name
  and is used nowhere else.

Added and removed lines are green and red, the convention of every diff viewer, and only
where a diff is drawn. The words that differ inside a changed line take the same hue,
stronger (`--add-gut`, `--del-gut`). Code in the code view is not coloured
by its language (decided 2026-12-11): its text is in the ink, on those tints.

Colours are defined in OKLCH as semantic tokens. A theme remaps the tokens; components
never name a raw colour.

## Type

- One sans family, the system's. Monospace only for ids, paths, commit hashes and code.
- Fixed sizes, about 1.15 apart: 11, 12, 13, 14, 15, 20 px.
- Line heights are whole pixels: 16, 18, 20, 21, 20, 26 px for those sizes. A box made of
  lines is then whole pixels high. A box of half a pixel cannot be scrolled to its last
  pixel (the browser's scroll range rounds the scroller's height), and a virtual list,
  which rounds what it measures, would place its rows off by the fractions.
- Tabular numerals, so columns and line numbers align.

## Space and shape

- Spacing in multiples of 4: 4, 8, 12, 16, 20, 24.
- Radius: 6 for small controls and tree rows, 8 for nodes, 10 for blocks, fully round for
  review nodes, 3 for gates.
- Shadow appears only on hover and selection, meaning "this can be picked" or "this is
  picked".
- A chip (a file, a context, a link, a machine) is one line and never wider than what holds
  it; a list of chips wraps whole chips. A long name in it is shortened in the middle,
  keeping its start and its extension ("2026-11-16-new-acc…source.md"), and cut at the end
  only if even that does not fit; the whole name is in its tooltip and read out by screen
  readers. A long path inside running text (an answer) breaks where it must.
- Pickers are Radix Select in our colours, never the system's menu: on the left column in
  its colours, elsewhere in the page's.

## Lines between tasks

- Into work that is done: water. Into work under way: amber, thicker. From a gate that
  waits for the user to the work it holds up: violet, thicker. Any other: neutral.
- A dashed line is not the main one of what a task comes after. Dashes say nothing else.
- Nothing on a line moves.

## States

Everything that can be picked has: default, hover (a quiet fill), keyboard focus (an ink
ring, 2 px, `--ink`; on the dark left column `--rail-ink`) and selected (the ink mark: on a
row, a straight 2 px bar at its left edge and its title in semibold; on a node, an ink ring
plus shadow). Neither is violet: violet says that something waits for you or that you act
there, and a picked thing does neither. With a branch picked in the key, the nodes and
lines of the others fade.
