//! Local attachment ownership. Only registered UUID-named files can enter requests.
use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read, Write},
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{AnimationDecoder, ImageDecoder, ImageFormat, ImageReader};
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{
    db::{self, AppResult, Db, Message, Model},
    providers::visible_history,
};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub max_count: usize,
    pub max_file_bytes: u64,
    pub max_combined_bytes: u64,
    pub max_text_bytes: u64,
    pub max_extraction_bytes: usize,
    pub chunk_bytes: usize,
    pub max_image_pixels: u64,
}

pub fn limits() -> &'static Limits {
    static LIMITS: OnceLock<Limits> = OnceLock::new();
    LIMITS.get_or_init(|| {
        serde_json::from_str(include_str!("../../src/lib/attachment-limits.json"))
            .expect("valid attachment limits")
    })
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub original_name: String,
    pub mime_type: String,
    pub kind: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub created_at: String,
    #[serde(skip_serializing)]
    pub storage_name: String,
    #[serde(skip_serializing)]
    pub staged: bool,
}

pub(crate) const COLUMNS: &str = "a.id,a.original_name,a.mime_type,a.kind,a.size_bytes,a.sha256,a.created_at,a.storage_name,a.staged";
pub(crate) fn row(r: &Row<'_>) -> rusqlite::Result<Attachment> {
    Ok(Attachment {
        id: r.get(0)?,
        original_name: r.get(1)?,
        mime_type: r.get(2)?,
        kind: r.get(3)?,
        size_bytes: r.get(4)?,
        sha256: r.get(5)?,
        created_at: r.get(6)?,
        storage_name: r.get(7)?,
        staged: r.get(8)?,
    })
}
pub fn get(db: &Db, id: &str) -> AppResult<Attachment> {
    db::with_db(db, |c| {
        c.query_row(
            &format!("SELECT {COLUMNS} FROM attachments a WHERE a.id=?1"),
            [id],
            row,
        )
    })
}
pub fn message_attachments(c: &Connection, message: &str) -> rusqlite::Result<Vec<Attachment>> {
    let mut s = c.prepare(&format!("SELECT {COLUMNS} FROM attachments a JOIN message_attachments ma ON ma.attachment_id=a.id WHERE ma.message_id=?1 ORDER BY ma.position"))?;
    let records = s.query_map([message], row)?.collect();
    records
}

/// The extension is an allow-list; signatures/UTF-8 are checked after transfer.
pub fn file_type(name: &str) -> AppResult<(&'static str, &'static str)> {
    if name.is_empty()
        || name.len() > 255
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err("Invalid attachment filename".into());
    }
    #[derive(Deserialize)]
    struct FileType {
        kind: String,
        mime: String,
    }
    static TYPES: OnceLock<HashMap<String, FileType>> = OnceLock::new();
    let types = TYPES.get_or_init(|| {
        serde_json::from_str(include_str!("../../src/lib/attachment-types.json"))
            .expect("valid attachment types")
    });
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    types.get(&extension).map(|t|(t.kind.as_str(),t.mime.as_str())).ok_or_else(||"Unsupported attachment extension. Use a supported text/source, Office, PDF or image file.".into())
}

pub fn is_office(kind: &str) -> bool {
    matches!(kind, "document" | "spreadsheet" | "presentation")
}

/// Persisted extraction belongs to the immutable original hash. Missing or
/// obsolete extraction fails explicitly rather than silently reparsing history.
pub fn extracted_text(db: &Db, id: &str) -> AppResult<String> {
    db::with_db(db, |c| {
        c.query_row("SELECT text FROM attachment_extractions WHERE attachment_id=?1 AND extractor_version=1",[id],|r|r.get(0))
    })
}

struct Upload {
    name: String,
    expected: u64,
    written: u64,
    file: fs::File,
    touched: Instant,
}
pub struct Store {
    root: PathBuf,
    uploads: Mutex<HashMap<String, Upload>>,
}

impl Store {
    pub fn new(root: PathBuf) -> AppResult<Self> {
        fs::create_dir_all(root.join("staging")).map_err(|e| e.to_string())?;
        Ok(Self {
            root,
            uploads: Mutex::new(HashMap::new()),
        })
    }

    fn path(&self, id: &str, suffix: &str) -> AppResult<PathBuf> {
        if uuid::Uuid::parse_str(id).is_err() || id.len() != 36 || id != id.to_ascii_lowercase() {
            return Err("Invalid attachment storage identity".into());
        }
        Ok(self.root.join(format!("{id}{suffix}")))
    }

    pub fn begin(&self, name: String, size: u64) -> AppResult<String> {
        let (kind, _) = file_type(&name)?;
        if size > limits().max_file_bytes || (kind == "text" && size > limits().max_text_bytes) {
            return Err(format!(
                "{name} exceeds Personal Chat's {} attachment limit",
                if kind == "text" {
                    "2 MiB text"
                } else {
                    "10 MiB"
                }
            ));
        }
        let mut uploads = self.uploads.lock().map_err(|_| "Attachment state failed")?;
        uploads.retain(|id, upload| {
            if upload.touched.elapsed() < Duration::from_secs(1800) {
                return true;
            }
            if let Err(e) = fs::remove_file(self.root.join("staging").join(id)) {
                eprintln!("Abandoned upload cleanup failed: {e}");
            }
            false
        });
        if uploads.len() >= limits().max_count
            || uploads.values().map(|u| u.expected).sum::<u64>() + size
                > limits().max_combined_bytes
        {
            return Err("Too many pending uploads or more than 20 MiB combined".into());
        }
        let id = db::new_id();
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.root.join("staging").join(&id))
            .map_err(|e| e.to_string())?;
        uploads.insert(
            id.clone(),
            Upload {
                name,
                expected: size,
                written: 0,
                file,
                touched: Instant::now(),
            },
        );
        Ok(id)
    }

    pub fn append(&self, id: &str, bytes: &[u8]) -> AppResult<()> {
        let mut uploads = self.uploads.lock().map_err(|_| "Attachment state failed")?;
        let upload = uploads
            .get_mut(id)
            .ok_or("Attachment upload no longer exists")?;
        if bytes.len() > limits().chunk_bytes
            || upload.written + bytes.len() as u64 > upload.expected
        {
            return Err("Attachment upload exceeds its declared size or chunk limit".into());
        }
        upload
            .file
            .write_all(bytes)
            .map_err(|e| format!("Could not store attachment: {e}"))?;
        upload.written += bytes.len() as u64;
        upload.touched = Instant::now();
        Ok(())
    }

    pub fn abort(&self, id: &str) -> AppResult<()> {
        let removed = self
            .uploads
            .lock()
            .map_err(|_| "Attachment state failed")?
            .remove(id);
        if removed.is_some() {
            fs::remove_file(self.root.join("staging").join(id)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn finish(&self, db: &Db, id: &str) -> AppResult<Attachment> {
        let upload = self
            .uploads
            .lock()
            .map_err(|_| "Attachment state failed")?
            .remove(id)
            .ok_or("Attachment upload no longer exists")?;
        let part = self.root.join("staging").join(id);
        let result = (|| {
            if upload.written != upload.expected {
                return Err("Attachment was not completely read. Select the file again.".into());
            }
            upload.file.sync_all().map_err(|e| e.to_string())?;
            drop(upload.file);
            let bytes = fs::read(&part).map_err(|e| e.to_string())?;
            let (kind, mime) = file_type(&upload.name)?;
            let extraction = if is_office(kind) {
                Some(crate::extraction::extract(&upload.name, &bytes)?)
            } else {
                None
            };
            let thumbnail = if extraction.is_some() {
                None
            } else {
                validate_bytes(kind, mime, &bytes)?
            };
            let stored = self.path(id, "")?;
            fs::rename(&part, &stored).map_err(|e| e.to_string())?;
            if let Some(thumbnail) = thumbnail {
                fs::write(self.path(id, ".thumb.png")?, thumbnail).map_err(|e| e.to_string())?;
            }
            let mut connection = db.lock().map_err(|_| "Database lock failed")?;
            let tx = connection.transaction().map_err(|e| e.to_string())?;
            (|| -> rusqlite::Result<()> {
                tx.execute("INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at) VALUES (?1,?2,?3,?4,?1,?5,?6,?7)", params![id,upload.name,mime,kind,bytes.len() as u64,format!("{:x}",Sha256::digest(&bytes)),db::now()])?;
                if let Some(extraction) = &extraction {
                    tx.execute("INSERT INTO attachment_extractions(attachment_id,extractor,extractor_version,text,metadata_json,created_at) VALUES (?1,?2,1,?3,?4,?5)",params![id,extraction.extractor,extraction.text,extraction.metadata.to_string(),db::now()])?;
                }
                Ok(())
            })().map_err(|e|e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            drop(connection);
            get(db, id)
        })();
        if result.is_err() {
            for path in [part, self.path(id, "")?, self.path(id, ".thumb.png")?] {
                if let Err(e) = fs::remove_file(path) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        eprintln!("Failed upload cleanup: {e}");
                    }
                }
            }
        }
        result
    }

    pub fn read(&self, attachment: &Attachment) -> AppResult<Vec<u8>> {
        if attachment.storage_name != attachment.id
            || attachment.size_bytes > limits().max_file_bytes
        {
            return Err("Invalid attachment storage metadata".into());
        }
        let path = self.path(&attachment.id, "")?;
        let meta = fs::symlink_metadata(&path).map_err(|_| {
            format!(
                "{} is missing from local attachment storage",
                attachment.original_name
            )
        })?;
        if !meta.is_file() || meta.file_type().is_symlink() || meta.len() != attachment.size_bytes {
            return Err("Attachment file has changed or has unsafe storage".into());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(limits().max_file_bytes + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if format!("{:x}", Sha256::digest(&bytes)) != attachment.sha256 {
            return Err(format!(
                "{} failed its integrity check",
                attachment.original_name
            ));
        }
        let (kind, mime) = file_type(&attachment.original_name)?;
        if kind != attachment.kind || mime != attachment.mime_type {
            return Err("Invalid attachment type metadata".into());
        }
        Ok(bytes)
    }

    pub fn image_url(&self, db: &Db, id: &str, thumbnail: bool) -> AppResult<String> {
        let attachment = get(db, id)?;
        if attachment.kind != "image" {
            return Err("Only image attachments have previews".into());
        }
        if thumbnail {
            let path = self.path(id, ".thumb.png")?;
            let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > 512_000 {
                return Err("Invalid thumbnail storage".into());
            }
            Ok(format!(
                "data:image/png;base64,{}",
                STANDARD.encode(fs::read(path).map_err(|e| e.to_string())?)
            ))
        } else {
            Ok(format!(
                "data:{};base64,{}",
                attachment.mime_type,
                STANDARD.encode(self.read(&attachment)?)
            ))
        }
    }

    /// Remove metadata atomically before best-effort physical cleanup. Holding the
    /// DB lock through cleanup prevents a concurrent commit/branch from racing GC.
    pub fn cleanup(&self, db: &Db, include_staged: bool) -> AppResult<()> {
        let mut connection = db.lock().map_err(|_| "Database lock failed")?;
        let tx = connection.transaction().map_err(|e| e.to_string())?;
        let records = {
            let mut stmt = tx.prepare("SELECT id FROM attachments a WHERE (?1 OR staged=0) AND NOT EXISTS(SELECT 1 FROM message_attachments ma WHERE ma.attachment_id=a.id)").map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([include_staged], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| e.to_string())?;
            rows
        };
        for id in &records {
            tx.execute("DELETE FROM attachments WHERE id=?1", [id])
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        for id in &records {
            self.remove_files(id);
        }
        Ok(())
    }

    pub fn discard(&self, db: &Db, ids: &[String]) -> AppResult<()> {
        db::with_db(db, |c| {
            for id in ids {
                c.execute("UPDATE attachments SET staged=0 WHERE id=?1 AND staged=1 AND NOT EXISTS(SELECT 1 FROM message_attachments WHERE attachment_id=?1)", [id])?;
            }
            Ok(())
        })?;
        self.cleanup(db, false)
    }

    fn remove_files(&self, id: &str) {
        for suffix in ["", ".thumb.png"] {
            if let Ok(path) = self.path(id, suffix) {
                if let Err(e) = fs::remove_file(path) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        eprintln!("Attachment cleanup failed for {id}: {e}");
                    }
                }
            }
        }
    }

    /// Drafts are session-only. On restart discard incomplete uploads and any
    /// file whose metadata did not survive a crash; referenced files stay intact.
    pub fn startup_cleanup(&self, db: &Db) -> AppResult<()> {
        self.cleanup(db, true)?;
        for entry in fs::read_dir(self.root.join("staging")).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_type().map_err(|e| e.to_string())?.is_file() {
                fs::remove_file(entry.path()).map_err(|e| e.to_string())?;
            }
        }
        let registered = db::with_db(db, |c| {
            let mut stmt = c.prepare("SELECT id FROM attachments")?;
            let ids = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(ids)
        })?;
        for entry in fs::read_dir(&self.root).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".thumb.png").unwrap_or(&name);
            if uuid::Uuid::parse_str(id).is_ok() && !registered.iter().any(|known| known == id) {
                self.remove_files(id);
            }
        }
        Ok(())
    }
}

fn validate_bytes(kind: &str, mime: &str, bytes: &[u8]) -> AppResult<Option<Vec<u8>>> {
    if kind == "text" {
        if bytes.len() as u64 > limits().max_text_bytes
            || std::str::from_utf8(bytes).is_err()
            || bytes.contains(&0)
        {
            return Err(
                "Text attachments must be UTF-8 without NUL bytes and at most 2 MiB".into(),
            );
        }
        return Ok(None);
    }
    if kind == "pdf" {
        if !bytes.starts_with(b"%PDF-") {
            return Err("The selected file is not a recognised PDF".into());
        }
        return Ok(None);
    }
    let format = image::guess_format(bytes).map_err(|_| "Unreadable image attachment")?;
    let expected = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::WebP,
        "image/gif" => ImageFormat::Gif,
        _ => return Err("Unsupported image type".into()),
    };
    if format != expected {
        return Err("Image content does not match its filename/type".into());
    }
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| "Unreadable image attachment")?;
    if width as u64 * height as u64 > limits().max_image_pixels {
        return Err("Image exceeds the 40 megapixel attachment limit".into());
    }
    if format == ImageFormat::Gif {
        let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
            .map_err(|_| "Unreadable GIF")?;
        // GifDecoder defaults to unlimited allocation. Apply bounds before
        // checking animation, and release the first frame before reading another.
        let mut bounds = image::Limits::default();
        bounds.max_alloc = Some(limits().max_image_pixels * 8);
        decoder
            .set_limits(bounds)
            .map_err(|_| "GIF exceeds image decoding limits")?;
        let mut frames = decoder.into_frames();
        if frames
            .next()
            .transpose()
            .map_err(|_| "Unreadable GIF")?
            .is_none()
        {
            return Err("Unreadable GIF".into());
        }
        if frames
            .next()
            .transpose()
            .map_err(|_| "Unreadable GIF")?
            .is_some()
        {
            return Err("Animated GIF attachments are not supported".into());
        }
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut bounds = image::Limits::default();
    bounds.max_alloc = Some(limits().max_image_pixels * 8);
    reader.limits(bounds);
    let image = reader.decode().map_err(|_| "Unreadable image attachment")?;
    let mut thumbnail = Cursor::new(Vec::new());
    image
        .thumbnail(320, 320)
        .write_to(&mut thumbnail, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(Some(thumbnail.into_inner()))
}

/// Linking staged IDs is part of the message transaction. Existing committed
/// IDs may only be shared through branching, never through a forged composer ID.
pub fn link(c: &Connection, message_id: &str, ids: &[String]) -> AppResult<()> {
    if ids.len() > limits().max_count {
        return Err("Too many attachments (maximum 8)".into());
    }
    let mut total = 0;
    for (position, id) in ids.iter().enumerate() {
        let size: u64 = c
            .query_row(
                "SELECT size_bytes FROM attachments WHERE id=?1 AND staged=1",
                [id],
                |r| r.get(0),
            )
            .map_err(|_| "Attachment is not a staged input")?;
        total += size;
        if total > limits().max_combined_bytes {
            return Err("Attachments exceed 20 MiB combined".into());
        }
        c.execute(
            "INSERT INTO message_attachments(message_id,attachment_id,position) VALUES (?1,?2,?3)",
            params![message_id, id, position],
        )
        .map_err(|e| e.to_string())?;
        c.execute("UPDATE attachments SET staged=0 WHERE id=?1", [id])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Check the whole visible history before reading bytes or committing a draft.
pub fn validate_modalities(
    provider: &str,
    model: Option<&Model>,
    history: &[Message],
) -> AppResult<()> {
    for attachment in visible_history(history).flat_map(|m| &m.attachments) {
        let modality = match attachment.kind.as_str() {
            "text" | "document" | "spreadsheet" | "presentation" => continue,
            "image" => "image",
            "pdf" if provider == "openrouter" => continue,
            "pdf" => "file",
            _ => return Err("Invalid attachment kind".into()),
        };
        let inputs = model.and_then(|m| m.metadata["inputModalities"].as_array());
        let known = inputs.is_some();
        if !inputs.is_some_and(|items| items.iter().any(|value| value == modality)) {
            return Err(format!("This conversation contains {modality} input ({}), but the selected model's {modality}-input capability is {}. Choose a compatible model.",attachment.original_name, if known { "unsupported" } else { "not verified" }));
        }
    }
    Ok(())
}

fn text_label(attachment: &Attachment) -> String {
    format!(
        "Attached user {}: {}\nThe next text part is {}.",
        if attachment.kind == "text" {
            "file"
        } else {
            &attachment.kind
        },
        attachment.original_name,
        if attachment.kind == "text" {
            "this file's contents"
        } else {
            "the complete locally extracted contents"
        }
    )
}

/// Two bounded queries per preparation, independent of file/message count.
/// Read lengths first so highly compressed workbooks cannot collectively force
/// a large allocation before the conservative model-context guard rejects them.
fn history_extractions(
    db: &Db,
    history: &[Message],
    model: Option<&Model>,
    instructions: &str,
    reserved_output: u64,
    total: u64,
) -> AppResult<HashMap<String, String>> {
    let ids: std::collections::BTreeSet<_> = visible_history(history)
        .flat_map(|m| &m.attachments)
        .filter(|a| is_office(&a.kind))
        .map(|a| a.id.as_str())
        .collect();
    let selection = serde_json::to_string(&ids).map_err(|e| e.to_string())?;
    let lengths: HashMap<String, u64> = if ids.is_empty() {
        HashMap::new()
    } else {
        db::with_db(db, |c| {
            let mut stmt=c.prepare("SELECT attachment_id,length(CAST(text AS BLOB)) FROM attachment_extractions WHERE extractor_version=1 AND attachment_id IN (SELECT value FROM json_each(?1))")?;
            let result = stmt
                .query_map([&selection], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect();
            result
        })?
    };
    let mut text_bytes = instructions.len() as u64;
    for message in visible_history(history) {
        text_bytes = text_bytes.saturating_add(message.content.len() as u64);
        for attachment in &message.attachments {
            let size = if attachment.kind == "text" {
                attachment.size_bytes
            } else if is_office(&attachment.kind) {
                *lengths.get(&attachment.id).ok_or(
                    "Missing or obsolete local Office extraction; select the original file again",
                )?
            } else {
                continue;
            };
            text_bytes = text_bytes
                .saturating_add(size)
                .saturating_add(text_label(attachment).len() as u64);
        }
    }
    // UTF-8 bytes conservatively bound ordinary byte-based text tokens; binary
    // image/PDF tokens remain provider-specific, as in the existing preflight.
    if total > 0 {
        let available = model.and_then(|m| m.context_length).map(|context| {
            context.saturating_sub(i64::try_from(reserved_output.max(1024)).unwrap_or(i64::MAX))
        });
        if available.is_some_and(|n| n < 0 || text_bytes > n as u64) {
            return Err("The full text input exceeds this model's conservative context allowance. Use a larger-context model or a smaller file; no content was truncated.".into());
        }
        if available.is_none() && text_bytes > 16_384 {
            return Err("This model's context limit is unverified. Use a documented model for this much attached text; no content was truncated.".into());
        }
    }
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    db::with_db(db, |c| {
        let mut stmt=c.prepare("SELECT attachment_id,text FROM attachment_extractions WHERE extractor_version=1 AND attachment_id IN (SELECT value FROM json_each(?1))")?;
        let result = stmt
            .query_map([&selection], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect();
        result
    })
}

pub fn prepare_history(
    db: &Db,
    store: &Store,
    provider: &str,
    model: Option<&Model>,
    history: &mut [Message],
    instructions: &str,
    reserved_output: u64,
) -> AppResult<()> {
    validate_modalities(provider, model, history)?;
    let total = visible_history(history)
        .flat_map(|m| &m.attachments)
        .map(|a| a.size_bytes)
        .sum::<u64>();
    if total > limits().max_combined_bytes {
        return Err("Conversation attachments exceed the 20 MiB replay limit. Branch before the excess attachments or start a new chat.".into());
    }
    let extractions =
        history_extractions(db, history, model, instructions, reserved_output, total)?;
    for message in history
        .iter_mut()
        .filter(|m| m.role == "user" || m.status == "complete")
    {
        if message.attachments.is_empty() {
            continue;
        }
        let text_type = if provider == "openai" {
            "input_text"
        } else {
            "text"
        };
        let mut parts = vec![json!({"type":text_type,"text":message.content})];
        for attachment in &message.attachments {
            let bytes = store.read(attachment)?;
            match attachment.kind.as_str() {
                "text" | "document" | "spreadsheet" | "presentation" => {
                    let text = if attachment.kind == "text" {
                        String::from_utf8(bytes).map_err(|_| "Attachment is not UTF-8")?
                    } else {
                        extractions
                            .get(&attachment.id)
                            .ok_or("Missing local Office extraction")?
                            .clone()
                    };
                    // A separate header and content part preserve every file byte
                    // and its order without interpolating it into instructions.
                    parts.push(json!({"type":text_type,"text":text_label(attachment)}));
                    parts.push(json!({"type":text_type,"text":text}));
                }
                "image" => {
                    let url = format!(
                        "data:{};base64,{}",
                        attachment.mime_type,
                        STANDARD.encode(bytes)
                    );
                    parts.push(if provider == "openai" {
                        json!({"type":"input_image","image_url":url,"detail":"auto"})
                    } else {
                        json!({"type":"image_url","image_url":{"url":url}})
                    });
                }
                "pdf" => {
                    let data = format!("data:application/pdf;base64,{}", STANDARD.encode(bytes));
                    parts.push(if provider == "openai" { json!({"type":"input_file","filename":attachment.original_name,"file_data":data}) } else { json!({"type":"file","file":{"filename":attachment.original_name,"file_data":data}}) });
                }
                _ => return Err("Unsupported attachment metadata".into()),
            }
        }
        message.input_content = Some(json!(parts));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cost,
        providers::{openai, openrouter, shared::Completion},
    };
    use serde_json::Value;

    struct Fixture {
        directory: PathBuf,
        db: Db,
        store: Store,
    }
    impl Fixture {
        fn new() -> Self {
            let directory =
                std::env::temp_dir().join(format!("personal-chat-rich-{}", db::new_id()));
            let database = db::open(&directory.join("personal-chat.sqlite3")).unwrap();
            let store = Store::new(directory.join("attachments")).unwrap();
            Self {
                directory,
                db: database,
                store,
            }
        }
        fn attach(&self, name: &str, bytes: &[u8]) -> Attachment {
            let id = self.store.begin(name.into(), bytes.len() as u64).unwrap();
            for part in bytes.chunks(limits().chunk_bytes) {
                self.store.append(&id, part).unwrap();
            }
            self.store.finish(&self.db, &id).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }
    fn png() -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(8, 4)
            .write_to(&mut buffer, ImageFormat::Png)
            .unwrap();
        buffer.into_inner()
    }
    #[test]
    fn every_supported_image_codec_ingests_original_bytes_and_makes_a_thumbnail() {
        let f = Fixture::new();
        for (name, format) in [
            ("figure.PNG", ImageFormat::Png),
            ("figure.jpg", ImageFormat::Jpeg),
            ("figure.jpeg", ImageFormat::Jpeg),
            ("figure.webp", ImageFormat::WebP),
            ("figure.gif", ImageFormat::Gif),
        ] {
            let mut buffer = Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(8, 4)
                .write_to(&mut buffer, format)
                .unwrap();
            let bytes = buffer.into_inner();
            let attachment = f.attach(name, &bytes);
            assert_eq!(f.store.read(&attachment).unwrap(), bytes);
            assert!(f
                .store
                .image_url(&f.db, &attachment.id, true)
                .unwrap()
                .starts_with("data:image/png;base64,"));
        }
        assert!(validate_bytes("image", "image/jpeg", &png()).is_err());
    }
    fn direct(id: &str) -> Model {
        let mut model = Model {
            provider_id: "openai".into(),
            id: id.into(),
            name: id.into(),
            context_length: None,
            prompt_price: None,
            completion_price: None,
            supported_parameters: vec![],
            reasoning: None,
            responses_compatible: None,
            fetched_at: String::new(),
            metadata: json!({}),
        };
        openai::annotate_model(&mut model);
        model
    }
    fn start_input() -> db::StartChatInput {
        db::StartChatInput {
            web_mode: "off".into(),
            assistant_id: None,
            folder_id: None,
            provider_id: "openai".into(),
            model_id: "gpt-4o".into(),
            generation_settings: json!({}),
        }
    }
    fn totals(db: &Db) -> Value {
        serde_json::to_value(
            db::usage(
                db,
                "month",
                None,
                Some("2000-01-01T00:00:00Z"),
                Some("2100-01-01T00:00:00Z"),
            )
            .unwrap(),
        )
        .unwrap()
    }
    fn charge(db: &Db, chat: &str) -> Message {
        let m = db::insert_message(
            db,
            chat,
            "assistant",
            "Answer",
            "partial",
            Some("openrouter"),
            Some("test/model"),
        )
        .unwrap();
        let accounting = cost::account(
            "openrouter",
            None,
            &Completion {
                prompt_tokens: Some(12),
                completion_tokens: Some(8),
                cost: Some(0.02),
                ..Default::default()
            },
        );
        db::finish_message(
            db,
            &m.id,
            db::MessageOutcome {
                content: "Answer",
                status: "complete",
                model: None,
                prompt_tokens: Some(12),
                completion_tokens: Some(8),
                reasoning_tokens: None,
                cost_usd: Some(0.02),
                request_id: None,
                error: None,
                provider_state: Some("[{\"type\":\"reasoning\",\"encrypted_content\":\"opaque\"}]"),
                accounting: Some(&accounting),
                web: None,
            },
        )
        .unwrap();
        db::list_messages(db, chat)
            .unwrap()
            .into_iter()
            .find(|item| item.id == m.id)
            .unwrap()
    }

    #[test]
    fn staged_ingestion_and_atomic_first_send_survive_reopen_without_source_path() {
        let f = Fixture::new();
        let source = f.directory.join("source.txt");
        fs::write(&source, b"Exact contents\r\n").unwrap();
        let a = f.attach("source.txt", &fs::read(&source).unwrap());
        fs::remove_file(source).unwrap();
        assert!(db::list_conversations(&f.db).unwrap().is_empty());
        assert_eq!(f.store.read(&a).unwrap(), b"Exact contents\r\n");
        assert_eq!(
            a.sha256,
            format!("{:x}", Sha256::digest(b"Exact contents\r\n"))
        );
        assert!(db::start_chat_with_attachments(
            &f.db,
            start_input(),
            "Draft",
            &[a.id.clone(), "missing".into()]
        )
        .is_err());
        assert!(db::list_conversations(&f.db).unwrap().is_empty());
        assert!(get(&f.db, &a.id).unwrap().staged);
        let started =
            db::start_chat_with_attachments(&f.db, start_input(), "", std::slice::from_ref(&a.id))
                .unwrap();
        assert_eq!(started.user.content, "");
        assert_eq!(started.user.attachments[0].id, a.id);
        assert!(!get(&f.db, &a.id).unwrap().staged);
        assert!(db::insert_user_message(
            &f.db,
            &started.conversation.id,
            "bad",
            std::slice::from_ref(&a.id)
        )
        .is_err());
        assert_eq!(
            db::list_messages(&f.db, &started.conversation.id)
                .unwrap()
                .len(),
            1
        );
        let reopened = db::open(&f.directory.join("personal-chat.sqlite3")).unwrap();
        let loaded = db::list_messages(&reopened, &started.conversation.id).unwrap();
        assert_eq!(loaded[0].attachments[0].original_name, "source.txt");
        assert_eq!(
            f.store.read(&loaded[0].attachments[0]).unwrap(),
            b"Exact contents\r\n"
        );
    }

    #[test]
    fn branch_prefix_uses_identity_inherits_context_and_never_duplicates_consumption() {
        let f = Fixture::new();
        let assistant = db::save_assistant(
            &f.db,
            db::AssistantInput {
                id: None,
                name: "Tutor".into(),
                description: String::new(),
                avatar: String::new(),
                instructions: "Give hints".into(),
                provider_id: "openai".into(),
                model_id: "gpt-4o".into(),
                generation_settings: json!({"temperature":0.4}),
            },
        )
        .unwrap();
        let folder = db::save_folder(&f.db, None, "Study".into()).unwrap();
        let a = f.attach("chart.png", &png());
        let source = db::start_chat_with_attachments(
            &f.db,
            db::StartChatInput {
                assistant_id: Some(assistant.id.clone()),
                folder_id: Some(folder.id.clone()),
                ..start_input()
            },
            "A",
            std::slice::from_ref(&a.id),
        )
        .unwrap()
        .conversation;
        db::update_conversation(
            &f.db,
            &source.id,
            serde_json::from_value(
                json!({"pinned":true,"archived":true,"generationSettings":{"temperature":0.4}}),
            )
            .unwrap(),
        )
        .unwrap();
        let b = charge(&f.db, &source.id);
        let c = db::insert_user_message(&f.db, &source.id, "C", &[]).unwrap();
        charge(&f.db, &source.id);
        // Deliberately equal timestamps: a timestamp-only branch cut would copy D.
        db::with_db(&f.db, |conn| {
            conn.execute(
                "UPDATE messages SET created_at='2026-10-01T12:00:00Z' WHERE conversation_id=?1",
                [&source.id],
            )?;
            Ok(())
        })
        .unwrap();
        let original = db::list_messages(&f.db, &source.id).unwrap();
        let before = totals(&f.db);
        let branch = db::branch_conversation(&f.db, &source.id, &c.id).unwrap();
        let copied = db::list_messages(&f.db, &branch.id).unwrap();
        assert_eq!(
            copied
                .iter()
                .map(|m| m.content.as_str())
                .collect::<Vec<_>>(),
            ["A", "Answer", "C"]
        );
        assert_ne!(branch.id, source.id);
        assert_ne!(copied[0].id, original[0].id);
        assert_eq!(copied[0].attachments[0].id, a.id);
        assert_eq!(branch.assistant_id, Some(assistant.id));
        assert_eq!(branch.folder_id, Some(folder.id));
        assert_eq!(branch.provider_id, source.provider_id);
        assert_eq!(branch.model_id, source.model_id);
        assert_eq!(branch.generation_settings, json!({"temperature":0.4}));
        assert!(!branch.pinned && !branch.archived);
        assert_eq!(
            branch.branched_from_conversation_id,
            Some(source.id.clone())
        );
        assert_eq!(branch.branched_from_message_id, Some(c.id));
        assert_eq!(copied[1].provider_state, b.provider_state);
        assert!(copied.iter().all(|m| m.history_copy));
        assert!(copied[1].prompt_tokens.is_none());
        assert_eq!(totals(&f.db), before);
        let second = db::branch_conversation(&f.db, &branch.id, &copied[1].id).unwrap();
        assert_eq!(db::list_messages(&f.db, &second.id).unwrap().len(), 2);
        assert_eq!(
            second.branched_from_conversation_id,
            Some(branch.id.clone())
        );
        assert_eq!(totals(&f.db), before);
        assert_eq!(
            db::list_messages(&f.db, &source.id)
                .unwrap()
                .iter()
                .map(|m| &m.id)
                .collect::<Vec<_>>(),
            original.iter().map(|m| &m.id).collect::<Vec<_>>()
        );
        assert_eq!(
            db::usage(&f.db, "conversation", Some(&branch.id), None, None)
                .unwrap()
                .unknown_cost_count,
            0
        );
        charge(&f.db, &branch.id);
        let after = totals(&f.db);
        assert_eq!(
            after["promptTokens"],
            before["promptTokens"].as_i64().unwrap() + 12
        );
        assert_eq!(
            after["completionTokens"],
            before["completionTokens"].as_i64().unwrap() + 8
        );
        assert!(
            (after["costUsd"].as_f64().unwrap() - before["costUsd"].as_f64().unwrap() - 0.02).abs()
                < 1e-10
        );
        db::delete_conversation(&f.db, &source.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert!(f.store.path(&a.id, "").unwrap().exists());
        assert!(get(&f.db, &a.id).is_ok());
        let branch = db::get_conversation(&f.db, &branch.id).unwrap();
        assert!(branch.branched_from_conversation_id.is_none());
        assert!(branch.branched_from_message_id.is_none());
        assert_eq!(
            db::list_messages(&f.db, &branch.id).unwrap()[0].attachments[0].id,
            a.id
        );
        db::delete_conversation(&f.db, &branch.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert!(f.store.path(&a.id, "").unwrap().exists());
        db::delete_conversation(&f.db, &second.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert!(!f.store.path(&a.id, "").unwrap().exists());
        assert!(!f.store.path(&a.id, ".thumb.png").unwrap().exists());
        assert!(get(&f.db, &a.id).is_err());
    }

    #[test]
    fn edited_branches_preserve_exact_prefix_attachments_source_and_accounting() {
        let f = Fixture::new();
        let first_image = f.attach("Screenshot-first.png", &png());
        let first = db::start_chat_with_attachments(
            &f.db,
            start_input(),
            "First",
            std::slice::from_ref(&first_image.id),
        )
        .unwrap();
        charge(&f.db, &first.conversation.id);
        let image = f.attach("Screenshot-edit.png", &png());
        let note = f.attach("notes.txt", b"exact attachment\r\n");
        let user = db::insert_user_message(
            &f.db,
            &first.conversation.id,
            "Original",
            &[image.id.clone(), note.id.clone()],
        )
        .unwrap();
        let answer = charge(&f.db, &first.conversation.id);
        db::with_db(&f.db, |conn| {
            conn.execute(
                "UPDATE messages SET created_at='2099-01-01T00:00:00Z' WHERE conversation_id=?1",
                [&first.conversation.id],
            )?;
            Ok(())
        })
        .unwrap();
        let before =
            serde_json::to_value(db::list_messages(&f.db, &first.conversation.id).unwrap())
                .unwrap();
        let conversation_before =
            serde_json::to_value(db::get_conversation(&f.db, &first.conversation.id).unwrap())
                .unwrap();
        let accounted = totals(&f.db);
        let exact = "  Edited\nnew line  ";
        let branch =
            db::branch_with_edited_user_message(&f.db, &first.conversation.id, &user.id, exact)
                .unwrap();
        let messages = db::list_messages(&f.db, &branch.id).unwrap();
        assert_eq!(
            messages
                .iter()
                .map(|m| m.content.as_str())
                .collect::<Vec<_>>(),
            ["First", "Answer", exact]
        );
        assert!(messages[..2].iter().all(|m| m.history_copy));
        assert!(!messages[2].history_copy);
        assert_eq!(
            messages[2]
                .attachments
                .iter()
                .map(|a| &a.id)
                .collect::<Vec<_>>(),
            [&image.id, &note.id]
        );
        assert_eq!(messages[2].attachments[0].sha256, image.sha256);
        assert_eq!(messages[2].attachments[1].original_name, note.original_name);
        assert_eq!(messages[0].attachments[0].id, first_image.id);
        assert_eq!(branch.branched_from_message_id, Some(user.id.clone()));
        assert_eq!(
            branch.branched_from_conversation_id,
            Some(first.conversation.id.clone())
        );
        assert_eq!(
            branch.title,
            format!("{} (branch)", first.conversation.title)
        );
        assert_eq!(totals(&f.db), accounted);
        assert_eq!(
            serde_json::to_value(db::list_messages(&f.db, &first.conversation.id).unwrap())
                .unwrap(),
            before
        );
        assert_eq!(
            serde_json::to_value(db::get_conversation(&f.db, &first.conversation.id).unwrap())
                .unwrap(),
            conversation_before
        );

        // Editing the first/last user turn and editing an edited branch use the
        // same operation, without copying any subsequent assistant attempt.
        let first_branch = db::branch_with_edited_user_message(
            &f.db,
            &first.conversation.id,
            &first.user.id,
            "New first",
        )
        .unwrap();
        assert_eq!(db::list_messages(&f.db, &first_branch.id).unwrap().len(), 1);
        let last_branch =
            db::branch_with_edited_user_message(&f.db, &branch.id, &messages[2].id, "New last")
                .unwrap();
        assert_eq!(db::list_messages(&f.db, &last_branch.id).unwrap().len(), 3);
        for (point, text) in [
            (answer.id.as_str(), "invalid role"),
            (user.id.as_str(), "Original"),
            (user.id.as_str(), " \n "),
            ("missing", "text"),
        ] {
            let count = db::list_conversations(&f.db).unwrap().len();
            assert!(db::branch_with_edited_user_message(
                &f.db,
                &first.conversation.id,
                point,
                text
            )
            .is_err());
            assert_eq!(db::list_conversations(&f.db).unwrap().len(), count);
        }
        let foreign = db::create_conversation(&f.db, None, Some(("openai", "gpt-4o"))).unwrap();
        assert!(
            db::branch_with_edited_user_message(&f.db, &foreign.id, &user.id, "edited").is_err()
        );

        // A failure after copying the prefix must roll back the entire branch.
        let count = db::list_conversations(&f.db).unwrap().len();
        db::with_db(&f.db, |conn| conn.execute_batch("CREATE TRIGGER reject_test_edit BEFORE INSERT ON messages WHEN NEW.content='reject edit' BEGIN SELECT RAISE(ABORT,'test failure'); END;")).unwrap();
        assert!(db::branch_with_edited_user_message(
            &f.db,
            &first.conversation.id,
            &user.id,
            "reject edit"
        )
        .is_err());
        assert_eq!(db::list_conversations(&f.db).unwrap().len(), count);
        db::with_db(&f.db, |conn| {
            conn.execute_batch("DROP TRIGGER reject_test_edit")
        })
        .unwrap();
        db::with_db(&f.db, |conn| {
            assert!(!conn.prepare("PRAGMA foreign_key_check")?.exists([])?);
            assert_eq!(
                conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
                10
            );
            assert_eq!(
                conn.query_row("SELECT count(*) FROM attachments", [], |r| r
                    .get::<_, i64>(0))?,
                3
            );
            Ok(())
        })
        .unwrap();
        // Shared binaries survive source deletion and vanish only after their
        // final referencing branches are deleted.
        db::delete_conversation(&f.db, &first.conversation.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert_eq!(f.store.read(&image).unwrap(), png());
        for branch in [branch, first_branch, last_branch] {
            db::delete_conversation(&f.db, &branch.id).unwrap();
        }
        f.store.cleanup(&f.db, false).unwrap();
        assert!(!f.store.path(&image.id, "").unwrap().exists());
        assert!(get(&f.db, &image.id).is_err());
    }

    #[test]
    fn branch_from_first_last_and_assistant_and_delete_branch_before_source() {
        let f = Fixture::new();
        let a = f.attach("note.md", b"# Exact\n");
        let started = db::start_chat_with_attachments(
            &f.db,
            start_input(),
            "First",
            std::slice::from_ref(&a.id),
        )
        .unwrap();
        let reply = charge(&f.db, &started.conversation.id);
        for (point, count) in [(&started.user.id, 1), (&reply.id, 2)] {
            let branch = db::branch_conversation(&f.db, &started.conversation.id, point).unwrap();
            assert_eq!(db::list_messages(&f.db, &branch.id).unwrap().len(), count);
            db::delete_conversation(&f.db, &branch.id).unwrap();
            f.store.cleanup(&f.db, false).unwrap();
            assert!(get(&f.db, &a.id).is_ok());
            assert!(f.store.path(&a.id, "").unwrap().exists());
        }
        let partial = db::insert_message(
            &f.db,
            &started.conversation.id,
            "assistant",
            "partial",
            "partial",
            None,
            None,
        )
        .unwrap();
        assert!(db::branch_conversation(&f.db, &started.conversation.id, &partial.id).is_err());
        let other = db::create_conversation(&f.db, None, Some(("openai", "gpt-4o"))).unwrap();
        assert!(db::branch_conversation(&f.db, &other.id, &started.user.id).is_err());
        db::delete_conversation(&f.db, &started.conversation.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert!(get(&f.db, &a.id).is_err());
    }

    #[test]
    fn provider_parts_preserve_text_files_images_pdfs_and_replay_on_later_turns() {
        let f = Fixture::new();
        let text = f.attach("notes.markdown", b"# Exact\r\n  spacing\n");
        let image = f.attach("figure.png", &png());
        let pdf = f.attach("paper.pdf", b"%PDF-1.7\nSynthetic fixture\n%%EOF");
        let ids = [text.id.clone(), image.id.clone(), pdf.id.clone()];
        let start =
            db::start_chat_with_attachments(&f.db, start_input(), "Question", &ids).unwrap();
        charge(&f.db, &start.conversation.id);
        db::insert_user_message(&f.db, &start.conversation.id, "Continue", &[]).unwrap();
        let mut history = db::list_messages(&f.db, &start.conversation.id).unwrap();
        prepare_history(
            &f.db,
            &f.store,
            "openai",
            Some(&direct("gpt-4o")),
            &mut history,
            "",
            1024,
        )
        .unwrap();
        let request = openai::build_request(&start.conversation, None, "", &history);
        assert_eq!(request["store"], false);
        assert_eq!(request["stream"], true);
        let parts = &request["input"][0]["content"];
        assert_eq!(parts[0], json!({"type":"input_text","text":"Question"}));
        assert!(parts[1]["text"]
            .as_str()
            .unwrap()
            .contains("notes.markdown"));
        assert_eq!(parts[2]["text"], "# Exact\r\n  spacing\n");
        assert_eq!(parts[3]["type"], "input_image");
        assert!(parts[3]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        assert_eq!(parts[4]["type"], "input_file");
        assert_eq!(parts[4]["filename"], "paper.pdf");
        assert!(parts[4]["file_data"]
            .as_str()
            .unwrap()
            .starts_with("data:application/pdf;base64,"));
        assert_eq!(request["input"][2]["content"], "Continue");
        let mut reasoning_conversation = start.conversation.clone();
        reasoning_conversation.model_id = "gpt-6-astra".into();
        let mut reasoning_history = history.clone();
        reasoning_history[1].provider_id = Some("openai".into());
        reasoning_history[1].model_id = Some("gpt-6-astra".into());
        let reasoning =
            openai::build_request(&reasoning_conversation, None, "", &reasoning_history);
        assert_eq!(reasoning["store"], false);
        assert_eq!(reasoning["include"], json!(["reasoning.encrypted_content"]));
        assert_eq!(reasoning["input"][1]["encrypted_content"], "opaque");
        let plain = db::draft_message("c", "Text only", vec![]);
        assert_eq!(
            openai::build_request(&start.conversation, None, "", std::slice::from_ref(&plain))
                ["input"][0]["content"],
            "Text only"
        );
        let mut router = direct("gpt-4o");
        router.provider_id = "openrouter".into();
        router.metadata["inputModalities"] = json!(["text", "image", "file"]);
        prepare_history(
            &f.db,
            &f.store,
            "openrouter",
            Some(&router),
            &mut history,
            "",
            1024,
        )
        .unwrap();
        let request =
            openrouter::build_request(&start.conversation, None, "", &history, Some(&router));
        let parts = &request["messages"][0]["content"];
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[2]["text"], "# Exact\r\n  spacing\n");
        assert_eq!(parts[3]["type"], "image_url");
        assert_eq!(parts[4]["file"]["filename"], "paper.pdf");
        assert_eq!(request["plugins"][0]["pdf"]["engine"], "native");
        router.metadata["inputModalities"] = json!(["text", "image"]);
        let request =
            openrouter::build_request(&start.conversation, None, "", &history, Some(&router));
        assert_eq!(request["plugins"][0]["pdf"]["engine"], "cloudflare-ai");
        assert!(!request.to_string().contains("mistral-ocr"));
        assert_eq!(
            openrouter::build_request(&start.conversation, None, "", &[plain], Some(&router))
                ["messages"][0]["content"],
            "Text only"
        );
    }

    #[test]
    fn capabilities_include_history_and_unknown_models_never_guess() {
        let f = Fixture::new();
        let a = f.attach("image.png", &png());
        let history = vec![
            db::draft_message("c", "Earlier", vec![a]),
            db::draft_message("c", "Later", vec![]),
        ];
        let mut text_only = direct("gpt-4o");
        text_only.metadata["inputModalities"] = json!(["text"]);
        assert!(validate_modalities("openai", Some(&text_only), &history)
            .unwrap_err()
            .contains("unsupported"));
        assert!(
            validate_modalities("openai", Some(&direct("future-model")), &history)
                .unwrap_err()
                .contains("not verified")
        );
        let text = f.attach("note.txt", b"Verbatim\n");
        let mut text_history = vec![db::draft_message("c", "", vec![text])];
        prepare_history(
            &f.db,
            &f.store,
            "openai",
            Some(&direct("future-model")),
            &mut text_history,
            "",
            1024,
        )
        .unwrap();
        let pdf = f.attach("note.pdf", b"%PDF-1.7\n");
        let history = vec![db::draft_message("c", "", vec![pdf])];
        assert!(validate_modalities("openai", Some(&text_only), &history).is_err());
        assert!(validate_modalities("openrouter", Some(&text_only), &history).is_ok());
        text_only.context_length = Some(1024);
        assert!(prepare_history(
            &f.db,
            &f.store,
            "openai",
            Some(&text_only),
            &mut text_history,
            "",
            1024
        )
        .unwrap_err()
        .contains("context"));
        text_only.context_length = Some(4096);
        text_history[0].content = "x".repeat(2900);
        prepare_history(
            &f.db,
            &f.store,
            "openai",
            Some(&text_only),
            &mut text_history,
            "",
            1024,
        )
        .unwrap();
        assert!(prepare_history(
            &f.db,
            &f.store,
            "openai",
            Some(&text_only),
            &mut text_history,
            "",
            2048
        )
        .is_err());
    }

    #[test]
    fn malformed_files_paths_hashes_size_and_abandoned_uploads_are_rejected_or_cleaned() {
        let f = Fixture::new();
        assert!(f.store.begin("../escape.txt".into(), 4).is_err());
        assert!(f.store.begin("office.docm".into(), 4).is_err());
        assert!(f
            .store
            .begin("huge.pdf".into(), limits().max_file_bytes + 1)
            .is_err());
        for (name, bytes) in [
            ("fake.png", b"not png".as_slice()),
            ("invalid.txt", b"\xff".as_slice()),
            ("nul.md", b"a\0b".as_slice()),
            ("fake.pdf", b"not pdf".as_slice()),
        ] {
            let id = f.store.begin(name.into(), bytes.len() as u64).unwrap();
            f.store.append(&id, bytes).unwrap();
            assert!(f.store.finish(&f.db, &id).is_err());
            assert!(get(&f.db, &id).is_err());
            assert!(!f.store.path(&id, "").unwrap().exists());
        }
        let id = f.store.begin("incomplete.txt".into(), 5).unwrap();
        f.store.append(&id, b"part").unwrap();
        assert!(f.store.finish(&f.db, &id).is_err());
        let id = f.store.begin("too-much.txt".into(), 2).unwrap();
        assert!(f.store.append(&id, b"three").is_err());
        f.store.abort(&id).unwrap();
        let a = f.attach("safe.txt", b"safe");
        let mut manipulated = a.clone();
        manipulated.storage_name = "/etc/passwd".into();
        assert!(f.store.read(&manipulated).is_err());
        fs::write(f.store.path(&a.id, "").unwrap(), b"evil").unwrap();
        assert!(f.store.read(&a).unwrap_err().contains("integrity"));
        let abandoned = f.attach("abandoned.txt", b"bye");
        let incomplete = f.store.begin("abandoned.md".into(), 5).unwrap();
        f.store.startup_cleanup(&f.db).unwrap();
        assert!(get(&f.db, &abandoned.id).is_err());
        assert!(!f.store.path(&abandoned.id, "").unwrap().exists());
        assert!(!f.store.root.join("staging").join(incomplete).exists());
        let mut animated = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut animated);
            encoder
                .encode_frames([
                    image::Frame::new(image::RgbaImage::new(2, 2)),
                    image::Frame::new(image::RgbaImage::new(2, 2)),
                ])
                .unwrap();
        }
        assert!(validate_bytes("image", "image/gif", &animated)
            .unwrap_err()
            .contains("Animated"));
    }

    #[test]
    fn assistant_preservation_keeps_files_and_delete_with_chats_cleans_final_references() {
        let f = Fixture::new();
        let assistant = db::save_assistant(
            &f.db,
            db::AssistantInput {
                id: None,
                name: "Tutor".into(),
                description: String::new(),
                avatar: String::new(),
                instructions: String::new(),
                provider_id: "openai".into(),
                model_id: "gpt-4o".into(),
                generation_settings: json!({}),
            },
        )
        .unwrap();
        let a = f.attach("note.txt", b"keep");
        let start = db::start_chat_with_attachments(
            &f.db,
            db::StartChatInput {
                assistant_id: Some(assistant.id.clone()),
                ..start_input()
            },
            "",
            std::slice::from_ref(&a.id),
        )
        .unwrap();
        db::delete_assistant(&f.db, &assistant.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert!(get(&f.db, &a.id).is_ok());
        assert!(db::get_conversation(&f.db, &start.conversation.id)
            .unwrap()
            .assistant_id
            .is_none());
        let assistant = db::save_assistant(
            &f.db,
            db::AssistantInput {
                id: None,
                name: "Delete".into(),
                description: String::new(),
                avatar: String::new(),
                instructions: String::new(),
                provider_id: "openai".into(),
                model_id: "gpt-4o".into(),
                generation_settings: json!({}),
            },
        )
        .unwrap();
        db::with_db(&f.db, |c| {
            c.execute(
                "UPDATE conversations SET assistant_id=?2 WHERE id=?1",
                params![start.conversation.id, assistant.id],
            )?;
            Ok(())
        })
        .unwrap();
        db::delete_assistant_with_conversations(&f.db, &assistant.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert!(get(&f.db, &a.id).is_err());
        assert!(!f.store.path(&a.id, "").unwrap().exists());
    }
    #[test]
    fn structured_and_source_allow_list_has_strict_utf8_nul_and_size_boundaries() {
        let f = Fixture::new();
        for ext in "csv tsv json jsonl ndjson yaml yml toml xml html htm css js mjs cjs jsx ts tsx py pyw r sql rs sh bash zsh c h cc cpp hpp java kt go".split_whitespace() {
            let name=format!("source.{}",ext.to_uppercase());
            let attachment=f.attach(&name,b"exact UTF-8\n  source");
            assert_eq!(attachment.kind,"text");
            assert_eq!(f.store.read(&attachment).unwrap(),b"exact UTF-8\n  source");
        }
        for name in [
            "bad.doc",
            "bad.ppt",
            "bad.docm",
            "bad.xlsm",
            "bad.pptm",
            "bad.unknown",
            "bad.exe",
        ] {
            assert!(f.store.begin(name.into(), 2).is_err());
        }
        assert!(validate_bytes("text", "text/plain", b"\xff").is_err());
        assert!(validate_bytes("text", "text/plain", b"a\0b").is_err());
        assert!(f
            .store
            .begin("large.csv".into(), limits().max_text_bytes + 1)
            .is_err());
        let maximum = vec![b'a'; limits().max_text_bytes as usize];
        assert_eq!(
            f.attach("maximum.csv", &maximum).size_bytes,
            limits().max_text_bytes
        );
    }
    #[test]
    fn office_ingestion_persists_extraction_replays_without_parsing_and_cascades() {
        use crate::extraction::tests::{pptx, sample_docx, sample_xls, sample_xlsx, SHEET, SLIDE};
        let f = Fixture::new();
        let mut files = Vec::new();
        for (name, bytes, kind) in [
            ("report.docx", sample_docx(), "document"),
            ("survey.xlsx", sample_xlsx(SHEET), "spreadsheet"),
            ("legacy.xls", sample_xls(2, 2), "spreadsheet"),
            ("deck.pptx", pptx(SLIDE), "presentation"),
        ] {
            let a = f.attach(name, &bytes);
            assert_eq!(a.kind, kind);
            assert_eq!(f.store.read(&a).unwrap(), bytes);
            assert!(!extracted_text(&f.db, &a.id).unwrap().is_empty());
            files.push(a);
        }
        let mut model = direct("gpt-4o");
        model.context_length = Some(100_000);
        model.metadata["inputModalities"] = json!(["text"]);
        let mut history = vec![db::draft_message("pending", "Compare", files.clone())];
        for provider in ["openai", "openrouter"] {
            prepare_history(
                &f.db,
                &f.store,
                provider,
                Some(&model),
                &mut history,
                "",
                1024,
            )
            .unwrap();
            let text = history[0].input_content.as_ref().unwrap().to_string();
            for name in ["report.docx", "survey.xlsx", "deck.pptx"] {
                assert!(text.contains(name));
            }
            assert!(
                text.contains("Introduction")
                    && text.contains("Responses")
                    && text.contains("Slide 1")
            );
            assert!(!text.contains("file_data"));
        }
        // A persisted canonical extraction is the request source of truth; no
        // ZIP parser runs when replaying subsequent turns or opening previews.
        db::with_db(&f.db,|c|{c.execute("UPDATE attachment_extractions SET text='Persisted canonical sentinel' WHERE attachment_id=?1",[&files[0].id])?;Ok(())}).unwrap();
        prepare_history(
            &f.db,
            &f.store,
            "openai",
            Some(&model),
            &mut history,
            "",
            1024,
        )
        .unwrap();
        assert!(history[0]
            .input_content
            .as_ref()
            .unwrap()
            .to_string()
            .contains("Persisted canonical sentinel"));
        model.context_length = Some(1025);
        assert!(prepare_history(
            &f.db,
            &f.store,
            "openai",
            Some(&model),
            &mut history,
            "",
            1024
        )
        .unwrap_err()
        .contains("no content was truncated"));
        let ids: Vec<_> = files.iter().map(|a| a.id.clone()).collect();
        let start = db::start_chat_with_attachments(&f.db, start_input(), "Files", &ids).unwrap();
        let branch =
            db::branch_conversation(&f.db, &start.conversation.id, &start.user.id).unwrap();
        db::delete_conversation(&f.db, &start.conversation.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert!(extracted_text(&f.db, &ids[0]).is_ok());
        db::delete_conversation(&f.db, &branch.id).unwrap();
        f.store.cleanup(&f.db, false).unwrap();
        assert!(extracted_text(&f.db, &ids[0]).is_err());
        assert_eq!(
            db::with_db(&f.db, |c| c.query_row(
                "SELECT count(*) FROM attachment_extractions",
                [],
                |r| r.get::<_, i64>(0)
            ))
            .unwrap(),
            0
        );
        assert_eq!(
            db::with_db(&f.db, |c| c.query_row(
                "SELECT count(*) FROM pragma_foreign_key_check",
                [],
                |r| r.get::<_, i64>(0)
            ))
            .unwrap(),
            0
        );
    }
    #[test]
    fn failed_extraction_never_registers_original_or_partial_text() {
        let f = Fixture::new();
        let id = f.store.begin("bad.docx".into(), 3).unwrap();
        f.store.append(&id, b"bad").unwrap();
        assert!(f.store.finish(&f.db, &id).is_err());
        assert!(!f.store.path(&id, "").unwrap().exists());
        assert_eq!(
            db::with_db(&f.db, |c| c.query_row(
                "SELECT count(*) FROM attachments",
                [],
                |r| r.get::<_, i64>(0)
            ))
            .unwrap(),
            0
        );
    }
}
