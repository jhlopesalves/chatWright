//! Shared state owned by Tauri; domain operations retain their existing locks.

use crate::{attachments, db, generation::Generations};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) db: Arc<db::Db>,
    pub(crate) client: reqwest::Client,
    pub(crate) generations: Arc<Mutex<Generations>>,
    pub(crate) tools: Arc<crate::tools::ToolRegistry>,
    pub(crate) attachments: attachments::Store,
}
