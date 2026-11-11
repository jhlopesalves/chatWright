//! Minimal snapshot exchange boundary; revisions are opaque transport tokens.
use crate::db::{
    portable::{self, PortableConversation},
    AppResult, Db,
};

pub(super) struct Snapshot {
    pub data: PortableConversation,
    pub revision: String,
}

pub(super) trait SnapshotTransport {
    fn fetch(
        &self,
        id: &str,
    ) -> impl std::future::Future<Output = AppResult<Option<Snapshot>>> + Send;
    fn publish(
        &self,
        data: &PortableConversation,
        revision: Option<&str>,
    ) -> impl std::future::Future<Output = AppResult<bool>> + Send;
}

/// SQLite remains authoritative during failures. Re-export after each network
/// round so new local additions are retained; apply rechecks under its DB lock.
/// A remote commit followed by a local failure is safe to retry, not atomic
/// across devices. We deliberately make no distributed-transaction claim.
pub(super) async fn synchronise(
    db: &Db,
    transport: &(impl SnapshotTransport + Sync),
    id: &str,
) -> AppResult<PortableConversation> {
    for _ in 0..4 {
        let remote = transport.fetch(id).await?;
        let local = portable::export(db, id)?;
        let merged = match (&local, &remote) {
            (Some(a), Some(b)) => a.merge(&b.data)?,
            (Some(a), None) => a.clone(),
            (None, Some(b)) => b.data.clone(),
            (None, None) => {
                return Err("No synthetic conversation exists locally or remotely".into())
            }
        };
        if remote
            .as_ref()
            .is_none_or(|snapshot| snapshot.data != merged)
            && !transport
                .publish(&merged, remote.as_ref().map(|s| s.revision.as_str()))
                .await?
        {
            continue;
        }
        let applied = portable::apply(db, &merged)?;
        if applied == merged {
            return Ok(applied);
        }
    }
    Err("Concurrent changes exceeded retry limit; local changes retained, retry explicitly".into())
}
