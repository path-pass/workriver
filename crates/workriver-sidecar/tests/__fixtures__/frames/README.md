The frames of the sidecar protocol, version 2 (docs/design/next/sidecar.md 3.2 to 3.4), one
frame per file as it travels in a WebSocket text frame. Both sides' tests read them: the
sidecar's (`crates/workriver-sidecar/tests/frames.rs`) and the daemon's.

- `to_daemon/`: what a sidecar sends. Each decodes as a known frame and encodes back to the
  same JSON.
- `from_daemon/`: what a daemon sends. The same.
- `unknown/`: what a side does not know, and must still handle by 3.2's table: a
  `to_daemon_*` decodes as unknown with its `seq` (the daemon moves its position past it); a
  `from_daemon_*` is ignored (unknown method), read with the unknown field ignored, or, for
  a `refused` whose reason is not text, read as a refusal all the same.
- `give/` and `entry/`: the rule of reading of the delivery frames (3.4): a delivery of a
  kind this build does not have, and one with fields it does not have, are read as they
  came (their entry ends `not_done`, `cannot_read` in the core, never the frame); an entry
  with a `reason` the data service does not have is read with it as text.
