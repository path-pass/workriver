# next, revision 3.5: the desktop client

**Status: a design for confirmation (N4). No implementation.** The main document is
[README.md](README.md); the page is [page.md](page.md), whose section 21 has the client's
slices (C1 to C3) and their acceptance. This file says what the client is, what it carries,
how it finds and starts the daemon, the rule that isolates its terminal, and how the two
packages are cut. It follows the user's decisions 138 to 143 (README 3.4) and the research
behind them (the desktop-shell report: measurements of Tauri 2.13, a thin WKWebView shell,
Chrome and GPUI on this page's mock, and a terminal prototype).

Marks as in page.md: **[one-way]**, **[two-way]**, and **OPEN** for what is the user's to
decide (page.md 21.9 has the questions). Revision 2, after the plan's review: how the
client acts as the user (section 3), which document reaches which command and what the
terminal's output may do (section 4). Revision 3: decision 146 and the pane's one command.

## 1. What it is

- **The page server and the UI application are separate** (decision 140). The daemon
  serves the page's files and `/api` from one origin, as it does for a browser. **The
  client is a window that loads that page from the daemon**: it holds no copy of the page,
  no data, no rule of the product, and it reaches the daemon only as a browser does. A
  remote browser and the client show the same build (decision 138).
- **A remote browser through an ssh forward has a stated limit** (page.md 21.2 rule 2,
  point 4, decided): when the forward ends and the daemon stays up, the session in that
  browser's storage stays valid, and whoever later serves that loopback port on the
  browsing computer can read it. Using it needs the daemon's loopback too, that is, the
  user's own ssh access to that machine, so the token gives nothing more. Sign out before
  dropping a forward on a computer others use. The client's own window is not this case:
  its origin is the daemon's own port on this machine.
- **Its shell is Tauri 2** (decision 138): on macOS the system's WKWebView. No Electron, no
  second user interface.
- **It carries three things and no more** (decision 140): the window; the embedded
  terminal (section 4); the abilities of the system a page cannot have (starting the
  service, section 3). Notifications and the sound stay the page's own, through the web
  interfaces, as in a browser (page.md 18): the page asks nothing of the client in N4.
- **The page does not know the client exists.** Nothing in `frontend/web` asks whether it
  runs in the client, and the daemon has no route, header or setting for it: to the
  daemon the client's window is one more signed-in browser. This is the
  consequence of decision 141 (the page gets its data only through `/api`) and of the
  terminal's rule (section 4) taken together, and it is what keeps the two apart.

## 2. The window, and what is bundled

`frontend/desktop/` (CLAUDE.md's layout): a Tauri 2 application.

| Part | Is |
|---|---|
| The Rust side (`src-tauri/`) | The window, the views, the core's three commands (section 3), the pty (section 4). **Its own Cargo workspace, not a member of the repository's**: `cargo test --workspace` and the core's build do not compile Tauri **[two-way]** |
| The view `page` | Loads the page from the daemon, `http://127.0.0.1:<port>/`. **No capability names this label, and none names a remote address**: nothing in it, the daemon's page or anything else, has a call into the client |
| The view `service` | The bundled page "service not running" (section 3), from the application's own files. It exists only while the daemon's page is not shown: `service` and `page` are never both there |
| The view `terminal` | The bundled terminal view (section 4), from the application's own files |

- **The bundled pages are the client's own text**, in the three languages, in dictionaries
  of their own beside them (the page's dictionaries are the daemon's files, which the
  client does not have).
- **One window, the terminal docked at its bottom** (decision 146: as the AWS console's
  CloudShell). The page is above it. Collapsed, the pane is a thin bar along the window's
  bottom edge with the button that opens it; open, it is full width, with a handle on its
  top edge that is dragged for its height, and the same button (and the client's menu
  item and key, Ctrl+`) collapses it. **The bar, the button and the handle are in the
  `terminal` document**: the page has no call into the client, so they cannot be in the
  page. **The document cannot size its own view, so it asks**: one command, "the pane is
  collapsed, or open at this height" (section 4's table), which the client's Rust side
  clamps to the window and carries out by setting the two views' frames; it remembers the
  height. The menu item and the key do the same without the document. It is outside the
  page's three columns, because it is not the page's.
- **A separate window only if the pane cannot be built** (decision 146): a pane needs two
  views in one window, which Tauri 2 offers behind its `unstable` feature. C1's first
  commit tries it; if it fails, the terminal is a second window with the same rules.
- **PROPOSED, not confirmed** (the manager's reading): a "maximize" that gives the pane
  the whole window and back (a third value of the same command); one terminal with one shell in the first version, no tabs
  for several shells.
- **A second start of the client** brings the running window forward and does nothing
  else: its arguments and its directory are not read and not sent. One client per account:
  the first holds an exclusive lock (`flock`) on `instance.lock` in the client's own
  directory, `~/Library/Application Support/<identifier>`, which only the account may enter
  (made `0700`; a directory another account owns or may enter, or a link, is refused and
  the client does not start; `instance.lock` is opened without following a link or waiting
  and must be a regular file of the account). The holder makes the named pipe `raise`
  beside it anew and opens it for reading at once, before its window is built, so that a
  byte written then waits there for its reader. A second start that finds the lock held
  writes one byte to that pipe (opened without following a link or waiting, written only
  when it is the account's own pipe that only it may read), and ends; while there is no
  pipe or no reader yet, it tries again for at most 5 s **[two-way]** (and takes the lock
  itself if the first ended meanwhile), then says that the running client did not take the
  request, and ends. Not Tauri's single-instance plugin: its endpoint is a socket in `/tmp`
  named by the identifier alone, which another account can take first, and to which a
  second start sends its directory and arguments.
  A test with its own home has its own lock. The client registers no address scheme of its
  own and opens no link given from outside.
- **A link in the page to another origin** opens in the system's browser **only when the
  user clicked it** in the top document, and only an `http` or `https` one; the `page`
  view itself stays on the daemon's origin, and no view opens a new window. A navigation to
  another origin, or a new window, that a script, a redirect or a frame starts opens
  nothing and is refused. What the platform gives for "the user clicked": Tauri 2.13 and
  wry 0.58 pass the client a destination address alone, so the client reads WebKit's own
  description of the navigation (`WKNavigationAction`), by wrapping wry's delegate method
  that receives it (`frontend/desktop/src-tauri/src/action.rs`): the link was activated
  (`navigationType`), by a mouse button (`buttonNumber`), while WebKit processed a user's
  gesture (`_isUserInitiated`), from the top document (`sourceFrame`). The gesture is
  WebKit's own and not in its public headers, and the source frame may be absent (WebKit
  declares it optional). **An unknown is never "the top document" and never "a click"**:
  one function, `action::may`, answers for every effect the page could cause (the browser
  here, the sign-in path and its deadline in section 3), and it answers no to all of them
  when the wrappers are not both in place or the action does not say each fact (no source
  frame, no answer to the gesture). The two wrappers (wry's navigation method and its new
  window's) are looked up before either is replaced, so both are in place or neither
  (another wry). Without them the daemon's page still loads and works on its origin, and
  a load the client starts itself and that fails is still seen (section 3): only what the
  page itself does causes nothing. **What remains**: a script running inside the handling
  of the user's own click (a click handler that changes the link's address, or opens
  another) still counts as that click, as it does in any browser; only addresses the
  user's click started open, and only in the browser, never in the window.
- **The `page` view has WebKit's Screen Time off** (`frontend/desktop/src-tauri/src/webkit.rs`).
  With it on, WebKit asks the system's extension service for its Screen Time controller,
  synchronously on the main thread, when an `http` page appears in a view (the bundled
  views, of the client's own scheme, never ask). Seen on the development Mac: once
  the system stopped launching that extension (every launch of it waited, for every
  program), that call waited behind the extension's launch for good in about half the
  starts, and the whole window with it: no repaint, no event, no answer. Screen Time's
  limits for a website mean nothing for the daemon's page on `127.0.0.1`. The switch is
  WebKit's own feature `ScreenTimeEnabled`, not in its public headers: the client sets it
  on a configuration of its own for the `page` view (storage as wry's: in memory in the test
  build, the default store in a release), only when WebKit answers to it; otherwise Screen
  Time stays as WebKit has it and the client says so on its standard error. Tested by
  `the_page_view_has_no_screen_time_controller` **[two-way]**.
- **Closing the window or quitting the client stops nothing**: the daemon and every agent
  go on, as they do when a browser tab closes ([sidecar.md](sidecar.md): a daemon's stop
  signals no child; the same reasoning one level up), whether the client quit or was
  killed. Only the user's own command stops the service. The shell of the terminal pane
  ends with the client (its pty is the client's child).
- **macOS only, in the first version** (decision 153; the user's own decision, not a
  consequence of decision 143). On Linux the core alone is installed and the page is
  opened in a browser.

## 3. Finding and starting the daemon (decisions 140, 142)

**Everything the client knows of the daemon it asks of the core's command line**, the
`workriver` executable of the other package: it reads no file of the data directory, holds
no token, and parses no configuration. Three commands are the whole surface between the
two packages (their names are two-way; that there are three, and that the surface is
one-way, is the plan's choice, page.md 21.9 item 6):

| The client runs | As | The core answers |
|---|---|---|
| `workriver status --json` | Nobody: no credential is read | What the sign-in page shows to anyone on this machine: whether a daemon runs on the account's data directory, its port, a tag of its start (public, made at each start: it tells two starts on one port apart and proves nothing), its version, whether it serves the page now, and the page machine's name when it is another. Nothing of a project. **A start's record is invalid until that start writes it**: the first thing a start does under the data directory's lock is to remove the record an earlier start left, and it writes its own (port and tag) whole, at once, when it serves; between the two, `status` says the daemon is **starting** (it holds the directory and does not serve yet) and names no port and no tag, never the earlier start's. The client treats it as not yet serving. **Asking never makes a start fail**: `status` learns that a daemon holds the directory without touching the lock a start claims (the holder of that lock also marks the directory itself held, and `status` looks only at that mark), so a client asking while it starts the daemon is never taken for another daemon |
| `workriver open --print` | The user | The page's address with a one-time code that signs this window in (page.md 21.2 rule 2: used once, short-lived, never the user's token), on standard output and nowhere else. The command line sends the user's token only to the listener that proved this start of the daemon, directly and with no proxy (rule 2, point 3). The window is an origin with its own storage, as a browser's tab is: its session is its own, and no browser's is borrowed |
| `workriver serve` | The user (permissions.md L2; at a first start by the order of page.md 21.2 rule 2, point 3: there is no token yet) | Starts the service, detached from the client: its own session, its output to the daemon's log |

**How the client acts as the user** (page.md 21.2 rule 2, point 5). The client is started
from the Dock with nothing of workriver's in its environment, and the command line takes
the user's token only under `WORKRIVER_USER=1` (runtime.md 4.1). So:

- **It builds each command's environment, and never passes on its own.** For a command of
  the core: the login shell's environment (asked of the login shell once, as the daemon
  does for a harness, [sidecar.md](sidecar.md) 2.1), every `WORKRIVER_*` removed, and
  `WORKRIVER_USER=1` added **for `open` and `serve` alone**. For the pty: section 4,
  check 6. The two are built apart; the marker is in no process but those two commands,
  and `serve` consumes it: once it checked it, it removes it (and every other
  `WORKRIVER_*` it was started with) from its own environment before it starts a thread or
  a process, so nothing the daemon starts (the login shell it reads PATH from, a sidecar, a
  harness, or what those start) has it (page.md 21.2 rule 2, point 3; runtime.md 4.1).
- **It never holds the token.** The command line reads it; the client sees one address
  with a code that is spent when the window loads.
- **Which acts run them.** `status` and `open`: the user starting the client, and the
  client's own look after a failed navigation. `serve`: the "start the service" button of
  the `service` view, and nothing else (section 4's table).
- **Two identities are refused.** A client whose own environment has `WORKRIVER_TOKEN`
  was started by an agent's process: it runs no command as the user, and the `service`
  view says so ("started from an agent's shell: open it from the Dock").
- **It loads only the daemon it asked.** The address `open` printed is loaded only when it
  is `http://127.0.0.1:` and the port `status` gave.

**One executable, one data directory.** The executable is found at the client's start,
on the login shell's PATH (so a core installed by brew is found without a setting); its
full path is shown on the `service` view, and the file the PATH names is resolved and
checked again for each of the three commands (below). The client
passes no data directory and no port: the core's own for the account, the same a
terminal's `workriver` uses, so both mean one daemon. Not found: the `service` view says
so, with the install command to copy; "Check again" looks for it again (the login shell
read anew), so a core installed, upgraded or removed since is found without a restart of
the client.

- **Only an executable that only the account, root or an administrator could have
  replaced is run.** The first one on the login shell's PATH is taken with its links
  resolved, and run only when the file is a regular one its owner may run and it and every
  directory above it are owned by the account or by root, and written by nobody else: by
  their modes, none may be written by everyone, and one its group may write only when that
  group is the system's administrators' (`admin`, looked up by name: gid 80 on a Mac); and
  by their extended ACLs (read for the file and each directory; an entry that lets anyone
  but the account, root or `admin` write, append, delete, delete a child, change the ACL or
  the owner refuses it; an ACL that cannot be read refuses it, and says so). The
  administrators' group is accepted because the promised install is Homebrew's (decision
  143), which makes its Cellar and bin group-writable by `admin` (0775), and an
  administrator can already replace anything on the Mac. Otherwise the `service` view
  names it and why, and runs nothing: a later one on PATH is not tried instead, since the
  user's shell would run the first.
- **The executable checked is the executable run.** Before each command the file the PATH
  names is resolved and checked again by the same rule (an upgrade that moved the link is
  followed; a file changed so that it fails, or gone, is not run, and the command says
  why), then opened without following a link or waiting, and the open file's identity
  (device and inode) compared with the one checked; then the checked path is run. **What
  remains**: macOS has no way to run an open file (no `fexecve`), so the exec looks the
  path up once more after the comparison; changing what it finds in that moment needs the
  right to write a directory of the checked chain, which only the account, root or an
  administrator has.
- **A login shell that cannot be read finds nothing.** Its environment is read once at
  the start, between two markers the client prints (a helper the shell's profile started
  and left holding the output does not make it lost: the reading stops at the closing
  marker, then the shell's exit is awaited by the same deadline). When the shell fails, ends
  badly, or does not answer within its limit, the `service` view says so with its words,
  and nothing is looked for: the client's own PATH (the Dock's) is never searched instead.

**The start has one outcome.** Only the core decides who serves: the data directory's
lock (`node`). The client never ends, replaces or takes over a daemon.

| | |
|---|---|
| At the client's start | `status`. Running and serving: `open --print`, and the `page` view loads it. Anything else: the `service` view, with what `status` said (not running; starting, with "Check again"; running and not serving the page, with the page machine's name; not installed; an answer the client cannot read) |
| "Start the service" | `serve`, then `status` again and again until one of the four ends below (a daemon that is starting, this start's or the one it lost to, is waited for), **within one limit from the click** (30 s **[two-way]**). **One clock**: every command of the start (`status`, `serve`, `open`) and the reading of each one's output end at that one deadline; none has a budget of its own. A look (the client's start, "Check again", a sign-in by itself) has one deadline the same way (15 s). A command's output is bounded (64 KiB): more is refused, not cut |
| It serves | `open --print`, the `page` view. This is the end too when **this `serve` lost to another** (the user's own in a terminal, at the same moment): a `serve` that ends because the directory is held is not a failure, the client goes on asking, and the winner's page is what opens |
| `serve` refused | The command's own words (this machine remembers another page machine, L2), with nothing offered beyond them: an emergency and `--keep` are the command line's (L3, L4), and the terminal pane is there for them |
| It runs and does not serve | The page machine's name, as at start |
| The limit passed | "The service did not start in 30 s", the log's path, "try again". Nothing is ended |
| The daemon started again | The window's session ended with the daemon that issued it (page.md 21.2 rule 2, point 4): the page goes to its sign-in path (below), and the client runs `open --print` again and loads it, as at its start, by itself, with no reload by the user |
| While the page is open | A lost connection is the page's own bar (page.md 11). The client asks `status` only when the page goes to its sign-in path or a navigation of the `page` view fails; a daemon that is gone shows the `service` view, **and is not started again by the client**: the user stopped it, or will press the button |

**The sign-in path: the one thing the page can cause in the client [one-way]** (the
manager's answer in C1, 2026-12-04). When the daemon refuses the page's session ("not
authenticated"), the page drops its token and **navigates its top document to `/sign-in`**
of the daemon's origin: a real navigation, not a change of its address by script; that
page says what a browser's user does (run `workriver open`). The client watches the
navigations of the `page` view alone:

- **Only the top document's own navigation counts**: one that targets the view's top
  document and that the top document started, as WebKit says it (section 2, the link to
  another origin: `targetFrame.isMainFrame`, `sourceFrame`). A frame's navigation, or one a
  frame started for the top document, causes nothing, whatever its address; when WebKit
  does not say each fact (the wrappers not both in place, no source frame, no answer to the
  gesture), nothing does (`action::may`, section 2). **A load the client starts itself**
  (the page at its address with a code, at a start, a look or a sign-in) has the same
  deadline, set by the client and not by what WebKit says, so that its failure is seen
  even then, **when it loads a document**: when the view's document is at the address
  already but for its fragment, WebKit changes the fragment alone and loads nothing,
  whoever starts it, so no deadline is set (none would ever be met); the page takes the
  code in that document itself (`hashchange`), and a code it is refused brings it to the
  sign-in path. So the deadline means what it says: a document that did not load.
- Such a navigation on the daemon's exact loopback origin (`http://127.0.0.1:` and the port
  `status` gave) **to exactly the path `/sign-in`**, with no query and no fragment, or one
  that has not finished within 10 s **[two-way]** (the web view reports no failure of its
  own; a change of the fragment alone is no navigation), makes the client ask `status`;
  when a daemon serves, it runs `open --print` (the instance proof decides who gets the
  credential, rule 2) and loads the address, as at its start. When none serves, the
  `service` view, and nothing is started. **The sign-in starts once the sign-in page is the
  view's document** (WebKit commits that navigation), not when the navigation is decided:
  until then the document before it is still shown, and the address with the code, a
  change of its fragment alone there, would reach that document and stop the sign-in
  page's load. A navigation decided after it, or a commit of another address, cancels it.
- **One waiter per page view.** The view's navigations reset one deadline and ask one
  sign-in of a single thread made with the view; a burst of navigations makes no thread,
  and a burst of sign-ins one. **Each decision to change the window is a new generation**,
  taken when it is decided (not when the main thread applies it): it ends the waiter of the
  generation before, a waiter's decision made under a generation no longer current is
  dropped, and the change queued for the main thread carries its generation and is dropped
  there when a later one was decided since. So the `service` view, once decided, is never
  replaced by a sign-in that was under way. Before it changes the window a waiter takes the
  one right to (a start, a look or a sign-in at a time) and checks again that its view is
  still the one shown.
- It carries nothing: the path is fixed, and nothing is read from the address. The same
  path on any other origin (another port, `localhost`) causes nothing: it is not loaded in
  the window, and opens in the system's browser as any other origin's link does.
- It cannot loop: **at most one sign-in by itself in 30 s to one start of the daemon**
  **[two-way]**: a start is its port and the tag `status` gives (section 3's table), so a
  daemon started again, on the same port or another, is signed in to at once. Only a
  sign-in that ran (`open` asked) counts: a look that found no daemon, or could not read
  it, counts nothing. A second refusal right after shows the `service` view with the
  reason ("refused again right after it signed in"), and the client does not try again
  until the user asks.
- **What `open` printed is loaded only in its exact form**: `http://127.0.0.1:<port>/` with
  the port `status` gave, then `#code=` and 64 lowercase hexadecimal digits, and nothing
  else (one closing line end). Anything else is not the daemon's sign-in and is not loaded.

**Until the cutover** the development executable stands for the core (page.md 21.6, C1):
`workriver-next` found on the login shell's PATH, its `status`, `open --print` and `serve`
given `--data` (and `serve` `--port`). Unlike the core's, they need the data directory and
the port, so the client takes them from its own environment, `WORKRIVER_NEXT_DATA` (an
absolute path; without it the `service` view names the setting) and `WORKRIVER_NEXT_PORT`
(0 when not set: the system's port). Both are the stand-in's alone and go at the cutover;
neither reaches any command's environment (they are `WORKRIVER_*`). The stand-in's
`status` has no "running and not serving": the client shows what it has. **Each `serve`
the client starts writes its output to a file of its own** in the client's own log
directory, `~/Library/Logs/<identifier>/serve-<milliseconds since 1970>-<the client's
process>.log`, whose path the `service` view gives; the words it shows are the end of that
file, so they are that start's alone, whatever an earlier `serve` still writes to its own.
The directory is opened without following a link and must be the account's; it is made
`0700` through the open directory when it is not. The file is made new (`0600`; an entry
already there by that name, a link or a pipe included, is refused), opened without
following a link or waiting, and checked through the open file to be a regular file of the
account. **Nothing is rotated or cut** (the smaller of the two choices): a daemon writes its
file for as long as it runs, bounded by its own logging and not by the client, which has
no hold on a writer it does not own. Each start removes the files of earlier starts beyond
the newest 10 **[two-way]**; a daemon still writing one keeps writing to what it opened.
Reading a log for its words opens it the same way and reads only a regular file.

**No version is compared.** The page comes from the daemon, so page and service are
always one version; what must stay compatible is the three commands above.

## 4. The terminal: its rule (decisions 139, 142) **[one-way]**

The embedded terminal is **xterm.js with a pty owned by the client's process** (decision
139): a plain login shell, as a terminal application would give. The user pastes commands
there himself; a remote machine is reached by typing `ssh` in it. workriver starts no agent
in it, reads nothing of it, and the daemon does not know it exists.

**The rule: a command of the client is reached by one bundled document, in one view, and
by nothing else.** A page is content agents write into (messages, Markdown, diagrams); a
path from it to a shell would be a path from any agent to the user's shell. And what a
shell prints is content too: the far side of an `ssh` writes it.

**Everything the client can be asked to do** (the commands the release registers; the client
uses no plugin):

| Commands | Reached by | Never by |
|---|---|---|
| The service's two: ask `status`, run "start the service" | The bundled `service` document, in the view `service` | The daemon's page; the terminal view; any other document or view |
| The pty's five: open, read, write, resize, close (`pty_open`, `pty_read`, `pty_write`, `pty_resize`, `pty_close`). **The pane's one** (`pane_set`): collapsed, open (at a height, or at the height it was last open at), or maximized (it moves the two views in the window and does nothing else: no program, no path, no address) | The bundled `terminal` document, in the view `terminal` | The daemon's page; the `service` view; any other document or view |

It holds as these checks, each a test of C2 on the packaged application (page.md 21.7):

1. **The view `page` reaches no command**: no capability names its label or a remote
   address. The test makes the call from the daemon's page, and it does not arrive.
   **The stated limit**: Tauri 2.13 puts its call bridge (`__TAURI_INTERNALS__`) into every
   view and has no way to make a view without it, so the daemon's page can make calls; its
   access list refuses each, by name ("not allowed"), before any handler. The one call
   Tauri exempts from that list, `plugin:__TAURI_CHANNEL__|fetch`, returns only what was
   queued for a channel of the calling view itself: the page's view has no channel, so it
   gets "data not found" (or "missing channel id header"), and never anything of the
   `service` or `terminal` view (and the client queues nothing on a channel: the shell's
   output is a command's reply, check 5). The test makes each call from the page, the client's
   commands and a plugin's included, requires each to end in its named refusal, and that
   no handler was entered.
2. **A capability names a view; the command checks the document.** One capability gives
   the service's two commands to the label `service`, one the pty's five and the pane's one to `terminal`;
   each command checks again, in Rust, its caller's label **and that the caller's address
   is that bundled document**, and refuses anything else: another bundled document in
   that view, a frame, a document reached by a redirect, a new window, the view's own
   document whose address a script changed in place (which Tauri's access list, knowing only
   the view, lets through to the handler, and the handler refuses).
3. **The bundled views go nowhere**: a navigation to any other address is refused; their
   content policy allows the application's own files only (no remote script, no frame,
   no connection to any network address, the daemon's included); none opens a window.
4. **The pty's commands carry bytes and a size, never a program**: open (a size in cells,
   nothing else: the account's login shell, as a login shell, in the user's home), read (the
   shell's output, or its end), write (bytes), resize (a size), close. No
   command takes a program, an argument, an environment or a directory; a call that carries
   one anyway is answered as if it did not. The shell is `$SHELL` of the client's environment
   when it names a program it may run, else the account's entry in the system's user database,
   started as a login shell (its name with a leading `-`), with the terminal as its
   controlling one, in the home. **One shell at a time**, numbered: open ends the one before,
   and read, write, resize and close name the number open answered, so a document reloaded
   (whose load ends the shell before and collapses the pane) or anything else that did not
   open the shell reaches it by no number. **Open, close and a reload are one sequence**:
   open answers its number at once, in the order the client receives the calls and the
   view's loads, and starts the shell after; a close or a reload that comes after an open
   ends the shell that open makes, even if it starts later, and nothing ended comes back.
   **Until the shell is there** (started and installed under its number), input for that
   number waits in the client for it and a size given to it is kept (the last one), so
   nothing the document sends once it has the number is lost; open's start ending in
   failure, or the number closed, refuses them. A shell that ended before it could be
   installed is never the current one. Replacing a shell ends the one before without
   holding what its waiter needs (the locks are taken in one order: open and close, the
   shell there is, the numbers, a shell's process), and what was left of it is said on the
   standard error as closing says it (check 8).
   **A shell is one generation in the document too**: the open's reply, each read, the input
   waiting to be written and the terminal's replies (check 7) belong to the shell they were
   made for, and what arrives for another is dropped. Its number is nobody's once it is
   ended, and **a shell is signalled only through the client's own handle of it while it is
   not reaped** (the process's number is never kept to signal later): the thread that waits
   for it exists before it is started, reaps it as it exits, and then the shell is no longer
   the current one, whoever asks. Its foreground job is reached through the terminal, never
   by a number kept: the kernel's own call on the client's end of it (`TIOCSIG`) signals the
   terminal's foreground group of that moment.
5. **Nothing of the pty crosses a socket**: no TCP, no WebSocket, no route of the daemon;
   the client listens on nothing. Its bytes go between the client's process and its own
   view as commands' arguments and replies. **The output is read as it is drawn**: the
   document reads (`pty_read`, raw bytes, empty at the end) and reads again only once
   xterm.js has parsed what the last read gave (its write's callback), and the client keeps
   at most 256 KiB of output not yet read (a read of the terminal is kept only once it fits
   with what is kept), reading the terminal no further until the document has taken it, so
   a shell printing fast waits for the pane rather than filling memory. A read that fails
   (the document's, or the client's of the terminal: not the terminal's ordinary hang-up,
   which is its end) ends that shell with a line saying why, in the pane, and the next key
   opens a new one; nothing stalls without a word. Input or a size the client refuses is
   said in the pane the same way ("not sent to the shell"), and what waited behind it is
   dropped with it.
6. **The shell's environment is the client's own with every `WORKRIVER_*` removed**, and
   nothing of workriver's added: no token, no `WORKRIVER_USER`, no marker, whatever the client
   was started with and whatever it gives the core's commands (section 3). **What the client
   sets, the whole list**: `TERM=xterm-256color` and `COLORTERM=truecolor`, always (a
   terminal's type; without it the shell's line editor runs as on a dumb terminal), and
   `LC_CTYPE=UTF-8` only when none of `LC_ALL`, `LC_CTYPE` and `LANG` is set (a client started
   from the Dock has no locale, and the shell would show Chinese and Japanese as escapes; it
   changes no language, as Terminal.app does), and `SHELL` naming the shell it runs, when the
   client's own environment had none (the Dock always gives one): the pty library sets it
   for every program it starts and has no way not to, and `login(1)` gives it to every
   terminal's shell on macOS, so a shell without it would be the odd one. Anything else
   added fails check 6's test, which starts a client without `SHELL` and reads what the
   shell was given before any profile of it ran. A
   `workriver` command typed there is whoever the user makes it (runtime.md 4.1), as in any
   terminal.
7. **What the terminal prints changes nothing outside the pane.** The clipboard is
   written by the user's own copy of a selection and read by the user's own paste, and by
   nothing a program prints (OSC 52: not handled; xterm.js's clipboard add-on is not
   loaded). A title a program sets is not shown. **Links are text in the first version**:
   no hyperlink sequence (OSC 8) and no detected address is made clickable, so nothing
   printed opens anything. A bell makes no sound and no notification. Item by item, as
   built:

   | What a program prints, or the user does | What happens |
   |---|---|
   | OSC 52 (set or ask the clipboard) | Off: the document registers a handler for it that takes it and does nothing; the clipboard add-on is not loaded |
   | OSC 8 (a hyperlink) | Off: taken the same way, so its text is shown as text and is no link; should one ever reach xterm.js's links, their handler does nothing |
   | An address in plain text | Text: the add-on that detects addresses is not loaded |
   | OSC 0, 1, 2 (a title) | Off: taken the same way; the document's title and the window's stay the client's |
   | CSI `t` (window operations and reports) | Off: xterm.js's `windowOptions` are left at their default, all off |
   | What the terminal answers by itself (a report a program asks for, a focus report) | Sent only to the running shell whose output asked, and only these, the least a shell's line editor and a full-screen editor need: the cursor's position (`CSI 6 n`, its answer `CSI row ; col R`) and the device's attributes, primary and secondary (`CSI c`, `CSI > c`). Everything else xterm.js would answer (the device's status, `CSI ? 6 n`, a mode's state, a setting's, a colour's, a focus report) is dropped. They go **the user's input's way**, in order with it, one write at a time, and **at most 1 KiB of them waits** (a reply is a few bytes): beyond that the shell is taking no input, and a reply is dropped, never kept without bound. **Nothing the terminal makes by itself opens a shell**: only the user's input does. xterm.js tells the user's input from its own by its core's event fired before the data; its mouse reports in binary form never carry that event, and are the user's only while the event is there. Were that event gone, nothing typed and no mouse report would count as the user's, and none would reach or open a shell; the paste is the document's own (WebKit's paste event, the user's Paste, below) and still would |
   | A bell | Nothing: xterm.js makes no sound, and nothing listens to its bell |
   | Copy | Only the user's: the system's Copy (⌘C, the menu's Edit ▸ Copy) makes WebKit's copy event, and xterm.js puts the selection on it. The document never writes the clipboard itself |
   | Paste | Only the user's: the system's Paste (⌘V, Edit ▸ Paste) makes WebKit's paste event with the clipboard's text. The document takes that event before xterm.js does, and it makes no paste of its own anywhere, nor reads the clipboard (a script can make a paste event, but no script of this document does, and no other script runs in it). It sends the text as typed (line ends as returns), **bracketed** (`ESC [200~` … `ESC [201~`) when the program asked for it (zsh does at its prompt), **the marks being its own**: every `ESC [200~` and `ESC [201~` in the pasted text is taken out first, again until none is left, so that nothing pasted ends the paste early and is run as typed. A paste of any size is written in pieces of at most 16 KiB, in order, one write at a time |
   | A click on the terminal | Selects text, as in any terminal; no link, nothing opened |
   | An input method's composition (Chinese, Japanese) | The committed text reaches the shell as typed (WebKit's composition, then xterm.js's input) |

8. **The shell ends with the client and with the pane.** Quitting the client, closing its
   window, or the pane's close button (×, which also collapses the pane) ends the shell's
   session: the shell and the job in its terminal's foreground. The client hangs the
   terminal up (`SIGHUP` to its foreground group through `TIOCSIG`, again whenever that
   group changes, so the shell and then what it hands the terminal to get it), and waits a
   bounded time (1.5 s) for the shell to be reaped; what is left it kills (`SIGKILL` to the
   foreground group, the same way, and to the shell through its handle), then closes its end
   of the terminal and waits, within the bound, for every process that still holds the
   terminal to let it go. The hang-up is sent and not left to the closing of the client's
   end: the thread that reads the output holds its own copy of that end, so closing one
   copy hangs nobody up. A job that handles the hang-up to clean up is given the bound to
   finish. When something is still there after all that (a process that left the foreground
   and still holds the terminal), the client says so on its standard error, and closing
   answers the document what is left (`{shell, terminal}`), which the pane says (the shell
   still running after it was killed; a program of it still holding its terminal). Collapsing the pane (its button, the menu item, the
   key) keeps the shell. **What survives is only what the user detached on purpose**: a
   job sent to the background and `disown`ed, or in a session of its own, and what runs on
   the far side of an `ssh`; a `nohup` job left in the foreground is ended after the bound
   like any other. A shell that ends by itself says so in the pane, and the next key opens a
   new one. **The stated limit**: the client killed (`SIGKILL`) neither waits nor kills after
   the bound; the system closes every copy of its end of the terminal with the process, which
   hangs the terminal up, and the kernel sends `SIGHUP` to the shell and the foreground group
   itself. A job that ignores it is then left running.

**How these are tested**: macOS has no WebDriver for its web view, so the client's test
build (a feature no release has) evaluates a script in a named view and tells the test,
on its standard output, each handler entered (a call that arrived, or one its own check
refused); the handlers, the capabilities and the checks are the release's own. The
effect of `serve` is a counter; the pty's is real, a shell of the test's own (its home,
`ZDOTDIR` and `HISTFILE` the test's, so no profile or history of the user's is read). Each
check has its allowed call, which arrives once, and its refused calls, which arrive never:
without the first a test passes on a client that does nothing. The tests are
`frontend/desktop/src-tauri/tests/terminal.rs` (the window) and `tests/commands.rs` (the
registered commands and the capabilities, from their files and from what Tauri's build made
of them), with `the_daemons_page_reaches_no_command` in `tests/window.rs`. The window tests
run the packaged application's executable (`WR_DESKTOP_EXE`: the `.app`'s
`Contents/MacOS/workriver-desktop`, from `pnpm tauri build --debug --features test-hooks
--bundles app`), and the cargo build's own during work; each says which it ran. Without a
window: `tests/pty.rs` (the shell's life: its handle, its reaping, open and close in
sequence, its environment) and `frontend/desktop/tests/terminal.test.mjs` (`pnpm test`: the
document with the vendored xterm.js and stand-ins for the commands: generations, reads and
writes, the paste's marks, the terminal's replies). A click is AppKit's
event sent to the client's window, a down and an up apart as a person's are. **What a test
cannot do here, and a person checks**: the system's Copy and Paste keys through the menu with
the real pasteboard (a test does not touch the user's pasteboard: its copy and paste events
carry their own data, and the pasteboard's change count is read, never what it holds); an
input method's own candidate window and the keys that drive it (the test gives the view the
composition as AppKit does, `setMarkedText` then `insertText`, and checks the shell's bytes);
a drag of the handle with the mouse
(AppKit's drag events sent to a test's window, which is never the key one, are dropped by
WebKit after the press, so the test drags with the document's own pointer events).

**The pane** (section 2, decision 146): the `terminal` document holds the bar (the button
that opens and collapses it, and, open, a button that maximizes it and back and one that
closes it), and the handle on its top edge. **From the close button's click until the pane
is collapsed nothing opens a shell**: the frame an opening pane scheduled to start one does
nothing after a close, and a key typed while the close waits for the last output to be drawn
opens nothing; the user opens the pane again for a new shell. Dragged, the height follows the mouse by the
screen's coordinates (the view itself moves as it grows), asked once a frame, and the pane
ends where the last move put it. The client clamps what is asked: an open pane is at least
the bar and leaves the page's document at least 120 points **seen**; the view at the
window's top has its document inset by what the title bar covers (32 points on macOS 26), so
the page's frame keeps that much more. Maximized, the pane is the window below the title bar,
and the page's frame only what the title bar covers. The height an open pane had (as
clamped, not as asked) is remembered while the client runs. The menu item (View ▸ "Show or Collapse the Terminal",
Ctrl+`) opens it at that height or collapses it without the document, and tells the
document what the pane now is. The pane first opens at 320 points; the shell starts the
first time the pane opens, not before.

What follows, and is not a rule of its own: the page cannot open the pane, type into it or
read it. What an agent wants run reaches the user as a message, and the user copies it
(decision 150: by opening a gate for the user, page.md 8.2).

- **Libraries** (code.md 4.1's rule; the report's numbers): `@xterm/xterm` 6 with its fit
  and WebGL add-ons (MIT; the terminal view alone, 35 MiB idle and 0.01 % of a core idle
  in the prototype), `portable-pty` 0.9 (MIT). Turned down: ghostty-web (80 MiB and 16.5 %
  of a core idle), `tauri-plugin-pty` (its general `spawn` takes a program and an
  environment from the view: against check 4). The three files of xterm.js are copied from
  `node_modules` into `src/vendor/` (`pnpm run vendor`, which `tauri build` runs first; not
  committed); the client's build refuses to start without them. They are served from the
  application's own files, under the same content policy as the other bundled documents.
- **Not promised**: a job the user detached from the shell, and what runs on the far side
  of an `ssh`, outlive the pane.
- **Turned down for the output**: Tauri's channel (`tauri::ipc::Channel`). A message over
  1 KiB is not carried with its event; the document fetches it by a call whose failure the
  channel only logs, so a failed fetch leaves a gap and the next messages wait for it
  forever, and the channel has no way to say "drawn". Reading by a command answers both.

## 5. Packaging (decision 143)

Decided: **two packages**, the core (the one executable: daemon, sidecar and command
line, with the page's files inside it) on every machine, a remote one included, and the
client only where a window is wanted. Each upgrades by itself, since they meet only at
section 3's three commands.

**The first client is not signed** with an Apple Developer ID (decision 152): it comes
from workriver's own brew tap, and the system's quarantine is handled when it is
installed. The user has a developer account, so C3 leaves the place where signing and
notarization go, and does neither. **No agent asks the user for credentials**, for this
or anything.

**PROPOSED, not confirmed** (the manager's reading; page.md 21.9, OPEN 11): the core a
brew formula, the client a cask that depends on it; names chosen at packaging.
