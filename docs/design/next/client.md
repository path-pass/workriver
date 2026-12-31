# next: the desktop client

The main document is [README.md](README.md); the architecture is
[services.md](services.md); the page is [page.md](page.md), whose section 21.6 has the
client's slices (C1 to C3). This file says what the client is, its window and its
settings, the rule that isolates its terminal, and how it is packaged. The window and the
terminal (C1, C2) are built in `frontend/desktop/`; the packages (C3) are not.

Marks as in page.md: **[one-way]**, **[two-way]**, and **OPEN** for what is the user's to
decide (page.md 21.9).

## 1. What it is

- **The client is a window** (the user: «客户端只是窗口。 设定里面可以设置页面服务的URL»). **Its
  settings hold the page service's URL; it loads that URL and shows the page's sign-in
  form, as a browser does** ([services.md](services.md) 4.2). It holds no copy of the page,
  no data and no rule of the product, and it reaches the page service only as a browser
  does. A browser and the client show the same build (decision 138).
- **It runs no workriver command**: not `open`, not `status`, not starting a service. It
  does not look for, check or run the `workriver` executable, signs in by nothing of its
  own, sends no challenge and holds no token. The services are started by the user
  ([services.md](services.md) 10); a page service that cannot be reached is said in the
  client's own text (section 2).
- **Its shell is Tauri 2** (decision 138): on macOS the system's WKWebView. No Electron, no
  second user interface.
- **The page does not know the client exists.** Nothing in `frontend/web` asks whether it
  runs in the client, and the page service has no route, header or setting for it: to the
  page service the client's window is one more signed-in browser (page.md 17, P7 and P8).
- **On another computer than the always-on machine** the URL is the local end of an ssh
  forward the user makes and renews when its authentication expires
  ([services.md](services.md) 12, U25; page.md 21.9, OPEN 9). The client makes no forward.

## 2. The window

`frontend/desktop/` (CLAUDE.md's layout): a Tauri 2 application. There, on a Mac, with the
repository's own node, pnpm and rust (`mise.toml`), `pnpm install --frozen-lockfile`, `pnpm run
vendor` and `pnpm run app` build `workriver.app`, in `src-tauri/target/release/bundle/macos/`,
signed with no certificate (section 5).

| Part | Is |
|---|---|
| The Rust side (`src-tauri/`) | The window, the views, the settings, the pty (section 4). **Its own Cargo workspace, not a member of the repository's**: `cargo test --workspace` and the core's build do not compile Tauri **[two-way]** |
| The view `page` | Loads the URL of the settings. **No capability names this label, and none names a remote address**: nothing in it has a call into the client |
| The view `settings` | The bundled settings document, from the application's own files: the page service's URL, and the text when the page did not load |
| The view `terminal` | The bundled terminal view (section 4), from the application's own files; its bar also carries the text when the page service cannot be reached while the page is loaded |

- **The bundled documents are the client's own text**, in the three languages, in
  dictionaries of their own beside them (the page's dictionaries are the page service's
  files, which the client does not have).
- **The settings.** The URL is the user's: an `http` or `https` address, kept by the
  client and loaded as it is. With none set, the window shows the settings. While the page
  is open they are reached by the client's menu item "Settings" (⌘,), in the menu that
  already holds the terminal's item; the page stays as it is under them. The names of
  buttons and menu items carry no trailing "…" (the user, 2026-12-30). An `http` address of
  another computer is loaded too: `src-tauri/Info.plist` takes the system's refusal off.
- **When the page service cannot be reached** ([services.md](services.md) U25), the client
  says so in its own text, in its three dictionaries: "cannot reach the page service since
  14:02; if the authentication expired, authenticate again" (the time it last answered).
  The client finds it by asking the URL itself, from its own process, every 5 s while the
  window is open. Any answer is one: it asks for the headers alone, and reads no body.
  - **When the page is loaded**, the sentence is shown only in the client's own bar, the
    one along the window's bottom edge (the terminal's bar, below). The page is not
    replaced and not loaded again: it recovers by itself (page.md section 11). A page that was
    cut off as it came (the service went away in between) has nothing that could recover, and is
    white: its document came half, its code did not come, or its own way to the sign-in page
    failed. So when the URL answers and WebKit says that the view is loading nothing, the client
    asks the document that is there, until it once said yes, whether its code ran. A document that
    was never complete, or whose `#root` is still empty 3 s after it was, is loaded again. A page
    that ran, one that WebKit is still loading, however slowly, and a complete one without a
    `#root` are left alone. The answer is the page's own word and does nothing but this. The
    question lends the page's scripts no act of the user's: it is put by a call of WebKit's own,
    and where WebKit does not answer to it nothing is asked (`src-tauri/src/webkit.rs`).
  - **When the page did not load** (at the start, or a load that failed), the window shows
    the settings with the sentence; the client goes on asking by itself and loads the page
    when the URL answers.
- **When the page's own process ends** (a crash, or the system short of memory), the client
  loads the page again: WebKit would leave the view white.
- **A file the page offers** (an attachment) is saved when WebKit says a user's act in the top
  document started it: a link clicked, or the page's button, whose script fetches the bytes
  first. One that a script starts by itself or a frame starts is dropped, and so is one of
  which WebKit does not say. It is saved in the account's Downloads folder, under the last part
  of the name the page gives, without a leading dot, a control character, or a character that
  turns the direction of the text or is not seen (one can make a program look like a ".pdf"),
  numbered when the name is taken, and never over a file. WebKit marks it as downloaded, so that
  the system asks before it opens a program. The client's own bar says for a while which file was
  saved, or that it could not be (`src-tauri/src/download.rs`).
- **A notification of the page is shown by macOS** (`src-tauri/src/notify.rs`), as a browser's is.
  The page uses the web's `Notification` and does not know the client: WebKit asks its host
  application for the permission and hands it what to show, and the client takes the host's part
  by WebKit's own way for one. No script is put into the page, and the page gets no command and no
  message handler by it (section 4).
  - **The permission is macOS's, for the client as a whole.** When the page asks for it, by the
    user's act on its switch, macOS asks the user, once, in the client's name, and the page has the
    answer. After that macOS answers by itself; the user changes it in the system's settings. The
    client reads what macOS says at each start and whenever its window comes to the front, and asks
    the user nothing then: allowed and refused are told to WebKit, and while the user was never
    asked it is told nothing, so that the page may ask. The page has the answer a moment after it
    has the focus. To a document that has not asked, WebKit says `default` of a refusal too.
  - **Only the origin of the URL of the settings has it**, whichever URL that is. A script that
    asks by itself, a frame of another origin and a worker are refused by WebKit.
  - **What passes is plain text**: the title, the body and the tag, half a character in them
    replaced (U+FFFD). No action, no attachment, no address, no sound (the page plays its own). A second one of the same tag takes the place of the
    first; the page's `close()` takes away the one that is there, not one that took its place.
  - **None comes over the client itself**: macOS shows no notification of the application in front
    unless that asks for it, and the client does not. The page makes none while it is in front; with
    the keys in the terminal it is not (`document.hasFocus()` is false), and may.
  - **A click** brings the window forward with the page in it (the settings opened over the page are
    left; a terminal that has the whole window gives the page's place back, with its shell) and
    reaches the page's own `onclick`, which opens the row. It does not take the keys from an open
    terminal: what it opened is then unread until the page has them (page.md 7.1). From one that
    folded by itself with the keys it does. One that an
    earlier run of the client showed, or a document that is gone, only brings the window forward.
  - The functions are WebKit's own, not in its public headers. Each is looked up before any is used:
    where one is missing the page is refused, as WebKit does when no host takes part, and the client
    says so on its standard error. It says there too what macOS refuses. WebKit has no notifications
    for a storage kept in memory.
- **One window, the terminal docked at its bottom** (decision 146: as the AWS console's
  CloudShell). The page is above it. Collapsed, the pane is a thin bar along the window's
  bottom edge with the button that opens it; open, it is full width, with a handle on its
  top edge that is dragged for its height, and the same button (and the client's menu item
  and key, Ctrl+`) collapses it. The bar, the button and the handle are in the `terminal`
  document, which asks for its size by one command (section 4); the client clamps it to the
  window and remembers the height while it runs. Two views in one window are Tauri 2's
  `unstable` feature.
- **PROPOSED, not confirmed** (the manager's reading): a "maximize" that gives the pane
  the whole window and back; one terminal with one shell in the first version, no tabs.
- **Neither the client nor a page takes the keyboard from the user.** The client gives the keys to
  the page or the settings only while the terminal is folded: from an open one, where a password
  may be half typed, they go only by the user's own click or key. Folding it by the menu item, its
  key or the pane's own buttons is such an act: the keys go to what is above it. Where it folds with
  no act of the user's (its document loaded again after its process ended), they stay where they are,
  and a page or settings that come by themselves after that do not take them either; the settings'
  menu item and a click on a notification, which are the user's, do.
  WebKit would give them to a page whose script, or whose load, puts the focus in a field; the client
  switches that off
  (`src-tauri/src/webkit.rs`), and says so on its standard error where WebKit does not answer to
  the switch. And a view the client makes (a page loaded again) does not bring it in front of
  another application.
- **What the user drags over the page is the page's**: its own rows (the order of the to-dos and of
  the intents) and the files its forms take. Tauri takes every drag over a view for itself unless it
  is told not to, and is told so for the view `page` alone. The bundled documents take nothing that is
  dropped, so Tauri's part stays on theirs: a text let go at the terminal's cursor would reach the
  shell without what a paste goes through (section 4, check 7).
  - **What is let go where the page takes nothing changes nothing**, the page's own doing
    ([page.md](page.md) 3.5), on the sign-in page too. The client adds nothing to it: wry answers
    "copy" where WebKit says that nothing takes what is dragged, and WebKit then loads what is let go
    there unless the page refuses it. A page service older than that rule has a link to the page's own
    origin, let go beside a form, come in the page's place; a file and another origin are held back by
    the view's rule for links, below.
- **Settings chosen while the terminal has the whole window** gives the page's place back first,
  so that they are seen; the shell stays.
- **A second start of the client** brings the running window forward and does nothing
  else. The plugin hands its arguments and its directory to the running client, which ignores
  them. **By the framework's single-instance plugin** (the user: «可以»;
  `tauri-plugin-single-instance`, Apache-2.0 OR MIT). On macOS the plugin meets the running
  client at a Unix socket whose path in `/tmp` is fixed by the application's identifier alone:
  another account of the computer could take that path first, and then hear the client's start or
  keep it from starting. So the client gives it a name inside a directory of the account's own
  (`/tmp/dev_workriver_desktop_<uid>`, mode 0700), and starts without the plugin when that
  directory is not this account's alone (`src-tauri/src/instance.rs`, written to one version of
  the plugin, which `Cargo.toml` fixes).
  The client registers no address scheme of its own and opens no link given from outside.
- **A link in the page to another origin** opens in the system's browser **only when the
  user clicked it** in the top document, and only an `http` or `https` one; the `page` view
  stays on its URL's origin, and no view opens a new window. A navigation to another
  origin, or a new window, that a script, a redirect or a frame starts opens nothing. What
  WebKit does not state (the top document, a user's click) counts as neither
  (`src-tauri/src/action.rs`).
- **The `page` view has WebKit's Screen Time off** (`src-tauri/src/webkit.rs`): with it
  on, WebKit's synchronous call for its Screen Time controller could wait for good on the
  main thread when the system stopped launching that extension, and the whole window with
  it. Where WebKit does not answer to the switch, Screen Time stays as WebKit has it and the
  client says so on its standard error.
- **Closing the window or quitting the client stops nothing** but the terminal's shell: the
  services and every agent go on, as they do when a browser tab closes.
- **macOS only, in the first version** (decision 153). On Linux the page is opened in a
  browser.

## 3. Signing in

The page signs in as in any browser: the page service's form, the account's name and
password ([services.md](services.md) 4.2). The window is an origin with its own storage, as
a browser's tab is: its session is its own, ends as any session ends (30 days without use,
a sign-out, a password change), and survives a restart of the services. When the session
ends the page shows its sign-in form; the client does nothing of its own.

## 4. The terminal: its rule (decisions 139, 142) **[one-way]**

The embedded terminal is **a local terminal with the user's own shell**, so that running
a command needs no switch to another terminal program. It has nothing to do with
workriver: workriver starts no agent in it, reads nothing of it, and no service knows it
exists. It is xterm.js with a pty owned by the client's process (decision 139), a plain
login shell, as a terminal application would give; a remote machine is reached by typing
`ssh` in it.

**The rule: a command of the client is reached by one bundled document, in one view, and
by nothing else.** A page is content agents write into (messages, Markdown, diagrams); a
path from it to a shell would be a path from any agent to the user's shell. And what a
shell prints is content too: the far side of an `ssh` writes it.

| Commands | Reached by | Never by |
|---|---|---|
| The settings' one: set the page service's URL | The bundled `settings` document, in the view `settings` | The page; the terminal view; any other document or view |
| The pty's five: open, read, write, resize, close. **The pane's one** (`pane_set`): collapsed, open at a height, or maximized; it moves the two views, answers the pane as it then is, and does nothing else. The client numbers what it says of the pane, an answer or the word of its menu item, and the document drops what comes after a newer | The bundled `terminal` document, in the view `terminal` | The page; the `settings` view; any other document or view |

It holds as these checks, each a test of C2 on the packaged application, each with its
allowed call, which arrives once, and its refused calls, which arrive never:

1. **The view `page` reaches no command.** Tauri 2 puts its call bridge into every view;
   the access list refuses each call from the page by name before any handler. The page's view has
   no message handler either, from the page's first script on: wry's, `ipc`, is taken off as the view
   is made, since a script could end the client by it, and the terminal's shell with it.
2. **A capability names a view; the command checks the document**: its caller's label and
   that the caller's address is that bundled document, and refuses anything else (another
   document, a frame, a redirect, a new window, an address a script changed in place).
3. **The bundled views go nowhere**: no navigation to another address; their content
   policy allows the application's own files only; none opens a window.
4. **The pty's commands carry bytes and a size, never a program**: the account's login
   shell, as a login shell, in the home. One shell at a time, by number: open ends the one
   before, and nothing that did not open the shell reaches it.
5. **Nothing of the pty crosses a socket**: the client listens on no network socket; the one
   socket it listens on is the single instance's (section 2), which carries nothing of the pty.
   The output is read as it is drawn, at most 256 KiB kept unread.
6. **The shell's environment is the client's own with every `WORKRIVER_*` removed**;
   the client adds only `TERM`, `COLORTERM`, `LC_CTYPE` when no locale is set, and `SHELL`
   when there is none.
7. **What the terminal prints changes nothing outside the pane**: no clipboard write or
   read by a program (OSC 52), no link (OSC 8, or an address in text), no title, no window
   operation, a bell makes nothing; the terminal answers only the cursor's position and the
   device's attributes, and only to the shell that asked. Copy and paste are the user's
   own; a paste is bracketed when the program asked, with its own marks taken out first, and
   bracketed or not it loses every control character but tab, newline and carriage return: a
   Ctrl-C in it would leave the bracket, and what follows would run without Return. What is dropped on
   the terminal goes nowhere.
8. **The shell ends with the client and with the pane's close**: when the client is quit, its
   window closed, or the pane closed, hang-up to the foreground group, then, after 1.5 s, KILL;
   what is still there is said. Collapsing keeps the shell. What survives is only what the user
   detached on purpose. A client ended from outside (a signal, a crash) ends nothing itself: its
   terminal closes, the system hangs up, the shell ends, and a program that handles the hang-up
   may outlive it, as in any terminal application.

**How these are tested**: the client's test build (a feature no release has) evaluates a script in
a named view and reports each handler entered; the handlers, capabilities and checks are the
release's own. What would be asked of macOS for a notification, shown and taken away is reported
and not done. A drag is given to the view by AppKit's own calls, with a pasteboard of the test's:
the user's pointer, their drags and the system's pasteboards are not touched. Its window stands
below every other, so that no click of the user's lands in it, and its package (`pnpm run
app:test`) is a background application's (`LSUIElement`, which the release has not), so that the
system does not bring it to the front as it starts. Window tests (`src-tauri/tests/window.rs` and
`terminal.rs`) run that package (`WR_DESKTOP_EXE`), against a page service of their own; they need
a session with a screen and are not in CI, so who changes the client runs them on a Mac.
`src-tauri/tests/pty.rs`, `tests/commands.rs`, the unit tests and `frontend/desktop/tests/` run
without a window, in CI ([code.md](code.md) section 6). A person checks the system's Copy and
Paste keys with the real pasteboard, an input method's candidate window, a drag of the handle and
of a to-do with the mouse, and macOS's part in a notification: its question, the banner, the
click, and the permission after a restart.

- **Libraries**: `@xterm/xterm` 6 with its fit and WebGL add-ons (MIT), `portable-pty` 0.9
  (MIT). Turned down: ghostty-web (80 MiB and 16.5 % of a core idle, against 35 MiB and
  0.01 %), `tauri-plugin-pty` (its `spawn` takes a program and an environment from the
  view: against check 4), Tauri's channel for the output (a failed fetch leaves a gap the
  next messages wait behind for ever). xterm.js's files are copied from `node_modules` at
  build time (`pnpm run vendor`), not committed.
- The page cannot open the pane, type into it or read it. What an agent wants run reaches
  the user as a gate (decision 150, page.md 8.2), and the user copies it.

## 5. Packaging (decision 143)

**Two packages**: the core (the one executable: the services, the sidecar and the command
line, with the page's files inside it), on every machine that runs one of them, and the
client only where a window is wanted. Each upgrades by itself: the client meets the core
at nothing but the page's URL. On the always-on machine the core is a downloaded binary run
by systemd ([services.md](services.md) 10).

**The first client is not signed** with an Apple Developer ID (decision 152): it comes
from workriver's own brew tap, and the system's quarantine is handled when it is
installed. The build signs the whole application ad hoc (`signingIdentity` `-` in
`tauri.conf.json`), which needs no certificate and says nothing of who made it: with the linker's
signature alone the program's name in it is not the application's, and macOS refuses such a program
its notifications. The hardened runtime, which only notarization needs, is off: it would take
permissions from what the user runs in the terminal. C3 leaves the place where signing and
notarization go, and does neither. **No agent asks the user for credentials**, for this or anything.

**PROPOSED, not confirmed** (the manager's reading; page.md 21.9, OPEN 11): the core a
brew formula, the client a cask that depends on it; names chosen at packaging.

## 6. The user's decisions

| # | The user | What it decides here |
|---|---|---|
| 138 | «行，用 Tauri 2» | The client's shell is Tauri 2; the page stays one web build, for the client and a browser |
| 139 | «行» | The embedded terminal is xterm.js with a pty owned by the client's process: a plain login shell (section 4) |
| 140 | «对 我希望是分开» | The page's server and the window are separate: the client loads the page as a browser does |
| 142 | «这两条也可以» | Of its two points, the one that holds: only the client's own bundled terminal document reaches the pty; the page cannot |
| 143 | «brew分成2个，这样远程机器不需要客户端» | Two packages, the client only where a window is wanted |
| 146 | «第一条 a，类似aws console的cloud console» | The terminal is a pane docked at the window's bottom |
| 152 | The user, on signing the client | The first client is not signed |
| 153 | The user, on which systems | The first client is for macOS only |
| U20 | «客户端只是窗口。 设定里面可以设置页面服务的URL» | The client is a window: its settings hold the page service's URL, and it runs no workriver command |
| U25 | «现在的构成是 页面在远程，应用程序在mac，mac到远程的那台机器的ssh的认证本身也会20小时过期»; «a» | The ssh forward is the user's; the client says in its own text when it cannot reach the page service and tries again by itself; it loads the page when the URL answers only if the page did not load |
| — | «a 就是纯粹的一个本地的终端。目的就是执行命令的时候不需要切换到另一个终端程序» | The terminal stays: a local terminal with the user's own shell (section 4) |
| — | «可以» (the client's own checks and single-instance code) | One instance by the framework's single-instance plugin |
