//! Folder persistence.

use crate::db::{new_id, now, with_db, AppResult, Db};
use rusqlite::{params, Row};
use serde::Serialize;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

fn folder_row(row: &Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
    })
}

pub fn list_folders(db: &Db) -> AppResult<Vec<Folder>> {
    with_db(db, |c| {
        let mut s =
            c.prepare("SELECT id,name,created_at FROM folders ORDER BY name COLLATE NOCASE")?;
        let rows = s.query_map([], folder_row)?.collect();
        rows
    })
}

pub fn save_folder(db: &Db, id: Option<String>, name: String) -> AppResult<Folder> {
    if name.trim().is_empty() {
        return Err("Folder name is required".into());
    }
    let id = id.unwrap_or_else(new_id);
    let time = now();
    with_db(db, |c| {
        c.execute("INSERT INTO folders(id,name,created_at) VALUES (?1,?2,?3) ON CONFLICT(id) DO UPDATE SET name=excluded.name", params![id,name.trim(),time])?;
        c.query_row(
            "SELECT id,name,created_at FROM folders WHERE id=?1",
            [&id],
            folder_row,
        )
    })
}

pub fn delete_folder(db: &Db, id: &str) -> AppResult<()> {
    with_db(db, |c| {
        c.execute("DELETE FROM folders WHERE id=?1", [id])?;
        Ok(())
    })
}
