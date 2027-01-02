# Content: Markdown, diagrams, options

What agents wrote, as `frontend/web/src/content/` draws it. All of it is untrusted text;
[security.md](../../security.md), "Shown as text", is the promise to the user. Where each
is shown is in [page.md](../next/page.md).

## Markdown

`Markdown.tsx`: react-markdown with remark-gfm, loaded only when a text is shown (50 kB
gzip, against 24 kB for marked + DOMPurify: chosen because it never puts an HTML string
into the page). Raw HTML is shown as it was written, as code. Every text drawn goes through
`visible` after the parse decoded it. A link is one of the web's (`http:`, `https:`), opened
in a new tab with `noopener noreferrer`; any other address is drawn as its text. An image is
a link to where it points and is never fetched. A table, a diagram or a code block wider than
the text scrolls sideways within its own box.

## Diagrams in Markdown

A ` ```mermaid ` block, wherever Markdown is rendered but in an agent's output (which stays
as written), is drawn as a diagram by mermaid (12; the format agents already write). Loaded
only when a block is shown: the frame's script with mermaid's core, 43 kB gzip, then each
kind of diagram's own chunks (with the first flowchart 214 kB gzip in all, a sequence
diagram 31 kB more; every kind together 1.0 MB gzip, 3.7 MB, on disk and in the binary).
Flowcharts are laid out with dagre, not mermaid 12's default ELK: ELK alone is 1.5 MB (457
kB gzip), so the build leaves its chunk out (an empty module in its place, `vite.config.ts`)
and a block cannot ask for it. The app's bundle grew by 301 bytes (the UI text) and its CSS
by 221 (measured). What mermaid draws is as untrusted as the text:

- Mermaid runs in a frame of its own, made the first time a block is shown, whose page may
  run only its own script and fetch nothing (`default-src 'none'; script-src 'self';
  style-src 'unsafe-inline'`): an image shape's URL, a stylesheet or a font a block asks
  for is refused there, and that block falls back as one mermaid cannot draw.
- Security level `strict` (labels sanitized, a click directive calls nothing) and no HTML
  labels (every label is SVG text). A block changes none of mermaid's settings: before
  mermaid is given it, its front matter and its `%%{…}%%` directives are taken away (one not
  closed to the end of the text, as mermaid reads it; a front matter's title goes too).
  `secure` alone does not hold: it names keys at the top level only, and mermaid also reads
  a nested name written there (a top-level `rankSpacing` of 1 000 000 drew an image
  2 000 142 px tall, as a review found); it stays as a second line. With every size and spacing
  each drawn kind reads written at the top level, in a directive or in front matter, each
  image keeps the size it has without them. Mermaid's own `sandbox` level is not used: its iframe allows top
  navigation by a click and popups, so a `click … href` link would still open, and it does
  not stop what mermaid fetches while drawing (an image shape loads its URL with
  `new Image()` in the page).
- The page gets the SVG text back and shows it only as an image (an `<img>` of a `data:`
  URL): an SVG image runs no script, loads nothing, and its links cannot be clicked.
- The frame shares the page's thread, and mermaid cannot be stopped once it started (a
  timer on that thread does not fire until it is done). So a block is drawn only when its
  text, read without mermaid (`content/diagram/bounds.ts`), shows it cheap enough; any
  other is never handed to mermaid:
  - **Its kind is one drawn**: flowchart (`graph`, `flowchart`), sequence, class, state and
    ER diagrams, by the first word after front matter, directives and comments; the frame
    checks again with mermaid's own `detectType`. Every other kind shows its code: gantt,
    block, packet and some others take numbers that make work no count of statements sees
    (as a review found: a block diagram's `space:20000` held the page 19–26 s, a gantt chart of 70
    tasks of 12 000 days with `excludes weekends` 4.7–6.8 s, a packet's `0-3999999` 0.5–1.8
    s), and the rest were not measured to the bound.
  - **Its size is within the bounds**: at most 10 000 characters, no run without white space
    over 1 000 (mermaid breaks one in time growing with its square: 732 ms for 10 000), and a
    weight of at most 80. The weight counts, statement by statement (lines, or parts between
    `;`), the links (`a & b --> c & d` as every edge it makes), or the things named besides
    a link's ends, at least one; labels, strings and text after a spaced `:` are left out.
    In an ER diagram, each entity declaration with a closed attribute block weighs one.
    Its attributes and closing brace add no weight. The full source still counts towards
    both text bounds, and ER relations and state composites keep their usual weight.
    A link's length (`A ------> B`) costs nothing measurable (10 000 characters of them: 144
    ms at most). Mermaid's own limits (`maxTextSize`, `maxEdges`) are set to the same, and
    what it draws in place of a diagram it refuses (its error diagram, "Maximum text size in
    diagram exceeded") counts as not drawn.
- The kinds and bounds are measured (Chrome for Testing 1217, headless, on the Mac
  workriver runs on; each input in a fresh page, mermaid warmed by a two-node graph, three
  runs): the budget is that the page's 5 ms heartbeat never stops longer than 1 s. At the
  bounds, the worst shape found of each kind drawn, longest stop of the runs (the last measurement;
  the same shapes in an earlier one, on a busier machine, in brackets):
  - flowchart: 320 ms, 78 edges half of them spanning the whole chain, labels up to
    10 000 characters (306–357); the same without labels, as lines, one-line chains or
    `;`-joined: 205–216 (210–264); random and complete graphs, nested subgraphs, long
    links, labels filling 10 000 characters on 80 nodes: 74–203;
  - ER (Mermaid 12.3.0): 378 ms, the heaviest kind, 78 relations plus one entity holding
    attribute lines up to 10 000 characters; 77 relations with 2 attribute blocks: 332–371;
    69 relations with 10 blocks: 289–316; 79 relations alone: 161–180;
  - class: 244 ms, 78 relations of that shape (357–412); namespaces, classes of 8
    members: 30–55;
  - state: 221 ms, 78 transitions of that shape (286–390); composite states nested 14
    deep: 67;
  - sequence: 70 ms, 78 activations; messages, notes, blocks nested 18 deep, messages
    filling 10 000 characters: 33–46.
  The cost of the graph kinds grows with the square of edges that span many ranks: 100 of
  them 0.3–0.7 s, 200 of them 1.6–2.9 s, the 499 of a review's input 24 s, so the weight bound
  sits where the worst is under half the budget, room for a slower machine. In the page
  itself (the app, then the first diagram, mermaid loaded then; production build) the
  heaviest allowed held it for 364 ms (404 in the earlier measurement; both before attribute
  blocks stopped counting in ER, not measured in the page since); every refused block, the
  inputs reviews found too heavy among them, for under 15 ms.
- One diagram is drawn at a time, with a pause between, so many do not hold the page; one
  no longer shown is skipped.
- Until it is drawn the block shows its code as any code block does. A block refused by
  the bounds shows one translated reason above its source. A size refusal gives the
  actual weight, character count or longest word length and the corresponding limit.
  An unsupported kind has its own message. A rendering failure shows Mermaid's diagnostic
  as plain text, including any line number it gives, or a short translated note when
  no diagnostic is available. The diagram is drawn in the page's theme
  (mermaid's `neutral` in light, `dark` in dark) and again when the theme changes; it keeps
  its own size, on the code block's ground, scrolled sideways when wider than the text, as
  code and tables are.

## Options

A gate that asks the user which (`--gate decide` with `--option`) offers its options as data
(`work/options.rs`): 2 to 8, each an id (1 to 32 of `[a-z0-9-]`, unique) and a label (one line
of 1 to 200 characters), and whether picking it needs a note (`--require-note`). A gate
without options is answered `done` or `problem`. The page says "OK" and "Needs changes" for a
test or decide gate, "Done" and "Problem" for a deploy gate.

- **"None of these", on every list.** workriver adds it after the options, so the user can always
  answer outside them. It is not in the record: its id is the reserved `other`,
  refused as an asker's option and accepted as an answer with a note, which says what to do
  instead. Its words are the page's, and so is the last row, "Problem": a result of the gate, not an option.
- **The answer** is the id picked, with a note where the option needs one. A note that shows
  nothing (only spaces, control characters, marks that hide or reorder text) is no note; the
  service (`shows_nothing`) and the form (`showsNothing` in `surface.ts`) both say so.
- **One component draws them**, `content/choice/Choice.tsx` (`ChoiceSurface`, and `Chose` for a
  pick shown), over shadcn's `radio-group`: the options as radio buttons, their labels plain
  text (no Markdown, no links), then, apart by a line, the page's own rows; none picked at first. Its `PickList`
  is the list of a gate without options too. The note, the files and the button under it are the
  form's (`next/intents/detail/GateForm.tsx`).
- **It reads a fixed subset of A2UI v1.0** (`surface.ts`: a ChoicePicker with its options and
  the values that need a note); the page puts
  its gate's options in that form (`next/intents/detail/shapes.ts`). Anything that is not the
  subset's shape shows no options. A2UI's own renderer was turned down: `@a2ui/react` with
  `@a2ui/web_core` 0.15.0 is about 128,588 B gzip for these components against 10,408 B for
  the Radix radio group, and it rejects the 1.0 spec's `@checks`.
