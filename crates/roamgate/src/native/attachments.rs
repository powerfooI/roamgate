//! Attachments are sent with the turn. Keep bytes out of the polled chat
//! record, and resolve image requests only through that chat's own metadata.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use roamgate_base::{
    paths::{DataContext, random_uuid},
    private::read_private_file,
};
use roamgate_channel::protocol::RpcError;
use roamgate_conversation::images::ConversationImage;
use roamgate_http::terminal_upload::sanitize_terminal_upload_name;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Result, View};

const MAX_FILES: usize = 8;
const MAX_FILE: usize = 5 * 1024 * 1024;
const MAX_TURN: usize = 8 * 1024 * 1024;

#[derive(Serialize)]
pub(super) struct Attachment {
    pub id: String,
    name: String,
    size: usize,
    mime: Option<&'static str>,
    sha256: String,
}

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

fn path(data: &DataContext, id: &str, name: &str) -> PathBuf {
    let safe = sanitize_terminal_upload_name(name, cfg!(windows));
    data.data_root()
        .join("local-attachments")
        .join(format!("{id}-{safe}"))
}

pub(super) struct Upload {
    pub info: Attachment,
    bytes: Vec<u8>,
}

// Bound upload memory across all tabs. Only Send publishes these bytes.
// The browser waits for each chunk so even a slow WebSocket drains between
// calls, leaving room for heartbeats and chat polling.
type Key = (String, String);
#[derive(Default)]
pub(super) struct Pending(Mutex<BTreeMap<Key, (Instant, Vec<u8>)>>);
const IDLE: Duration = Duration::from_secs(120);

impl Pending {
    pub fn receive(self: &Arc<Self>, args: &Value, finish: bool) -> Result<Vec<u8>> {
        let message = super::field(args, "message_id")?;
        if message.len() > 128 {
            return Err(RpcError::new("Invalid message id"));
        }
        let key = (super::field(args, "id")?.to_owned(), message.to_owned());
        let offset = args["offset"]
            .as_u64()
            .ok_or_else(|| RpcError::new("Missing attachment offset"))?;
        let encoded = super::field(args, "data")?;
        if encoded.len() > 512 * 1024 {
            return Err(RpcError::new("Attachment chunk too large"));
        }
        let block = STANDARD
            .decode(encoded)
            .map_err(|_| RpcError::new("Invalid attachment encoding"))?;
        if offset == 0 && finish {
            return Ok(block);
        }
        let mut pool = self.0.lock().unwrap();
        pool.retain(|_, (last, _)| last.elapsed() < IDLE);
        if offset == 0 {
            if pool.len() >= 4 && !pool.contains_key(&key) {
                return Err(RpcError::new("Too many uploads. Try again shortly."));
            }
            if !pool.contains_key(&key) {
                let weak = Arc::downgrade(self);
                let id = key.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::time::sleep(IDLE).await;
                        let Some(active) = weak.upgrade() else { break };
                        let mut guard = active.0.lock().unwrap();
                        let Some((stamp, _)) = guard.get(&id) else {
                            break;
                        };
                        if stamp.elapsed() >= IDLE {
                            guard.remove(&id);
                            break;
                        }
                    }
                });
            }
            pool.insert(key, (Instant::now(), block));
            return Ok(vec![]);
        }
        let missing = || RpcError::new("Incomplete upload. Send the message again.");
        let (last, bytes) = pool.get_mut(&key).ok_or_else(missing)?;
        if bytes.len() as u64 != offset || bytes.len() + block.len() > MAX_TURN {
            return Err(missing());
        }
        *last = Instant::now();
        bytes.extend_from_slice(&block);
        Ok(if finish {
            pool.remove(&key).unwrap().1
        } else {
            vec![]
        })
    }
}

pub(super) fn decode(input: Value, body: Vec<u8>) -> Result<Vec<Upload>> {
    let Some(files) = input.as_array() else {
        return Err(RpcError::new("Expected an attachment list"));
    };
    if files.len() > MAX_FILES {
        return Err(RpcError::new("Attach up to 8 files at a time"));
    }
    let mut rest = body.as_slice();
    let uploads = files
        .iter()
        .map(|file| {
            let name = super::field(file, "name")?;
            if name.len() > 255
                || name.contains(['/', '\\'])
                || name.chars().any(char::is_control)
                || matches!(name, "." | "..")
            {
                return Err(RpcError::new("Invalid attachment name"));
            }
            let size = file["size"].as_u64().unwrap_or(0);
            if size == 0 || size > MAX_FILE as u64 || size > rest.len() as u64 {
                return Err(RpcError::new("Invalid attachment size (5 MiB maximum)"));
            }
            let (head, tail) = rest.split_at(size as usize);
            rest = tail;
            let bytes = head.to_vec();
            Ok(Upload {
                info: Attachment {
                    id: random_uuid(),
                    name: name.to_owned(),
                    size: bytes.len(),
                    mime: image_type(&bytes),
                    sha256: format!("{:x}", Sha256::digest(&bytes)),
                },
                bytes,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if !rest.is_empty() {
        return Err(RpcError::new("Unexpected attachment bytes"));
    }
    Ok(uploads)
}

pub(super) fn same(message: &Value, files: &[Upload]) -> bool {
    let previous = message["attachments"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    previous.len() == files.len()
        && previous
            .iter()
            .zip(files)
            .all(|(a, b)| a["name"] == b.info.name && a["sha256"] == b.info.sha256)
}

pub(super) struct Delivery {
    pub text: String,
    pub images: Vec<String>,
    pub metadata: Vec<Attachment>,
}

pub(super) fn store(
    data: &DataContext,
    text: String,
    files: Vec<Upload>,
    inline: bool,
) -> Result<Delivery> {
    let mut result = Delivery {
        text,
        images: vec![],
        metadata: vec![],
    };
    let mut paths = vec![];
    for Upload { info, bytes } in files {
        let file = path(data, &info.id, &info.name);
        if let Err(e) = data.publish_data_file(&file, &bytes, 0o600) {
            for stored in &result.metadata {
                let _ = std::fs::remove_file(path(data, &stored.id, &stored.name));
            }
            return Err(RpcError::new(format!("Unable to save attachment: {e}")));
        }
        if inline && info.mime.is_some() {
            result.images.push(file.to_string_lossy().into_owned());
        } else {
            paths.push(json!({"name":info.name, "path":file.to_string_lossy()}));
        }
        result.metadata.push(info);
    }
    if !paths.is_empty() {
        result
            .text
            .push_str(&format!("\n\nAttached local files: {}", json!(paths)));
    }
    Ok(result)
}

// The driver needs a real local path for text-only ACP agents. Never
// open a path supplied by a codec: derive it again from the chat record.
pub(super) async fn driver_image(
    view: Arc<View>,
    data: DataContext,
    path: String,
) -> std::result::Result<ConversationImage, String> {
    let id = std::path::Path::new(&path)
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.get(..36))
        .ok_or("Invalid image path")?;
    image(view, data, id.to_owned()).await
}

pub(super) async fn image(
    view: Arc<View>,
    data: DataContext,
    id: String,
) -> std::result::Result<ConversationImage, String> {
    const MISSING: &str = "Image unavailable in this chat";
    if id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return Err(MISSING.into());
    }
    let file = {
        let record = view.record.lock().unwrap();
        record
            .messages
            .iter()
            .filter(|m| m["role"] == "user")
            .filter_map(|m| m["attachments"].as_array())
            .flatten()
            .find(|f| f["id"] == id && f["mime"].is_string())
            .cloned()
            .ok_or(MISSING)?
    };
    tokio::task::spawn_blocking(move || {
        let source = path(&data, &id, file["name"].as_str().ok_or(MISSING)?);
        data.assert_safe_data_path(&source).map_err(|_| MISSING)?;
        let bytes = read_private_file(&source, MAX_FILE as u64, "Chat image")
            .map_err(|_| MISSING)?
            .ok_or(MISSING)?;
        let mime = image_type(&bytes).ok_or(MISSING)?;
        if file["mime"] != mime || file["sha256"] != format!("{:x}", Sha256::digest(&bytes)) {
            return Err(MISSING.to_owned());
        }
        Ok(ConversationImage {
            media_type: mime.into(),
            data: STANDARD.encode(bytes),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
