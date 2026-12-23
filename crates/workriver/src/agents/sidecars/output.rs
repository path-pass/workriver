//! A start is fixed before its instance lock is tried. A later launch
//! may race the commit but can never inherit this start's proof.
use super::{AgentId, Sidecars, hand::Tried, lock};
use workriver_sidecar::file::{Reader, OpenError};

pub(crate) type Start = (AgentId,u32);
pub(crate) type Head = (String,u64);

#[derive(Debug)]
pub(crate) struct FileId(pub String);

impl std::fmt::Display for FileId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("cannot read the output head")
    }
}

pub(crate) struct Last {
    pub start: Start,
    pub confirmed: Option<Head>,
}

impl Sidecars {
    pub(crate) fn output_starts(&self) -> Result<(Vec<Start>,Vec<Start>),String> {
        let owed = self.record()?.owed()?;
        let children = lock(&self.children);
        Ok(owed.into_iter().partition(|s| children.contains_key(s)))
    }

    /// The reader's turn and any lock it took end before the exchange.
    /// A later marked launch already excluded this writer, even if the
    /// later writer holds the lock now.
    pub(crate) fn output_head(&self, start: &Start) -> anyhow::Result<(bool,Option<Head>)> {
        let (agent,generation) = start;
        let dir = self.dir(agent);
        let mut turn = self.exec.hands.read(agent,false);
        let free = match turn.as_mut().map(|t| t.try_lock(&dir)) {
            Some(Tried::Taken) => true,
            Some(Tried::Failed(e)) => anyhow::bail!(e),
            _ => self.record().and_then(|r| r.later_start(agent,*generation)).map_err(anyhow::Error::msg)?,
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
        let n = reader.generation_head(*generation)
            .map_err(|e| anyhow::Error::new(e).context(FileId(file.clone())))?;
        Ok((free,Some((file,n))))
    }

    /// A level file needs only the walk's locked read. After sending
    /// pages, check the end under the lock after the last confirmation.
    pub(crate) fn store_ends(&self, mut proved: Vec<Start>, last: Option<Last>) -> anyhow::Result<()> {
        if let Some(Last { start, confirmed }) = last {
            let (free, head) = self.output_head(&start)?;
            if free && head.is_none_or(|(file,n)| n==0 || confirmed.is_some_and(|(f,s)| f==file && s>=n)) {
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
