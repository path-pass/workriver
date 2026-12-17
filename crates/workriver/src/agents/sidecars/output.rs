//! A start is fixed before its instance lock is tried. A later launch
//! may race the commit but can never inherit this start's proof.
use super::{AgentId, Sidecars, hand::Tried, lock};
use workriver_sidecar::file::{Reader, OpenError};

pub(crate) type Start = (AgentId,u32);
pub(crate) type Head = (String,u64);

pub(crate) struct Last {
    pub start: Start,
    // Present if the walk already read this end under the lock.
    pub read: Option<Head>,
    pub confirmed: Option<Head>,
}

impl Sidecars {
    pub(crate) fn output_starts(&self) -> Result<(Vec<Start>,Vec<Start>),String> {
        let owed = self.record()?.owed()?;
        let children = lock(&self.children);
        Ok(owed.into_iter().partition(|s| children.contains_key(s)))
    }

    /// The reader's turn and any lock it took end before the exchange.
    /// A busy hand or lock still allows a read but proves nothing.
    pub(crate) fn output_head(&self, agent: &AgentId) -> anyhow::Result<(bool,Option<Head>)> {
        let dir = self.dir(agent);
        let mut turn = self.exec.hands.read(agent,false);
        let free = match turn.as_mut().map(|t| t.try_lock(&dir)) {
            Some(Tried::Taken) => true,
            Some(Tried::Failed(e)) => anyhow::bail!(e),
            _ => false,
        };
        let path = dir.join("output.sqlite");
        if !path.try_exists()? { return Ok((free,None)) }
        #[cfg(feature = "stand-in")]
        if let Some(tap) = self.gates().output { tap("read"); }
        let reader = match Reader::open(&path) {
            Ok(r) => r,
            Err(OpenError::NotReady) => return Ok((free,None)),
            Err(e) => return Err(e.into()),
        };
        let file = reader.file()?;
        if file.is_empty() { return Ok((free,None)) }
        Ok((free,Some((file,reader.head()?))))
    }

    /// The walk brings its free-lock reads already confirmed. On exit,
    /// take the proof here, after the last complete confirmation.
    pub(crate) fn store_ends(&self, mut proved: Vec<Start>, last: Option<Last>) -> anyhow::Result<()> {
        if let Some(Last { start, read, confirmed }) = last {
            let (free, head) = match read {
                Some(head) => (true,Some(head)),
                None => self.output_head(&start.0)?,
            };
            if free && head.is_none_or(|(file,n)| confirmed.is_some_and(|(f,s)| f==file && s>=n)) {
                proved.push(start);
            }
        }
        if !proved.is_empty() {
            self.record().and_then(|r| r.stored(&proved)).map_err(anyhow::Error::msg)?;
            #[cfg(feature = "stand-in")]
            if let Some(tap) = self.gates().output { tap("stored"); }
        }
        Ok(())
    }
}
