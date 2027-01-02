//! The one clock on SQLite's side (page.md 21.3, A0): every module writes a row's time as
//! `strftime('%Y-%m-%dT%H:%M:%fZ', 'now')`. [`install`] replaces that function on a
//! connection by one that answers [`crate::ids::now`], so a seeded run writes the
//! generator's times. Only the generator installs it, on the store's write connection; it
//! answers that one call and refuses any other, so a statement it does not know fails
//! instead of writing a time of another clock.

use rusqlite::functions::FunctionFlags;
use workriver_unit::Fault;

use super::Unit;

/// The format every module writes (SQLite's `%f` is seconds with milliseconds).
const FORMAT: &str = "%Y-%m-%dT%H:%M:%fZ";

/// A time as the modules write it: `2026-01-01T00:00:00.000Z`.
pub fn text(t: std::time::SystemTime) -> String {
    humantime::format_rfc3339_millis(t).to_string()
}

/// Replaces `strftime(format, 'now')` on the unit's connection, the store's one write
/// connection, by [`crate::ids::now`].
pub fn install(u: &Unit<'_>) -> Result<(), Fault> {
    // A statement prepared before keeps the function it was prepared with.
    u.conn().flush_prepared_statement_cache();
    u.conn().create_scalar_function("strftime", 2, FunctionFlags::SQLITE_UTF8, |ctx| {
        let (format, at) = (ctx.get::<String>(0)?, ctx.get::<String>(1)?);
        if format != FORMAT || at != "now" {
            return Err(rusqlite::Error::UserFunctionError(format!("the seeded clock answers only strftime('{FORMAT}', 'now'), not ('{format}', '{at}')").into()));
        }
        Ok(text(crate::ids::now()))
    })
    .map_err(super::fault)
}
