# workriver design

The principles of the page, `frontend/web/`. The page itself, view by view, is
[docs/design/next/page.md](docs/design/next/page.md) and, for a task's panel,
[task-panel.md](docs/design/next/task-panel.md). Read this file and the section of the part
you change before changing anything in `frontend/`.

## Use scene

One developer at a desk, with many agents at work on one or more machines. They look at the
page many times a day, for tens of seconds to a few minutes each time. It is a tool, not a
showcase: finding things at a glance comes first.

Light and dark both ship and follow the system. The dark theme is composed on its own, not
an inversion of the light one.

## Principles

- **Colour means a state**, one thing each. It never tells lines, kinds or people apart;
  shape, icon and an agent's mark do.
- **Do not say in text what the interface shows**, and do not repeat what another part of the
  screen already shows. One thing has one place.
- **Layout holds in English, Chinese and Japanese.** English labels are longer, Chinese and
  Japanese ones are denser.
- **Every commit is accounted for.** One that names no task is shown as such, a gap to close,
  not a kind of work.
- **Code is a file tree**, folder by folder, beside its diff. It is not a dependency graph and
  has no lines between files.
- **A finding's reason is three fields**: the problem, what happens if it is left, and where
  (file paths, no code). Work that answers a finding names it and carries no reason of its own.
- **What an agent wrote is content**: drawn as text, never run.

## Where the rules are

| File | What it holds |
|---|---|
| [docs/design/next/page.md](docs/design/next/page.md) | Every view: the columns, an intent's flow, code and agents, conversations, cards, states, keyboard, narrow widths, the page's text |
| [docs/design/next/task-panel.md](docs/design/next/task-panel.md) | A task's panel |
| [docs/design/next/client.md](docs/design/next/client.md) | The desktop client |
| [docs/design/ui/presentation.md](docs/design/ui/presentation.md) | Colour, type, space and shape, the lines of the flow, picked and focused |
| [docs/design/ui/content.md](docs/design/ui/content.md) | Markdown, diagrams and options, as `frontend/web/src/content/` draws them |

The old page (`frontend/web/src/` outside `next/` and the shared folders) is to be removed
and has no rules here. Nothing is added to it.
