The frames of the sidecar protocol, version 2 (docs/design/next/sidecar.md 3.2 to 3.4), one
frame per file as it travels in a WebSocket text frame. Both sides' tests read them: the
sidecar's (`crates/workriver-sidecar/tests/frames.rs`) and the daemon's.

- `to_daemon/`: what a sidecar sends. Each decodes as a known frame and encodes back to the
  same JSON.
- `from_daemon/`: what a daemon sends. The same.
- `unknown/`: what a version-1 side does not know, and must still handle by 3.2's table: a
  `to_daemon_*` decodes as unknown with its `seq` (the daemon moves its position past it); a
  `from_daemon_*` is ignored (unknown method), recorded and ended "not written: cannot read" (unknown
  or absent `what` of a request whose `action` and `generation` it reads, or an answer of a
  shape it cannot read to a request that is open), read as `close`
  (a `then` that is unknown, not a string, or beside a `reason` or `speaks` it cannot
  read), read with the unknown field ignored, or, for an `owed`, read without the requests
  it cannot read, which are counted for the log; a `give` read without the deliveries whose
  outer part (`id`, `kind`, `order_no`, `no`) it cannot read, counted the same way.
- `give/` and `entry/`: the rule of reading of the delivery frames (3.4): a delivery of a
  kind this build does not have, and one with fields it does not have, are read as they
  came (their entry ends `not_done`, `cannot_read` in the core, never the frame); an entry
  with a `reason` the data service does not have is read with it as text.
