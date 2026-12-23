//! Setting the one account's password (permissions.md A1) and checking it at sign-in.
use std::sync::Arc;
use argon2::{Argon2, PasswordHasher, PasswordVerifier, password_hash};
use subtle::ConstantTimeEq;
use super::{AccessStore, Error, Fault, FaultKind, O, Secret, Why, reaching};

pub(crate) fn check_name(name: &str) -> Result<(), Error> {
    if name.trim().is_empty() || name.contains(char::is_control) {
        return Err(Error::Invalid(Why::new("account.name", "the account name must be nonblank and contain no control characters")));
    }
    Ok(())
}

// Hold the permit in the blocking task even if its requester goes away.
static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

#[cfg(test)]
pub(crate) static VERIFIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn failed() -> Error {
    Fault::new(FaultKind::Unavailable, "could not compute the password hash").into()
}

fn hash(password: &str, #[cfg(test)] hold: Option<tests::Hold>) -> Result<String, Error> {
    let hash = Argon2::default().hash_password(password.as_bytes()).map_err(|_| failed())?;
    #[cfg(test)]
    if let Some(hold) = hold { hold.wait(); }
    Ok(hash.to_string())
}

fn verify(password: &str, hash: &str) -> Result<(), password_hash::Error> {
    #[cfg(test)]
    VERIFIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Argon2::default().verify_password(password.as_bytes(), hash)
}

async fn job<T: Send + 'static>(f: impl FnOnce() -> Result<T, Error> + Send + 'static) -> Result<T, Error> {
    tokio::task::spawn_blocking(f).await.map_err(|_| failed())?
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct PasswordSet {
    pub created: bool,
    pub ended: usize,
}

pub(crate) async fn replace<B: AccessStore + 'static>(b: &Arc<B>, name: &str, password: String) -> Result<PasswordSet, Error> {
    const MINIMUM: usize = 15;
    check_name(name)?;
    if password.chars().count() < MINIMUM {
        return Err(Error::Invalid(Why::new("account.short", format!("the password needs at least {MINIMUM} characters"))));
    }
    let b = b.clone();
    let name = name.to_owned();
    #[cfg(test)]
    let hold = tests::take_hold();
    let permit = SLOT.acquire().await.expect("the password semaphore stays open");
    job(move || {
        let _permit = permit;
        let hash = hash(&password, #[cfg(test)] hold.take())?;
        reaching(&*b, |unit| {
            let account = b.account(O, B::view(unit))?;
            if let Some((current, _)) = &account && current != &name {
                return Err(Error::Invalid(Why::new("account.different",
                    format!("the account is named «{current}»; run the command with that name"))));
            }
            b.save_password(O, unit, &name, &hash)?;
            let ended = b.end_sessions(O, unit, "password changed")?;
            Ok(PasswordSet { created: account.is_none(), ended })
        })
    }).await
}

fn refused() -> Error {
    Error::NotAuthenticated(Why::new("account.credentials", "Check your account name and password."))
}

pub(crate) fn name<B: AccessStore>(b: &B, view: &B::View<'_>) -> Result<String, Error> {
    b.account(O, view)?.map(|(name, _)| name).ok_or_else(refused)
}

pub(crate) async fn login<B: AccessStore>(b: &'static B, name: String, password: String) -> Result<Secret, Error> {
    // Only the local password command may queue. Page traffic cannot get ahead of it.
    let permit = SLOT.try_acquire().map_err(|_| Fault::unavailable(Why::new("account.busy", "Sign-in is busy. Try again.")))?;
    #[cfg(test)]
    let hold = tests::take_hold();
    job(move || {
        let (current, hash) = b.read(|v| b.account(O, v))?.ok_or_else(refused)?;
        let same_name = current.as_bytes().ct_eq(name.as_bytes());
        let result = verify(&password, &hash);
        drop(permit);
        match result {
            Ok(()) if bool::from(same_name) => {}
            Ok(()) | Err(password_hash::Error::PasswordInvalid) => return Err(refused()),
            Err(_) => return Err(failed()),
        }
        #[cfg(test)]
        if let Some(hold) = hold.take() { hold.wait(); }
        reaching(b, |unit| {
            // A reset between verification and this write invalidates the result.
            if !b.account(O, B::view(unit))?.is_some_and(|(_, stored)| stored == hash) {
                return Err(refused());
            }
            super::session::issue_session(b, unit)
        })
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{authenticate, sign_in, store::{Change, Port}};
    use crate::store::Sqlite;
    use argon2::{Argon2, PasswordHash, PasswordVerifier};
    use std::sync::atomic::Ordering::Relaxed;
    use workriver_unit::Backend;

    const FIFTEEN: &str = " 四五六七八九十 abcde ";

    use tokio::sync::oneshot;

    pub(super) struct Hold {
        reached: oneshot::Sender<std::thread::ThreadId>,
        resume: oneshot::Receiver<()>,
    }

    impl Hold {
        pub(super) fn wait(self) {
            self.reached.send(std::thread::current().id()).unwrap();
            let _ = self.resume.blocking_recv();
        }
    }

    // Only this operation takes the hold, even when other tests hash in parallel.
    tokio::task_local! {
        static AFTER_HASH: std::cell::Cell<Option<Hold>>;
    }

    pub(super) fn take_hold() -> std::cell::Cell<Option<Hold>> {
        AFTER_HASH.try_with(std::cell::Cell::take).ok().flatten().into()
    }

    fn db() -> (tempfile::TempDir, Arc<Sqlite>) {
        let dir = tempfile::tempdir().unwrap();
        let db = Sqlite::open_main(dir.path()).unwrap();
        (dir, Arc::new(db))
    }

    fn credentials() -> Error {
        Error::NotAuthenticated(Why::new("account.credentials", "Check your account name and password."))
    }

    #[tokio::test]
    async fn wrong_credentials_never_issue() {
        if crate::alone::in_parent() { return }
        let (_dir, db) = db();
        let b: &'static Sqlite = Box::leak(Box::new(db.clone()));
        let attempt = |name: &str, password: &str| login(b, name.into(), password.into());
        assert_eq!(attempt("case", FIFTEEN).await.unwrap_err(), credentials());
        assert_eq!(VERIFIES.load(Relaxed), 0);
        replace(&db, "case", FIFTEEN.into()).await.unwrap();
        let writes = db.writes.load(Relaxed);
        assert_eq!(attempt("Case", FIFTEEN).await.unwrap_err(), credentials());
        assert_eq!(VERIFIES.load(Relaxed), 1);
        assert_eq!(attempt("case", FIFTEEN.trim()).await.unwrap_err(), credentials());
        assert_eq!(VERIFIES.load(Relaxed), 2);
        assert_eq!(db.writes.load(Relaxed), writes);
        let session = attempt("case", FIFTEEN).await.unwrap();
        assert_eq!(VERIFIES.load(Relaxed), 3);
        assert!(authenticate(b, session.expose()).is_ok());
    }

    #[tokio::test]
    async fn busy_login_never_queues_ahead_of_reset() {
        if crate::alone::in_parent() { return }
        let (_dir, db) = db();
        let b: &'static Sqlite = Box::leak(Box::new(db.clone()));
        replace(&db, "case", FIFTEEN.into()).await.unwrap();
        let slot = SLOT.try_acquire().unwrap();
        tokio::select! {
            biased;
            answer = login(b, "case".into(), FIFTEEN.into()) => {
                assert!(matches!(answer, Err(Error::Fault(f)) if f.kind == FaultKind::Unavailable
                    && f.reason().is_some_and(|why| why.code() == "account.busy")));
            }
            _ = std::future::ready(()) => panic!("login waited for a password slot"),
        }
        assert_eq!(VERIFIES.load(Relaxed), 0);
        let reset = replace(&db, "case", FIFTEEN.into());
        tokio::pin!(reset);
        tokio::select! {
            biased;
            _ = &mut reset => panic!("the local reset must wait for a slot"),
            _ = std::future::ready(()) => drop(slot),
        }
        assert_eq!(reset.await.unwrap().ended, 0);
    }

    #[tokio::test]
    async fn reset_wins_against_pending_login() {
        if crate::alone::in_parent() { return }
        let (_dir, db) = db();
        let b: &'static Sqlite = Box::leak(Box::new(db.clone()));
        replace(&db, "case", FIFTEEN.into()).await.unwrap();
        let writes = db.writes.load(Relaxed);
        let (reached, verified) = oneshot::channel();
        let (release, resume) = oneshot::channel();
        let operation = AFTER_HASH.scope(Some(Hold { reached, resume }).into(), login(b, "case".into(), FIFTEEN.into()));
        let (result, ()) = tokio::join!(operation, async {
            assert_ne!(verified.await.expect("verification held"), std::thread::current().id());
            assert_eq!(VERIFIES.load(Relaxed), 1);
            assert_eq!(db.writes.load(Relaxed), writes, "verification inside writer");
            assert_eq!(SLOT.available_permits(), 1);
            // Even the same password has a new salt. Only the exact verified hash may issue.
            assert_eq!(replace(&db, "case", FIFTEEN.into()).await.unwrap().ended, 0);
            release.send(()).unwrap();
        });
        assert_eq!(result.unwrap_err(), credentials());
        assert_eq!(replace(&db, "case", FIFTEEN.into()).await.unwrap().ended, 0);
    }

    #[tokio::test]
    async fn same_password_two_salts() {
        let (_dir, db) = db();
        let mut first = None;
        for _ in 0..2 {
            replace(&db, "case", FIFTEEN.into()).await.unwrap();
            let (_, hash) = db.read(|v| db.account(O, v)).unwrap().unwrap();
            assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
            let parsed = PasswordHash::new(&hash).unwrap();
            assert_eq!(parsed.hash.as_ref().unwrap().len(), 32);
            let salt = parsed.salt.as_ref().unwrap();
            assert!(salt.len() >= 16);
            assert!(first.as_ref() != Some(salt));
            assert!(Argon2::default().verify_password(FIFTEEN.as_bytes(), &parsed).is_ok());
            assert!(Argon2::default().verify_password(FIFTEEN.trim().as_bytes(), &parsed).is_err());
            first = parsed.salt;
        }
    }

    #[tokio::test]
    async fn hash_does_not_hold_writer() {
        let (_dir, db) = db();
        let (reached, hashed) = oneshot::channel();
        let (release, resume) = oneshot::channel();
        let operation = AFTER_HASH.scope(Some(Hold { reached, resume }).into(), replace(&db, "case", FIFTEEN.into()));
        let (result, session) = tokio::join!(operation, async {
            assert_ne!(hashed.await.expect("hash held"), std::thread::current().id());
            assert!(SLOT.try_acquire().is_err());
            // The counter advances on entry to the writer, before its closure.
            assert_eq!(db.writes.load(std::sync::atomic::Ordering::Relaxed), 0, "hash inside writer");
            let session = sign_in(&*db).unwrap();
            assert!(authenticate(&*db, session.expose()).is_ok());
            release.send(()).unwrap();
            session
        });
        assert_eq!(result.unwrap().ended, 1);
        assert!(authenticate(&*db, session.expose()).is_err());
    }

    #[tokio::test]
    async fn one_account_no_rename() {
        let (_dir, db) = db();
        let (a, b) = tokio::join!(
            replace(&db, " É ", FIFTEEN.into()),
            replace(&db, " é ", FIFTEEN.into()),
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let name = if a.is_ok() { " É " } else { " é " };
        let (stored, hash) = db.read(|v| db.account(O, v)).unwrap().unwrap();
        assert_eq!(stored, name);
        let session = sign_in(&*db).unwrap();
        for other in [name.trim(), " E\u{301} ", " e\u{301} "] {
            assert!(matches!(replace(&db, other, FIFTEEN.into()).await,
                Err(Error::Invalid(why)) if why.text() == format!("the account is named «{name}»; run the command with that name")));
        }
        assert!(db.read(|v| db.account(O, v)).unwrap().unwrap().1 == hash);
        assert!(authenticate(&*db, session.expose()).is_ok());
        replace(&db, name, FIFTEEN.into()).await.unwrap();
        assert!(authenticate(&*db, session.expose()).is_err());
    }

    #[tokio::test]
    async fn name_and_password_characters() {
        let (_dir, db) = db();
        for name in ["", " \u{3000}", "ab\n", "\u{7f}c"] {
            assert!(matches!(replace(&db, name, FIFTEEN.into()).await, Err(Error::Invalid(_))));
        }
        assert_eq!(FIFTEEN.chars().count(), 15);
        assert!(matches!(replace(&db, "case", FIFTEEN[1..].into()).await, Err(Error::Invalid(_))));
        replace(&db, "case", FIFTEEN.into()).await.unwrap();
    }

    #[tokio::test]
    async fn paused_work_still_allows_account_and_session() {
        let (_dir, db) = db();
        db.write(|u| {
            db.change_access(O, u, Change::Ahead(crate::ids::MachineId::parse("0193a000-0000-7000-8000-00000000000a").unwrap(), Why::new("test.ahead", "paused")));
            Ok::<_, Fault>(())
        }).unwrap();
        assert!(db.write(|_| Ok::<_, Fault>(())).is_err());
        let s = sign_in(&*db).unwrap();
        replace(&db, "case", FIFTEEN.into()).await.unwrap();
        assert!(authenticate(&*db, s.expose()).is_err());
        assert!(db.read(|v| db.account(O, v)).unwrap().is_some());
    }
}
