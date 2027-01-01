//! A page session's lifetime (services.md 4.2). The same check runs on entry
//! and in the view or unit that acts. Only a page request advances last use.
use super::*;
use std::time::{Duration, SystemTime};

fn stamp(at: SystemTime) -> String {
    humantime::format_rfc3339_millis(at).to_string()
}

fn token<B: AccessStore>(view: &B::View<'_>, given: &str, now: SystemTime) -> Result<Option<Token>, Fault> {
    let cutoff = stamp(now - Duration::from_secs(30 * 86400));
    B::token(O, view, given, &cutoff)
}

/// Check again in the acting view, without renewing the session.
pub fn live_token<B: AccessStore>(view: &B::View<'_>, secret: &str) -> Result<bool, Fault> {
    Ok(token::<B>(view, secret, ids::now())?.is_some_and(|t| t.ended.is_none()))
}

fn checked<B: AccessStore>(view: &B::View<'_>, given: &str, now: SystemTime) -> Result<Token, Error> {
    match token::<B>(view, given, now)? {
        None => Err(Error::NotAuthenticated(Why::new("access.unknown_token", "an unknown token"))),
        Some(Token { ended: Some(reason), .. }) => Err(Error::NotAuthenticated(Why::new("access.token_ended", format!("the token has ended: {reason}")))),
        Some(token) => Ok(token),
    }
}

fn due(token: &Token, now: SystemTime) -> bool {
    token.used_at.as_ref().is_some_and(|used| *used <= stamp(now - Duration::from_secs(3600)))
}

// The first check avoids taking the writer on ordinary reads. Check again
// under the writer, after any concurrent use, sign-out or password change.
fn refresh<B: AccessStore>(b: &B, given: &str) -> Result<(), Error> {
    reaching(b, |unit| {
        let now = ids::now();
        if due(&checked::<B>(B::view(unit), given, now)?, now) {
            b.used(O, unit, given, &stamp(now))?;
        }
        Ok(())
    })
}

fn credential<B: AccessStore>(b: &B, given: &str, page: bool) -> Result<Credential, Error> {
    if !Secret::valid(given) {
        return Err(Error::NotAuthenticated(Why::new("access.not_a_token", "not a token")));
    }
    let token = b.read(|view| checked::<B>(view, given, ids::now()))?;
    if page && due(&token, ids::now()) {
        refresh(b, given)?;
    }
    Ok(Credential(token.bound, Secret(given.to_string())))
}

/// Look up a bearer without counting it as page use (including the upload budget).
pub fn authenticate<B: AccessStore>(b: &B, given: &str) -> Result<Credential, Error> {
    credential(b, given, false)
}

pub(crate) fn page_request<B: AccessStore>(b: &B, given: &str) -> Result<Credential, Error> {
    credential(b, given, true)
}

/// In-process fixtures without a password or a running page.
#[cfg(feature = "stand-in")]
pub fn sign_in<B: AccessStore>(b: &B) -> Result<Secret, Error> {
    reaching(b, |unit| issue_session(b, unit))
}

pub(super) fn issue_session<B: AccessStore>(b: &B, unit: &mut B::Unit<'_>) -> Result<Secret, Error> {
    let secret = Secret::new();
    b.new_session(O, unit, secret.expose(), &stamp(ids::now()))?;
    Ok(secret)
}

/// Sign out only this session.
pub fn sign_out<B: AccessStore>(b: &B, secret: &str) -> Result<bool, Error> {
    reaching(b, |unit| {
        let Some(t) = token::<B>(B::view(unit), secret, ids::now())? else { return Ok(false) };
        if t.bound != Bound::Session {
            return Err(Error::Invalid(Why::new("access.not_a_session", "only a session of the page is signed out")));
        }
        Ok(b.end_session(O, unit, secret, "signed out")?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Sqlite;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    use std::time::{Duration, UNIX_EPOCH};
    use workriver_unit::{Backend, seeded};

    const HOUR: Duration = Duration::from_secs(3600);

    #[test]
    fn day_30_is_too_late() {
        if crate::alone::in_parent() { return }
        let dir = tempfile::tempdir().unwrap();
        let db = Sqlite::open_main(dir.path()).unwrap();
        let start = UNIX_EPOCH + HOUR * 500_000;
        seeded::start(1, start);
        let sessions = [(); 3].map(|_| sign_in(&db).unwrap());
        let end = start + HOUR * (30 * 24);
        let ms = Duration::from_millis(1);
        for (id, now) in sessions.iter().zip([end - ms, end, end + ms]) {
            seeded::set(now);
            let live = now < end;
            assert_eq!(db.read(|v| live_token::<Sqlite>(v, id.expose())).unwrap(), live);
            assert_eq!(authenticate(&db, id.expose()).is_ok(), live);
            assert_eq!(page_request(&db, id.expose()).is_ok(), live);
        }
        seeded::stop();
    }

    #[test]
    fn last_use_once_an_hour() {
        if crate::alone::in_parent() { return }
        let dir = tempfile::tempdir().unwrap();
        let db = Sqlite::open_main(dir.path()).unwrap();
        let start = UNIX_EPOCH + HOUR * 500_000;
        seeded::start(1, start);
        let s = sign_in(&db).unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let commits = count.clone();
        db.on_commit(move |tables, _| {
            if tables.contains(&"session") { commits.fetch_add(1, Ordering::SeqCst); }
        });
        let ms = Duration::from_millis(1);
        for (age, expected) in [(HOUR - ms, 0), (HOUR, 1), (HOUR, 1), (HOUR * 2 - ms, 1), (HOUR * 2 + ms, 2)] {
            seeded::set(start + age);
            // The pre-upload budget and stream checks cannot renew it.
            let before = count.load(Ordering::SeqCst);
            authenticate(&db, s.expose()).unwrap();
            assert!(db.read(|v| live_token::<Sqlite>(v, s.expose())).unwrap());
            assert_eq!(count.load(Ordering::SeqCst), before);
            page_request(&db, s.expose()).unwrap();
            assert_eq!(count.load(Ordering::SeqCst), expected);
        }
        seeded::set(start + HOUR * (30 * 24 + 1));
        assert!(authenticate(&db, s.expose()).is_ok());
        seeded::stop();
    }

    #[test]
    fn late_save_cannot_revive() {
        if crate::alone::in_parent() { return }
        let dir = tempfile::tempdir().unwrap();
        let db = Sqlite::open_main(dir.path()).unwrap();
        let start = UNIX_EPOCH + HOUR * 500_000;
        seeded::start(1, start);
        let a = sign_in(&db).unwrap();
        let b = sign_in(&db).unwrap();
        seeded::set(start + HOUR);
        authenticate(&db, a.expose()).unwrap();
        authenticate(&db, b.expose()).unwrap();
        sign_out(&db, a.expose()).unwrap();
        assert!(matches!(refresh(&db, a.expose()), Err(Error::NotAuthenticated(_))));
        seeded::set(start + HOUR * (30 * 24));
        assert!(matches!(refresh(&db, b.expose()), Err(Error::NotAuthenticated(_))));
        assert!(authenticate(&db, b.expose()).is_err());
        seeded::stop();
    }
}
