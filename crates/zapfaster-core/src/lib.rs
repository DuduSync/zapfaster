//! ZapFaster core: WhatsApp companion protocol + lightweight local archive.
//!
//! Runs one single-threaded Tokio runtime inside a dedicated native thread and
//! talks to the Android app through JNI. The archive is a tiny JSON file capped
//! by chat/message counts so memory and flash stay predictable on watches.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jstring;
use jni::JNIEnv;
use serde::{Deserialize, Serialize};
use whatsapp_rust::download::{DownloadLimits, DownloadParams, MediaType};
use whatsapp_rust::features::PresencePolicy;
use whatsapp_rust::media::{audio_message, AudioOptions};
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::presence::ReceiptType;
use whatsapp_rust::upload::UploadOptions;
use whatsapp_rust::wacore::history_sync::{HistorySyncStream, MAX_DECOMPRESSED};
use whatsapp_rust::wacore::store::DevicePropsOverride;
use whatsapp_rust::waproto::protobuf::Message as ProtobufMessage;
use whatsapp_rust::{HistorySyncAdmission, HistorySyncDecision, HistorySyncMetadata};
use whatsapp_rust::{ProfilePictureRequest, ProfilePictureTarget, ProfilePictureType};

const MAX_CHATS: usize = 60;
const MAX_MESSAGES_PER_CHAT: usize = 200;
const MAX_TEXT_CHARS: usize = 1000;
const MAX_QR_CHARS: usize = 600;

/// Keeps history sync cheap: accept the initial bootstrap and one recent
/// chunk, reject the rest (they cost CPU, RAM and radio on a watch).
struct HistoryDiet {
    recent_chunks: std::sync::atomic::AtomicU32,
}

const MAX_RECENT_CHUNKS: u32 = 12;

impl HistorySyncAdmission for HistoryDiet {
    fn decide(&self, metadata: &HistorySyncMetadata<'_>) -> HistorySyncDecision {
        match metadata.sync_type {
            Some(0) | Some(2) => HistorySyncDecision::Accept,
            Some(3) | Some(9) => {
                if self.recent_chunks.fetch_add(1, Ordering::Relaxed) < MAX_RECENT_CHUNKS {
                    HistorySyncDecision::Accept
                } else {
                    HistorySyncDecision::RejectAndAcknowledge
                }
            }
            _ => HistorySyncDecision::RejectAndAcknowledge,
        }
    }
}

// ---------------------------------------------------------------------------
// Android logging (logcat) + `log` bridge for whatsapp-rust
// ---------------------------------------------------------------------------

mod alog {
    pub fn write(prio: i32, tag: &str, msg: &str) {
        #[cfg(target_os = "android")]
        {
            use std::ffi::CString;
            extern "C" {
                fn __android_log_write(
                    prio: std::os::raw::c_int,
                    tag: *const std::os::raw::c_char,
                    text: *const std::os::raw::c_char,
                ) -> std::os::raw::c_int;
            }
            if let (Ok(t), Ok(m)) = (CString::new(tag), CString::new(msg.replace('\0', " "))) {
                unsafe {
                    __android_log_write(prio, t.as_ptr(), m.as_ptr());
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            eprintln!("[{prio}] {tag}: {msg}");
        }
    }
}

struct Logger;

impl log::Log for Logger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        alog::write(
            4,
            "ZapFasterCore",
            &format!("{}: {}", record.target(), record.args()),
        );
    }

    fn flush(&self) {}
}

static LOGGER: Logger = Logger;

fn init_logger() {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);
}

// ---------------------------------------------------------------------------
// Archive
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize, Deserialize, Default)]
struct StoredChat {
    id: String,
    name: String,
    last: String,
    ts: u64,
    unread: u32,
    group: bool,
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct StoredMsg {
    id: String,
    from_me: bool,
    sender: String,
    text: String,
    ts: u64,
    #[serde(default)]
    pending: bool,
    #[serde(default)]
    status: u8,
    #[serde(default)]
    raw: String,
}

#[derive(Default, Serialize, Deserialize)]
struct ArchiveData {
    #[serde(default)]
    chats: HashMap<String, StoredChat>,
    #[serde(default)]
    messages: HashMap<String, Vec<StoredMsg>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChatView<'a> {
    id: &'a str,
    name: &'a str,
    last: &'a str,
    ts: u64,
    unread: u32,
    group: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MsgView<'a> {
    id: &'a str,
    from_me: bool,
    sender: &'a str,
    text: &'a str,
    ts: u64,
    pending: bool,
    status: u8,
}

fn load_archive(dir: &Path) -> ArchiveData {
    let path = dir.join("archive.json");
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
        Err(_) => ArchiveData::default(),
    }
}

fn trim_chats(archive: &mut ArchiveData) {
    if archive.chats.len() <= MAX_CHATS {
        return;
    }
    let mut by_age: Vec<(String, u64)> = archive
        .chats
        .iter()
        .map(|(id, chat)| (id.clone(), chat.ts))
        .collect();
    by_age.sort_by(|a, b| b.1.cmp(&a.1));
    for (id, _) in by_age.into_iter().skip(MAX_CHATS) {
        archive.chats.remove(&id);
        archive.messages.remove(&id);
    }
}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        text.chars().take(max_chars).collect()
    }
}

fn jid_user(jid: &str) -> String {
    let user = jid.split('@').next().unwrap_or(jid);
    let user = user.split(':').next().unwrap_or(user);
    user.to_string()
}

fn pretty_jid(jid: &str) -> String {
    if jid.is_empty() {
        return String::new();
    }
    let user = jid_user(jid);
    if jid.ends_with("@g.us") {
        return "Grupo".to_string();
    }
    if jid.ends_with("@lid") && user.len() > 12 {
        return "Contato".to_string();
    }
    if !user.is_empty() && user.chars().all(|c| c.is_ascii_digit()) && user.len() >= 8 {
        format!("+{user}")
    } else {
        user
    }
}

fn is_ignored_chat(chat_id: &str) -> bool {
    chat_id.is_empty()
        || chat_id == "status@broadcast"
        || chat_id.ends_with("@newsletter")
        || chat_id.ends_with("@broadcast")
}

/// Short display text for any WhatsApp message body. Media is represented by
/// a placeholder in the MVP; captions are kept when present.
fn extract_text(msg: &wa::Message) -> String {
    let base = msg.get_base_message();

    if let Some(text) = base.conversation.as_deref() {
        let text = text.trim();
        if !text.is_empty() {
            return truncate(text, MAX_TEXT_CHARS);
        }
    }
    if let Some(ext) = base.extended_text_message.as_option() {
        if let Some(text) = ext.text.as_deref() {
            let text = text.trim();
            if !text.is_empty() {
                return truncate(text, MAX_TEXT_CHARS);
            }
        }
    }
    if let Some(img) = base.image_message.as_option() {
        let caption = img.caption.as_deref().unwrap_or("").trim();
        return if caption.is_empty() {
            "📷 Foto".to_string()
        } else {
            format!("📷 {}", truncate(caption, 300))
        };
    }
    if base.audio_message.as_option().is_some() {
        return "🎤 Áudio".to_string();
    }
    if base.sticker_message.as_option().is_some() {
        return "🏷️ Figurinha".to_string();
    }
    if let Some(video) = base.video_message.as_option() {
        let caption = video.caption.as_deref().unwrap_or("").trim();
        return if caption.is_empty() {
            "🎬 Vídeo".to_string()
        } else {
            format!("🎬 {}", truncate(caption, 300))
        };
    }
    if base.document_message.as_option().is_some() {
        return "📄 Documento".to_string();
    }
    if base.location_message.as_option().is_some() {
        return "📍 Localização".to_string();
    }
    if base.contact_message.as_option().is_some() {
        return "👤 Contato".to_string();
    }
    if base.poll_creation_message.as_option().is_some()
        || base.poll_creation_message_v2.as_option().is_some()
        || base.poll_creation_message_v3.as_option().is_some()
    {
        return "📊 Enquete".to_string();
    }
    "Mensagem".to_string()
}

fn raw_for_media(message: &wa::Message) -> String {
    let base = message.get_base_message();
    let has_media = base.audio_message.as_option().is_some()
        || base.image_message.as_option().is_some()
        || base.video_message.as_option().is_some()
        || base.document_message.as_option().is_some()
        || base.sticker_message.as_option().is_some();
    if !has_media {
        return String::new();
    }
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(message.encode_to_vec())
}

// ---------------------------------------------------------------------------
// History sync (streamed, one conversation at a time)
// ---------------------------------------------------------------------------

struct HistoryChat {
    id: String,
    name: String,
    unread: u32,
    group: bool,
    last_ts: u64,
    last: String,
    messages: Vec<StoredMsg>,
}

struct ParsedHistory {
    chats: Vec<HistoryChat>,
    push_names: HashMap<String, String>,
}

fn parse_history_conversation(conv: &wa::Conversation) -> Option<HistoryChat> {
    let id = conv.id.clone();
    if is_ignored_chat(&id) {
        return None;
    }
    let group = id.ends_with("@g.us");
    let mut name = conv
        .display_name
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| conv.name.clone().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let unread = conv.unread_count.unwrap_or(0);
    let mut messages = Vec::new();
    let mut contact_push_name = String::new();
    for entry in &conv.messages {
        let Some(info) = entry.message.as_option() else {
            continue;
        };
        let Some(key) = info.key.as_option() else {
            continue;
        };
        let Some(body) = info.message.as_option() else {
            continue;
        };
        let msg_id = key.id.clone().unwrap_or_default();
        if msg_id.is_empty() {
            continue;
        }
        let from_me = key.from_me.unwrap_or(false);
        let ts = info.message_timestamp.unwrap_or(0);
        let participant = key.participant.clone().unwrap_or_default();
        let sender = if from_me {
            "Você".to_string()
        } else if let Some(push_name) = info.push_name.clone().filter(|s| !s.is_empty()) {
            if contact_push_name.is_empty() {
                contact_push_name = push_name.clone();
            }
            push_name
        } else if !participant.is_empty() {
            pretty_jid(&participant)
        } else {
            String::new()
        };
        messages.push(StoredMsg {
            id: msg_id,
            from_me,
            sender,
            text: extract_text(body),
            ts,
            pending: false,
            status: 0,
            raw: raw_for_media(body),
        });
    }
    if name.is_empty() {
        name = contact_push_name;
    }
    messages.sort_by_key(|m| m.ts);
    if messages.len() > MAX_MESSAGES_PER_CHAT {
        let cut = messages.len() - MAX_MESSAGES_PER_CHAT;
        messages.drain(0..cut);
    }
    let last = messages.last().map(|m| m.text.clone()).unwrap_or_default();
    let last_ts = conv
        .last_msg_timestamp
        .or(conv.conversation_timestamp)
        .unwrap_or_else(|| messages.last().map(|m| m.ts).unwrap_or(0));
    Some(HistoryChat {
        id,
        name,
        unread,
        group,
        last_ts,
        last,
        messages,
    })
}

fn parse_history(compressed: &[u8], max_decompressed: u64) -> ParsedHistory {
    let mut stream = HistorySyncStream::new(compressed, max_decompressed);
    let mut chats = Vec::new();
    loop {
        match stream.next_conversation() {
            Ok(Some(conv)) => {
                if let Some(chat) = parse_history_conversation(&conv) {
                    chats.push(chat);
                }
            }
            Ok(None) => break,
            Err(error) => {
                log::warn!("history stream error: {error}");
                break;
            }
        }
    }
    let mut push_names = HashMap::new();
    match stream.remainder() {
        Ok(rest) => {
            for entry in &rest.pushnames {
                if let (Some(id), Some(name)) = (entry.id.as_deref(), entry.pushname.as_deref()) {
                    if !id.is_empty() && !name.is_empty() {
                        push_names.insert(id.to_string(), name.to_string());
                    }
                }
            }
        }
        Err(error) => log::warn!("history remainder error: {error}"),
    }
    ParsedHistory { chats, push_names }
}

// ---------------------------------------------------------------------------
// Core state
// ---------------------------------------------------------------------------

struct Core {
    jvm: jni::JavaVM,
    callback: GlobalRef,
    files_dir: PathBuf,
    archive: Mutex<ArchiveData>,
    state: Mutex<String>,
    qr: Mutex<Option<String>>,
    client: Mutex<Option<Arc<Client>>>,
    runtime: Mutex<Option<tokio::runtime::Handle>>,
    logged_out: AtomicBool,
}

impl Core {
    fn emit(&self, value: serde_json::Value) {
        let payload = value.to_string();
        let mut env = match self.jvm.attach_current_thread_permanently() {
            Ok(env) => env,
            Err(_) => return,
        };
        let jstr = match env.new_string(payload) {
            Ok(s) => s,
            Err(_) => {
                let _ = env.exception_clear();
                return;
            }
        };
        let obj = JObject::from(jstr);
        if env
            .call_method(
                self.callback.as_obj(),
                "onEvent",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&obj)],
            )
            .is_err()
        {
            let _ = env.exception_clear();
        }
    }

    fn set_state(&self, state: &str) {
        if let Ok(mut current) = self.state.lock() {
            *current = state.to_string();
        }
    }

    fn emit_state(&self) {
        let state = self
            .state
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "error".to_string());
        self.emit(serde_json::json!({ "type": "state", "state": state }));
    }

    fn save_archive(&self) {
        if let Ok(archive) = self.archive.lock() {
            if let Ok(json) = serde_json::to_string(&*archive) {
                let tmp = self.files_dir.join("archive.json.tmp");
                let dst = self.files_dir.join("archive.json");
                if fs::write(&tmp, json).is_ok() {
                    let _ = fs::rename(tmp, dst);
                }
            }
        }
    }

    fn snapshot_json(&self) -> String {
        let state = self
            .state
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "starting".to_string());
        let qr = self
            .qr
            .lock()
            .ok()
            .and_then(|q| q.clone())
            .unwrap_or_default();
        serde_json::json!({ "state": state, "qr": qr }).to_string()
    }

    fn chats_json(&self) -> String {
        let archive = match self.archive.lock() {
            Ok(a) => a,
            Err(_) => return "[]".to_string(),
        };
        let mut chats: Vec<&StoredChat> = archive.chats.values().collect();
        chats.sort_by(|a, b| b.ts.cmp(&a.ts));
        let views: Vec<ChatView> = chats
            .into_iter()
            .map(|c| ChatView {
                id: &c.id,
                name: &c.name,
                last: &c.last,
                ts: c.ts,
                unread: c.unread,
                group: c.group,
            })
            .collect();
        serde_json::to_string(&views).unwrap_or_else(|_| "[]".to_string())
    }

    fn messages_json(&self, chat_id: &str) -> String {
        let archive = match self.archive.lock() {
            Ok(a) => a,
            Err(_) => return "[]".to_string(),
        };
        let Some(messages) = archive.messages.get(chat_id) else {
            return "[]".to_string();
        };
        let views: Vec<MsgView> = messages
            .iter()
            .map(|m| MsgView {
                id: &m.id,
                from_me: m.from_me,
                sender: &m.sender,
                text: &m.text,
                ts: m.ts,
                pending: m.pending,
                status: m.status,
            })
            .collect();
        serde_json::to_string(&views).unwrap_or_else(|_| "[]".to_string())
    }

    fn apply_history(&self, parsed: ParsedHistory) {
        let ParsedHistory {
            chats,
            push_names: _,
        } = parsed;
        if let Ok(mut archive) = self.archive.lock() {
            for chat in chats {
                let mut name = chat.name;
                if name.is_empty() {
                    name = if chat.group {
                        "Grupo".to_string()
                    } else {
                        pretty_jid(&chat.id)
                    };
                }
                let entry = archive.messages.entry(chat.id.clone()).or_default();
                for msg in chat.messages {
                    if !entry.iter().any(|existing| existing.id == msg.id) {
                        entry.push(msg);
                    }
                }
                entry.sort_by_key(|m| m.ts);
                if entry.len() > MAX_MESSAGES_PER_CHAT {
                    let cut = entry.len() - MAX_MESSAGES_PER_CHAT;
                    entry.drain(0..cut);
                }
                let last_msg = entry.last().cloned().unwrap_or_default();
                let existing = archive.chats.get(&chat.id).cloned();
                let last_text = if chat.last.is_empty() {
                    existing
                        .as_ref()
                        .map(|c| c.last.clone())
                        .unwrap_or_else(|| last_msg.text.clone())
                } else {
                    chat.last
                };
                let last_ts = chat
                    .last_ts
                    .max(existing.as_ref().map(|c| c.ts).unwrap_or(0))
                    .max(last_msg.ts);
                let unread = existing
                    .as_ref()
                    .map(|c| c.unread.max(chat.unread))
                    .unwrap_or(chat.unread);
                archive.chats.insert(
                    chat.id.clone(),
                    StoredChat {
                        id: chat.id,
                        name,
                        last: last_text,
                        ts: last_ts,
                        unread,
                        group: chat.group,
                    },
                );
            }
            trim_chats(&mut archive);
        }
        self.save_archive();
        self.emit(serde_json::json!({ "type": "refresh" }));
    }

    fn on_qr(&self, code: String) {
        let matrix = make_qr_matrix(&code);
        if let Ok(mut qr) = self.qr.lock() {
            *qr = matrix;
        }
        self.set_state("unlinked");
        self.emit_state();
    }

    fn on_connected(&self, client: Arc<Client>) {
        if let Ok(mut slot) = self.client.lock() {
            *slot = Some(client);
        }
        if let Ok(mut qr) = self.qr.lock() {
            *qr = None;
        }
        self.set_state("connected");
        self.emit_state();
    }

    fn on_logged_out(&self) {
        if let Ok(mut slot) = self.client.lock() {
            *slot = None;
        }
        if let Ok(mut qr) = self.qr.lock() {
            *qr = None;
        }
        self.logged_out.store(true, Ordering::SeqCst);
        self.set_state("logged_out");
        self.emit_state();
    }

    fn on_live_message(&self, ctx: MessageContext) {
        let info = &ctx.info;
        let chat_id = info.source.chat.to_string();
        if is_ignored_chat(&chat_id) {
            return;
        }
        let from_me = info.source.is_from_me;
        let text = extract_text(&ctx.message);
        let ts = info.timestamp.as_secs().max(0) as u64;
        let push_name = info.push_name.to_string();
        let sender_jid = info.source.sender.to_string();
        let sender = if from_me {
            "Você".to_string()
        } else if !push_name.is_empty() {
            push_name.clone()
        } else {
            pretty_jid(&sender_jid)
        };
        let msg_id = info.id.to_string();
        let group = chat_id.ends_with("@g.us") || info.source.is_group;

        let mut chat_name = String::new();
        if let Ok(mut archive) = self.archive.lock() {
            let existing_name = archive
                .chats
                .get(&chat_id)
                .map(|c| c.name.clone())
                .filter(|n| !n.is_empty());
            chat_name = existing_name.unwrap_or_else(|| {
                if group {
                    "Grupo".to_string()
                } else if !push_name.is_empty() {
                    push_name.clone()
                } else {
                    pretty_jid(&chat_id)
                }
            });
            let messages = archive.messages.entry(chat_id.clone()).or_default();
            let mut confirmed_pending = false;
            if from_me {
                if let Some(last) = messages.last_mut() {
                    if last.pending && last.from_me && last.text == text {
                        last.id = msg_id.clone();
                        last.ts = ts;
                        last.pending = false;
                        confirmed_pending = true;
                    }
                }
            }
            if !confirmed_pending && !messages.iter().any(|m| m.id == msg_id) {
                messages.push(StoredMsg {
                    id: msg_id.clone(),
                    from_me,
                    sender: sender.clone(),
                    text: text.clone(),
                    ts,
                    pending: false,
                    status: 0,
                    raw: raw_for_media(&ctx.message),
                });
                messages.sort_by_key(|m| m.ts);
                if messages.len() > MAX_MESSAGES_PER_CHAT {
                    let cut = messages.len() - MAX_MESSAGES_PER_CHAT;
                    messages.drain(0..cut);
                }
            }
            let entry = archive
                .chats
                .entry(chat_id.clone())
                .or_insert_with(|| StoredChat {
                    id: chat_id.clone(),
                    name: chat_name.clone(),
                    last: String::new(),
                    ts: 0,
                    unread: 0,
                    group,
                });
            entry.last = text.clone();
            entry.ts = entry.ts.max(ts);
            if !from_me {
                entry.unread = entry.unread.saturating_add(1);
            }
            chat_name = entry.name.clone();
            trim_chats(&mut archive);
        }
        self.save_archive();
        self.emit(serde_json::json!({
            "type": "message",
            "chat": chat_id,
            "chatName": chat_name,
            "sender": sender,
            "text": text,
            "ts": ts,
            "fromMe": from_me,
            "id": msg_id,
            "group": group,
        }));
    }

    fn mark_read(&self, chat_id: &str) {
        if let Ok(mut archive) = self.archive.lock() {
            if let Some(chat) = archive.chats.get_mut(chat_id) {
                if chat.unread != 0 {
                    chat.unread = 0;
                    drop(archive);
                    self.save_archive();
                }
            }
        }
    }

    fn download_audio(self: &Arc<Self>, msg_id: &str) {
        use base64::Engine;
        let raw = match self.archive.lock() {
            Ok(archive) => archive
                .messages
                .values()
                .flat_map(|messages| messages.iter())
                .find(|m| m.id == msg_id)
                .map(|m| m.raw.clone())
                .unwrap_or_default(),
            Err(_) => String::new(),
        };
        if raw.is_empty() {
            self.emit(serde_json::json!({ "type": "error", "message": "Áudio indisponível" }));
            return;
        }
        let bytes = match base64::engine::general_purpose::STANDARD.decode(raw) {
            Ok(bytes) => bytes,
            Err(_) => return,
        };
        let message = match wa::Message::decode(&mut &bytes[..]) {
            Ok(message) => message,
            Err(_) => return,
        };
        let base = message.get_base_message();
        let Some(audio) = base.audio_message.as_option() else {
            return;
        };
        let path = audio.direct_path.clone().unwrap_or_default();
        let key = audio.media_key.clone().unwrap_or_default();
        let sha = audio.file_sha256.clone().unwrap_or_default();
        let enc_sha = audio.file_enc_sha256.clone().unwrap_or_default();
        let length = audio.file_length.unwrap_or(0);
        let params = match DownloadParams::encrypted(
            &path,
            &key,
            &sha,
            &enc_sha,
            length,
            MediaType::Audio,
        ) {
            Ok(params) => params,
            Err(error) => {
                self.emit(serde_json::json!({
                    "type": "error",
                    "message": format!("Áudio inválido: {error}"),
                }));
                return;
            }
        };
        let client = self.client.lock().ok().and_then(|c| c.clone());
        let handle = self.runtime.lock().ok().and_then(|h| h.clone());
        let (Some(client), Some(handle)) = (client, handle) else {
            self.emit(serde_json::json!({ "type": "error", "message": "Sem conexão" }));
            return;
        };
        let this = Arc::clone(self);
        let id = msg_id.to_string();
        handle.spawn(async move {
            match client.download(&params, DownloadLimits::default()).await {
                Ok(decrypted) => {
                    let safe: String = id
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                        .collect();
                    let dir = this.files_dir.join("cache");
                    if std::fs::create_dir_all(&dir).is_ok() {
                        let out = dir.join(format!("audio-{safe}.ogg"));
                        if std::fs::write(&out, decrypted).is_ok() {
                            this.emit(serde_json::json!({
                                "type": "media",
                                "kind": "audio",
                                "path": out.to_string_lossy(),
                                "msgId": id,
                            }));
                            return;
                        }
                    }
                    this.emit(serde_json::json!({
                        "type": "error",
                        "message": "Não foi possível salvar o áudio",
                    }));
                }
                Err(error) => {
                    log::warn!("audio download failed: {error}");
                    this.emit(serde_json::json!({
                        "type": "error",
                        "message": format!("Falha no áudio: {error}"),
                    }));
                }
            }
        });
    }

    fn send_voice(self: &Arc<Self>, chat_id: &str, path: &str, duration_ms: u64) {
        let jid: Jid = match chat_id.parse() {
            Ok(jid) => jid,
            Err(_) => {
                self.emit(serde_json::json!({ "type": "error", "message": "Conversa inválida" }));
                return;
            }
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.emit(
                    serde_json::json!({ "type": "error", "message": "Áudio não encontrado" }),
                );
                return;
            }
        };
        let client = self.client.lock().ok().and_then(|c| c.clone());
        let handle = self.runtime.lock().ok().and_then(|h| h.clone());
        let (Some(client), Some(handle)) = (client, handle) else {
            self.emit(serde_json::json!({ "type": "error", "message": "Sem conexão" }));
            return;
        };
        let ts = now_secs();
        let local_id = format!("local-{ts}");
        if let Ok(mut archive) = self.archive.lock() {
            if let Some(entry) = archive.chats.get_mut(chat_id) {
                entry.last = "🎤 Áudio".to_string();
                entry.ts = ts;
            }
            let messages = archive.messages.entry(chat_id.to_string()).or_default();
            messages.push(StoredMsg {
                id: local_id.clone(),
                from_me: true,
                sender: "Você".to_string(),
                text: "🎤 Áudio".to_string(),
                ts,
                pending: true,
                status: 0,
                raw: String::new(),
            });
        }
        self.save_archive();
        self.emit(serde_json::json!({ "type": "refresh" }));

        let this = Arc::clone(self);
        let chat = chat_id.to_string();
        handle.spawn(async move {
            match client
                .upload(bytes, MediaType::Audio, UploadOptions::default())
                .await
            {
                Ok(upload) => {
                    let mut options = AudioOptions::default();
                    options.ptt = Some(true);
                    options.duration_seconds = Some((duration_ms / 1000) as u32);
                    let message = audio_message(upload, options);
                    match client.send_message(jid, message).await {
                        Ok(sent) => {
                            let real_id = sent.message_id.as_str().to_string();
                            if let Ok(mut archive) = this.archive.lock() {
                                if let Some(messages) = archive.messages.get_mut(&chat) {
                                    if let Some(m) = messages.iter_mut().find(|m| m.id == local_id)
                                    {
                                        m.id = real_id;
                                        m.pending = false;
                                        m.status = 1;
                                    }
                                }
                            }
                            this.save_archive();
                            this.emit(serde_json::json!({ "type": "refresh" }));
                        }
                        Err(error) => {
                            this.emit(serde_json::json!({
                                "type": "error",
                                "message": format!("Falha ao enviar áudio: {error}"),
                            }));
                        }
                    }
                }
                Err(error) => {
                    this.emit(serde_json::json!({
                        "type": "error",
                        "message": format!("Falha no upload: {error}"),
                    }));
                }
            }
        });
    }

    fn fetch_avatar(self: &Arc<Self>, chat_id: &str) {
        let jid: Jid = match chat_id.parse() {
            Ok(jid) => jid,
            Err(_) => return,
        };
        let client = self.client.lock().ok().and_then(|c| c.clone());
        let handle = self.runtime.lock().ok().and_then(|h| h.clone());
        let (Some(client), Some(handle)) = (client, handle) else {
            return;
        };
        let this = Arc::clone(self);
        let chat = chat_id.to_string();
        handle.spawn(async move {
            let target = if chat.ends_with("@g.us") {
                ProfilePictureTarget::Group(&jid)
            } else {
                ProfilePictureTarget::Contact(&jid)
            };
            match client
                .pictures()
                .lookup(ProfilePictureRequest::new(
                    target,
                    ProfilePictureType::Preview,
                ))
                .await
            {
                Ok(lookup) => {
                    if let Some(picture) = lookup.found() {
                        log::info!("avatar found for {chat}");
                        this.emit(serde_json::json!({
                            "type": "avatar",
                            "chat": chat,
                            "url": picture.url,
                        }));
                    } else {
                        log::info!("avatar not found/unauthorized for {chat}: {lookup:?}");
                        let fallback = client
                            .pictures()
                            .lookup(ProfilePictureRequest::new(target, ProfilePictureType::Full))
                            .await;
                        if let Ok(full) = fallback {
                            if let Some(picture) = full.found() {
                                this.emit(serde_json::json!({
                                    "type": "avatar",
                                    "chat": chat,
                                    "url": picture.url,
                                }));
                            }
                        }
                    }
                }
                Err(error) => log::warn!("avatar lookup failed for {chat}: {error}"),
            }
        });
    }

    fn send_text(self: &Arc<Self>, chat_id: &str, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let jid: Jid = match chat_id.parse() {
            Ok(jid) => jid,
            Err(_) => {
                self.emit(serde_json::json!({ "type": "error", "message": "Conversa inválida" }));
                return;
            }
        };
        let client = self.client.lock().ok().and_then(|c| c.clone());
        let handle = self.runtime.lock().ok().and_then(|h| h.clone());
        let (Some(client), Some(handle)) = (client, handle) else {
            self.emit(serde_json::json!({ "type": "error", "message": "Sem conexão" }));
            return;
        };
        let ts = now_secs();
        let local_id = format!("local-{ts}");
        if let Ok(mut archive) = self.archive.lock() {
            if let Some(entry) = archive.chats.get_mut(chat_id) {
                entry.last = text.to_string();
                entry.ts = ts;
            }
            let messages = archive.messages.entry(chat_id.to_string()).or_default();
            messages.push(StoredMsg {
                id: local_id.clone(),
                from_me: true,
                sender: "Você".to_string(),
                text: text.to_string(),
                ts,
                pending: true,
                status: 0,
                raw: String::new(),
            });
            if messages.len() > MAX_MESSAGES_PER_CHAT {
                let cut = messages.len() - MAX_MESSAGES_PER_CHAT;
                messages.drain(0..cut);
            }
        }
        self.save_archive();
        self.emit(serde_json::json!({ "type": "refresh" }));

        let this = Arc::clone(self);
        let chat = chat_id.to_string();
        let body = text.to_string();
        handle.spawn(async move {
            match client.send_text(jid, body).await {
                Ok(sent) => {
                    let real_id = sent.message_id.as_str().to_string();
                    if let Ok(mut archive) = this.archive.lock() {
                        if let Some(messages) = archive.messages.get_mut(&chat) {
                            if let Some(message) = messages.iter_mut().find(|m| m.id == local_id) {
                                message.id = real_id;
                                message.pending = false;
                                message.status = 1;
                            }
                        }
                    }
                    this.save_archive();
                    this.emit(serde_json::json!({ "type": "refresh" }));
                }
                Err(error) => {
                    log::warn!("send failed: {error}");
                    if let Ok(mut archive) = this.archive.lock() {
                        if let Some(messages) = archive.messages.get_mut(&chat) {
                            messages.retain(|m| m.id != local_id);
                        }
                    }
                    this.save_archive();
                    this.emit(serde_json::json!({
                        "type": "error",
                        "message": format!("Falha ao enviar: {error}"),
                    }));
                    this.emit(serde_json::json!({ "type": "refresh" }));
                }
            }
        });
    }

    async fn on_bot_event(self: &Arc<Self>, event: Arc<Event>) {
        match &*event {
            Event::HistorySync(lazy) => {
                let bytes = lazy.compressed_bytes().clone();
                let size = lazy.decompressed_size();
                let max = if size == 0 {
                    MAX_DECOMPRESSED
                } else {
                    size as u64
                };
                let core = Arc::clone(self);
                let parsed = tokio::task::spawn_blocking(move || parse_history(&bytes, max)).await;
                if let Ok(parsed) = parsed {
                    core.apply_history(parsed);
                }
            }
            Event::ServerAck(ack) => {
                let is_message = ack
                    .class
                    .as_deref()
                    .map(|c| c == "message")
                    .unwrap_or(false);
                if is_message && ack.error.is_none() {
                    let mut changed = false;
                    if let Ok(mut archive) = self.archive.lock() {
                        for messages in archive.messages.values_mut() {
                            for message in messages.iter_mut() {
                                if message.id == ack.id && message.status < 1 {
                                    message.pending = false;
                                    message.status = 1;
                                    changed = true;
                                }
                            }
                        }
                    }
                    if changed {
                        self.save_archive();
                        self.emit(serde_json::json!({ "type": "refresh" }));
                    }
                }
            }
            Event::Receipt(receipt) => {
                let status = match receipt.r#type {
                    ReceiptType::Delivered | ReceiptType::Sent => Some(2),
                    ReceiptType::Read | ReceiptType::Played => Some(3),
                    _ => None,
                };
                if let Some(status) = status {
                    let mut changed = false;
                    if let Ok(mut archive) = self.archive.lock() {
                        for messages in archive.messages.values_mut() {
                            for message in messages.iter_mut() {
                                if receipt
                                    .message_ids
                                    .iter()
                                    .any(|id| id.as_str() == message.id)
                                    && message.status < status
                                {
                                    message.status = status;
                                    changed = true;
                                }
                            }
                        }
                    }
                    if changed {
                        self.save_archive();
                        self.emit(serde_json::json!({ "type": "refresh" }));
                    }
                }
            }
            Event::Disconnected(_) => {
                log::info!("connection dropped, auto-reconnect active");
            }
            Event::LoggedOut(_) => {
                log::info!("logged out");
                self.on_logged_out();
            }
            Event::ConnectFailure(failure) if failure.reason.is_logged_out() => {
                log::info!("connect failure logged out: {:?}", failure.reason);
                self.on_logged_out();
            }
            _ => {}
        }
    }

    async fn run_bot(self: Arc<Self>) {
        self.set_state("connecting");
        self.emit_state();

        let db_path = self.files_dir.join("zapfaster.db");
        let db_url = db_path.to_string_lossy().to_string();
        let store = match SqliteStore::open(&db_url).await {
            Ok(store) => store,
            Err(error) => {
                log::error!("open store failed: {error}");
                self.set_state("error");
                self.emit(serde_json::json!({
                    "type": "error",
                    "message": format!("Falha ao abrir sessão: {error}"),
                }));
                self.emit_state();
                return;
            }
        };

        let c_qr = Arc::clone(&self);
        let c_conn = Arc::clone(&self);
        let c_out = Arc::clone(&self);
        let c_msg = Arc::clone(&self);
        let c_ev = Arc::clone(&self);

        let builder = Bot::builder()
            .with_backend(store)
            .with_presence_policy(PresencePolicy::Manual)
            .with_history_sync_admission(HistoryDiet {
                recent_chunks: std::sync::atomic::AtomicU32::new(0),
            })
            .with_device_props(
                DevicePropsOverride::new()
                    .with_os("ZapFaster")
                    .with_version(app_version())
                    .with_platform_type(wa::device_props::PlatformType::DESKTOP),
            )
            .on_qr_code(move |code, _timeout| {
                let core = Arc::clone(&c_qr);
                async move { core.on_qr(code) }
            })
            .on_connected(move |client| {
                let core = Arc::clone(&c_conn);
                async move { core.on_connected(client) }
            })
            .on_logged_out(move |_info| {
                let core = Arc::clone(&c_out);
                async move { core.on_logged_out() }
            })
            .on_message(move |ctx| {
                let core = Arc::clone(&c_msg);
                async move { core.on_live_message(ctx) }
            })
            .on_event_for(
                &[
                    EventKind::HistorySync,
                    EventKind::ServerAck,
                    EventKind::Receipt,
                    EventKind::Disconnected,
                    EventKind::LoggedOut,
                    EventKind::ConnectFailure,
                ],
                move |event, _client| {
                    let core = Arc::clone(&c_ev);
                    async move { core.on_bot_event(event).await }
                },
            );

        match builder.build().await {
            Ok(bot) => {
                let reason = bot.run().await;
                log::info!("bot run finished: {reason:?}");
                let dbg = format!("{reason:?}");
                if dbg.contains("LoggedOut")
                    || dbg.contains("AccountLocked")
                    || dbg.contains("UnknownLogout")
                    || dbg.contains("401")
                {
                    self.on_logged_out();
                }
            }
            Err(error) => {
                log::error!("bot build failed: {error}");
                self.set_state("error");
                self.emit(serde_json::json!({
                    "type": "error",
                    "message": format!("Falha ao iniciar: {error}"),
                }));
                self.emit_state();
            }
        }
    }
}

fn app_version() -> wa::device_props::AppVersion {
    let mut parts = env!("CARGO_PKG_VERSION")
        .split('.')
        .map(|part| part.parse::<u32>().ok());
    let mut proto = wa::device_props::AppVersion::default();
    proto.primary = parts.next().flatten();
    proto.secondary = parts.next().flatten();
    proto.tertiary = parts.next().flatten();
    proto
}

fn make_qr_matrix(code: &str) -> Option<String> {
    let code = qrcode::QrCode::new(code.as_bytes()).ok()?;
    let width = code.width();
    let colors = code.to_colors();
    let mut out = String::with_capacity((width + 1) * width);
    for y in 0..width {
        for x in 0..width {
            out.push(if colors[y * width + x] == qrcode::Color::Dark {
                '1'
            } else {
                '0'
            });
        }
        out.push('\n');
    }
    Some(out)
}

static CORE: OnceLock<Arc<Core>> = OnceLock::new();

fn start_core(jvm: jni::JavaVM, callback: GlobalRef, files_dir: PathBuf) -> Result<(), String> {
    if CORE.get().is_some() {
        return Ok(());
    }
    let _ = fs::create_dir_all(&files_dir);
    let archive = load_archive(&files_dir);
    let core = Arc::new(Core {
        jvm,
        callback,
        files_dir,
        archive: Mutex::new(archive),
        state: Mutex::new("starting".to_string()),
        qr: Mutex::new(None),
        client: Mutex::new(None),
        runtime: Mutex::new(None),
        logged_out: AtomicBool::new(false),
    });
    CORE.set(Arc::clone(&core))
        .map_err(|_| "core already started".to_string())?;

    let thread_core = Arc::clone(&core);
    std::thread::Builder::new()
        .name("zapfaster-core".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .max_blocking_threads(2)
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    log::error!("runtime build failed: {error}");
                    thread_core.set_state("error");
                    thread_core.emit_state();
                    return;
                }
            };
            if let Ok(mut slot) = thread_core.runtime.lock() {
                *slot = Some(runtime.handle().clone());
            }
            runtime.block_on(async {
                let mut resets = 0u32;
                loop {
                    let core = Arc::clone(&thread_core);
                    core.logged_out.store(false, Ordering::SeqCst);
                    Arc::clone(&core).run_bot().await;
                    if resets < 5 {
                        resets += 1;
                        log::info!(
                            "bot stopped; clearing session for fresh pairing (reset {resets})"
                        );
                        let db = core.files_dir.join("zapfaster.db");
                        for suffix in ["", "-wal", "-shm"] {
                            let _ = std::fs::remove_file(format!("{}{}", db.display(), suffix));
                        }
                        core.set_state("starting");
                        core.emit_state();
                        continue;
                    }
                    break;
                }
            });
        })
        .map_err(|error| error.to_string())?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Direct Rust UI API (no JNI hop for reading/sending)
// ---------------------------------------------------------------------------

pub fn ui_snapshot() -> String {
    CORE.get()
        .map(|c| c.snapshot_json())
        .unwrap_or_else(|| r#"{"state":"starting","qr":""}"#.to_string())
}

pub fn ui_chats() -> String {
    CORE.get()
        .map(|c| c.chats_json())
        .unwrap_or_else(|| "[]".to_string())
}

pub fn ui_messages(chat_id: &str) -> String {
    CORE.get()
        .map(|c| c.messages_json(chat_id))
        .unwrap_or_else(|| "[]".to_string())
}

pub fn ui_send_text(chat_id: &str, text: &str) {
    if let Some(core) = CORE.get() {
        core.send_text(chat_id, text);
    }
}

pub fn ui_mark_read(chat_id: &str) {
    if let Some(core) = CORE.get() {
        core.mark_read(chat_id);
    }
}

pub fn ui_download_audio(msg_id: &str) {
    if let Some(core) = CORE.get() {
        core.download_audio(msg_id);
    }
}

pub fn ui_send_voice(chat_id: &str, path: &str, duration_ms: u64) {
    if let Some(core) = CORE.get() {
        core.send_voice(chat_id, path, duration_ms);
    }
}

pub fn ui_fetch_avatar(chat_id: &str) {
    if let Some(core) = CORE.get() {
        core.fetch_avatar(chat_id);
    }
}

// ---------------------------------------------------------------------------
// JNI
// ---------------------------------------------------------------------------

fn to_jstring(env: &mut JNIEnv, value: &str) -> jstring {
    match env.new_string(value) {
        Ok(jstr) => jstr.into_raw(),
        Err(_) => {
            let _ = env.exception_clear();
            std::ptr::null_mut()
        }
    }
}

fn jstring_arg(env: &mut JNIEnv, value: &JString) -> Option<String> {
    match env.get_string(value) {
        Ok(s) => Some(s.into()),
        Err(_) => {
            let _ = env.exception_clear();
            None
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeStart(
    mut env: JNIEnv,
    _class: JClass,
    callback: JObject,
    files_dir: JString,
) {
    init_logger();
    let Some(files) = jstring_arg(&mut env, &files_dir) else {
        return;
    };
    let jvm = match env.get_java_vm() {
        Ok(jvm) => jvm,
        Err(error) => {
            log::error!("get_java_vm failed: {error}");
            return;
        }
    };
    let callback = match env.new_global_ref(callback) {
        Ok(callback) => callback,
        Err(error) => {
            log::error!("callback ref failed: {error}");
            return;
        }
    };
    if let Err(error) = start_core(jvm, callback, PathBuf::from(files)) {
        log::error!("start_core failed: {error}");
    }
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeSnapshot(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let json = match CORE.get() {
        Some(core) => core.snapshot_json(),
        None => r#"{"state":"starting","qr":""}"#.to_string(),
    };
    to_jstring(&mut env, &json)
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeChats(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let json = match CORE.get() {
        Some(core) => core.chats_json(),
        None => "[]".to_string(),
    };
    to_jstring(&mut env, &json)
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeMessages(
    mut env: JNIEnv,
    _class: JClass,
    chat_id: JString,
) -> jstring {
    let Some(chat_id) = jstring_arg(&mut env, &chat_id) else {
        return to_jstring(&mut env, "[]");
    };
    let json = match CORE.get() {
        Some(core) => core.messages_json(&chat_id),
        None => "[]".to_string(),
    };
    to_jstring(&mut env, &json)
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeSendText(
    mut env: JNIEnv,
    _class: JClass,
    chat_id: JString,
    text: JString,
) {
    let (Some(chat_id), Some(text)) = (
        jstring_arg(&mut env, &chat_id),
        jstring_arg(&mut env, &text),
    ) else {
        return;
    };
    if let Some(core) = CORE.get() {
        core.send_text(&chat_id, &text);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeSendVoice(
    mut env: JNIEnv,
    _class: JClass,
    chat_id: JString,
    path: JString,
    duration_ms: i64,
) {
    let (Some(chat_id), Some(path)) = (
        jstring_arg(&mut env, &chat_id),
        jstring_arg(&mut env, &path),
    ) else {
        return;
    };
    if let Some(core) = CORE.get() {
        core.send_voice(&chat_id, &path, duration_ms.max(0) as u64);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeFetchAvatar(
    mut env: JNIEnv,
    _class: JClass,
    chat_id: JString,
) {
    let Some(chat_id) = jstring_arg(&mut env, &chat_id) else {
        return;
    };
    if let Some(core) = CORE.get() {
        core.fetch_avatar(&chat_id);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeDownloadAudio(
    mut env: JNIEnv,
    _class: JClass,
    msg_id: JString,
) {
    let Some(msg_id) = jstring_arg(&mut env, &msg_id) else {
        return;
    };
    if let Some(core) = CORE.get() {
        core.download_audio(&msg_id);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_dudusync_zapfaster_Core_nativeMarkRead(
    mut env: JNIEnv,
    _class: JClass,
    chat_id: JString,
) {
    let Some(chat_id) = jstring_arg(&mut env, &chat_id) else {
        return;
    };
    if let Some(core) = CORE.get() {
        core.mark_read(&chat_id);
    }
}

// Keep unused constants/imports referenced when features change.
#[allow(dead_code)]
fn _unused(_: &Path) -> usize {
    MAX_QR_CHARS
}
