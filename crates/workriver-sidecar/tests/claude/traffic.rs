/// The three variables the rig sets and the product does not: without the third the CLI calls
/// `/api/hello` on the base URL and then tries to leave the machine (r8).
pub const RIG: [(&str, &str); 3] = [
    ("DISABLE_AUTOUPDATER", "1"),
    ("DISABLE_TELEMETRY", "1"),
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
];

// Only a live Claude whole path uses the product's ordinary background traffic.
// The stand-in cannot serve /api/hello. Keep the older broker rounds unchanged.
pub fn overrides(direct: bool, live: bool, harness: &str) -> &'static [(&'static str, &'static str)] {
    if direct && live && harness == "claude" { &[] } else { &RIG }
}
