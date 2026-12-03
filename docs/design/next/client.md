# next, revision 3.5: the desktop client

**Status: a design for confirmation (N4). No implementation.** The main document is
[README.md](README.md); the page is [page.md](page.md), whose section 21 has the client's
slices (C1 to C3) and their acceptance. This file says what the client is, what it carries,
how it finds and starts the daemon, the rule that isolates its terminal, and how the two
packages are cut. It follows the user's decisions 138 to 143 (README 3.4) and the research
behind them (the desktop-shell report: measurements of Tauri 2.13, a thin WKWebView shell,
Chrome and GPUI on this page's mock, and a terminal prototype).

Marks as in page.md: **[one-way]**, **[two-way]**, and **OPEN** for what is the user's to
decide (page.md 21.9 has the questions).

## 1. What it is

- **The page server and the UI application are separate** (decision 140). The daemon
  serves the page's files and `/api` from one origin, as it does for a browser. **The
  client is a window that loads that page from the daemon**: it holds no copy of the page,
  no data, no rule of the product, and it reaches the daemon only as a browser does. A
  remote browser and the client show the same build (decision 138).
- **Its shell is Tauri 2** (decision 138): on macOS the system's WKWebView. No Electron, no
  second user interface.
- **It carries three things and no more** (decision 140): the window; the embedded
  terminal (section 4); the abilities of the system a page cannot have (starting the
  service, section 3). Notifications and the sound stay the page's own, through the web
  interfaces, as in a browser (page.md 18): the page asks nothing of the client in N4.
- **The page does not know the client exists.** Nothing in `frontend/web` asks whether it
  runs in the client, and the daemon has no route, header or setting for it. This is the
  consequence of decision 141 (the page gets its data only through `/api`) and of the
  terminal's rule (section 4) taken together, and it is what keeps the two apart.

## 2. The window, and what is bundled

`frontend/desktop/` (CLAUDE.md's layout): a Tauri 2 application.

| Part | Is |
|---|---|
| The Rust side (`src-tauri/`) | The window, the two webviews, the daemon's start (section 3), the pty (section 4). **Its own Cargo workspace, not a member of the repository's**: `cargo test --workspace` and the core's build do not compile Tauri, and the core's lock file takes none of its dependencies **[two-way]** |
| The page's webview, label `page` | Loads `http://127.0.0.1:<port>/` from the daemon. No capability names it or any remote address: **it has no call into the client at all** (section 4, rule 1) |
| The bundled pages | Two small local pages, served from the application's own files (`tauri://localhost`), never from the daemon: **"service not running"** (section 3) and **the terminal view** (section 4). They are the client's own text, in the three languages, in dictionaries of their own beside them (the page's dictionaries are the daemon's files, which the client does not have) |
| The terminal's webview, label `terminal` | Loads the bundled terminal view only |

- **One window.** The page fills it; the terminal is a pane at the window's bottom edge,
  full width, shown and hidden by the client's own menu item and key (Ctrl+`), its height
  dragged and remembered by the client. It is outside the page's three columns, because it
  is not the page's. **OPEN 2**: a pane needs two webviews in one window, which Tauri 2
  offers behind its `unstable` feature; C1's first commit tries it, and the fallback is a
  second window with the same rules.
- **One terminal, one shell** in the first version; no tabs, no panes.
- **A second start of the client** brings the running window forward (Tauri's
  single-instance plugin).
- **Closing the window or quitting the client stops nothing**: the daemon and every agent
  go on, as they do when a browser tab closes ([sidecar.md](sidecar.md): a daemon's stop
  signals no child; the same reasoning one level up). Only the user's own command stops
  the service. The shell of the terminal pane ends with the client (its pty is the
  client's child).
- **macOS first.** A remote machine needs no client (decision 143). Linux (WebKitGTK) is
  not built or tested in N4.

## 3. Finding and starting the daemon (decisions 140, 142)

**Everything the client knows of the daemon it asks of the core's command line**, the
`workriver` executable of the other package: it reads no file of the data directory, holds
no token, and parses no configuration. Three commands are the whole surface between the
two packages **[one-way]** (their names are two-way):

| The client runs | The core answers |
|---|---|
| `workriver status --json` | Whether a daemon runs on this machine's data directory, its port, its version, whether it serves the page now (and the page machine's name when it is another) |
| `workriver open --print` | The page's address with a one-time code that signs this window in (the present `workriver open`'s code: used once, short-lived, never the user's token). The client navigates the `page` webview to it. A browser's session is not borrowed: the window has its own cookie store |
| `workriver serve` | Starts the service (permissions.md L2), detached from the client: its own session, its output to the daemon's log |

- **The executable** is found on the login shell's PATH, the way the daemon finds a
  harness ([sidecar.md](sidecar.md) 2.1), so a core installed by brew is found without a
  setting. Not found: the "service not running" page says so, with the install command to
  copy.
- **At start**: `status`. Running and serving: `open --print`, navigate. Anything else:
  the bundled page "service not running".
- **"Service not running"** shows what `status` said (not running; running and not serving
  the page, with the page machine's name; not installed; a version the client cannot read)
  and one button, **"start the service"** (decision 142). It runs `workriver serve`, then
  asks `status` until the daemon serves or the start has ended; a refusal (this machine
  remembers another page machine, permissions.md L2) is shown in the command's own words,
  with nothing offered beyond it: an emergency and `--keep` are the command line's (L3,
  L4), and the terminal pane is there for them.
- **While the page is open**, a lost connection is the page's own bar (page.md 11). The
  client asks `status` again only when the page's navigation itself fails (the address
  does not answer), and then shows "service not running".
- **No version is compared.** The page comes from the daemon, so page and service are
  always one version; what must stay compatible is the three commands above.

## 4. The terminal: its rule (decisions 139, 142) **[one-way]**

The embedded terminal is **xterm.js with a pty owned by the client's process** (decision
139): a plain login shell, as a terminal application would give. The user pastes commands
there himself; a remote machine is reached by typing `ssh` in it. workriver starts no agent
in it, reads nothing of it, and the daemon does not know it exists.

**The rule: only the client's own bundled terminal view can reach the pty. The page loaded
from the daemon cannot** (decision 142). A page is content agents write into (messages,
Markdown, diagrams); a path from it to a shell would be a path from any agent to the
user's shell. It holds as six checks, each a test of C2 (page.md 21.6):

1. **The `page` webview has no call into the client.** No capability lists a remote
   address, so a document from `http://127.0.0.1` has no IPC at all, whatever script it
   runs. Not "the pty commands are refused to it": nothing is offered to it.
2. **The pty's commands are allowed to the webview labelled `terminal` alone**, by the one
   capability that names them; and each command checks its caller's label again in Rust
   and refuses any other.
3. **The `terminal` webview shows the bundled terminal view and nothing else**: a
   navigation to any other address is refused; its content policy allows the
   application's own files only (no remote script, no connection to any network address,
   the daemon's included).
4. **The commands carry bytes and a size, never a program**: open (no argument: the
   account's login shell, as a login shell, in the user's home), write, resize, close.
   No command takes a program, an argument, an environment or a directory.
5. **Nothing of the pty crosses a socket**: no TCP, no WebSocket, no route of the daemon.
   Its bytes go between the client's process and its own webview, over Tauri's channel.
6. **The shell's environment is the login shell's own.** The client adds nothing of
   workriver's: no token, no `WORKRIVER_USER`, no marker. A `workriver` command typed there
   is whoever the user makes it ([runtime.md](runtime.md) 4.1), as in any terminal.

What follows, and is not a rule of its own: the page cannot open the pane, type into it or
read it. What an agent wants run reaches the user as a message, and the user copies it
(page.md 21.9, OPEN 5).

- **Libraries** (code.md 4.1's rule; the report's numbers): `@xterm/xterm` 6 with its fit
  and WebGL add-ons (MIT; the terminal view alone, 35 MiB idle and 0.01 % of a core idle
  in the prototype), `portable-pty` 0.9 (MIT). Turned down: ghostty-web (80 MiB and 16.5 %
  of a core idle), `tauri-plugin-pty` (its general `spawn` takes a program and an
  environment from the webview: against check 4).
- **Not promised**: a job the user detached from the shell, and what runs on the far side
  of an `ssh`, outlive the pane.

## 5. Packaging (decision 143)

Two packages in workriver's own brew tap. **The core, a formula**: the one executable
(daemon, sidecar and command line) with the page's files inside it; installed on every
machine, a remote one included. **The client, a cask** that depends on the core: the
application bundle with the terminal view and the "service not running" page; installed
only where a window is wanted. Each upgrades by itself, since they meet only at section
3's three commands. Names are chosen at packaging **[two-way]**. Not decided, the user's
(OPEN 7): signing and notarizing the bundle with an Apple Developer ID; without it the
first start on another Mac needs the user's own approval in the system's settings.
