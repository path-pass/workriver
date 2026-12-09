The frames of the sidecar protocol, version 2 (docs/design/next/sidecar.md 3.2 to 3.4), one
frame per file as it travels in a WebSocket text frame. Both sides' tests read them: the
sidecar's (`crates/workriver-sidecar/tests/frames.rs`) and the daemon's.

- `to_daemon/`: what a sidecar sends. Each decodes as a known frame and encodes back to the
  same JSON.
- `from_daemon/`: what a daemon sends. The same.
- `undecodable/`: frames of no build of this protocol (a method or a value it does not
  have, a `refused` whose reason is not text, a `give` whose outer part does not parse, a
  `closed` whose outcome lacks its three lists):
  each does not decode on its side (3.2), and a side that meets one ends its connection.
- `other_protocol/`: a `hello` of another protocol (999) that does not decode as this
  build's: its protocol is read by itself first, and it is refused `protocol` (3.2).
- `give/` and `entry/`: the rule of reading of the delivery frames (3.4): a delivery of a
  kind this build does not have, and one with fields it does not have, are read as they
  came (their entry ends `not_done`, `cannot_read` in the core, never the frame); an entry
  with a `reason` the data service does not have is read with it as text.
