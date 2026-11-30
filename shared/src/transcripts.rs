//! Purpose: Saves chat transcripts and model-bound chat metadata so history and empty-chat rules survive a restart.
//!
//! A chat is persisted only once it holds at least one message turn, so an empty
//! "New chat" never accumulates on disk. Transcripts store the visible text and
//! the reasoning text the provider returned; nothing else (no keys, no headers).

use serde_json::{json, Value};

use crate::model_catalog::CatalogModel;
use crate::storage::{self, Area, SaveError};

pub const MAX_TITLE_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoredChat {
    pub id: u32,
    pub title: String,
    pub mode: u8,
    pub model: Option<String>,
    pub updated: u64,
    /// (role, content) pairs; reasoning is stored alongside the assistant turn.
    pub turns: Vec<(String, String, Option<String>)>,
    pub incomplete: Vec<usize>,
    /// Turns that stopped at the Agent's own output ceiling. Separate from
    /// `incomplete`: nothing failed, the answer simply ran out of room, and the
    /// distinction has to survive a restart or the marker disappears.
    pub cut_off: Vec<usize>,
}

impl StoredChat {
    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    pub fn message_count(&self) -> usize { self.turns.len() }

    /// Title from the first user message, one line, bounded.
    pub fn derived_title(turns: &[(String, String, Option<String>)]) -> String {
        let first = turns.iter().find(|(role, _, _)| role == "user").map(|(_, content, _)| content.as_str()).unwrap_or("");
        let flat: String = first.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.is_empty() { return "New chat".to_owned(); }
        if flat.chars().count() > MAX_TITLE_CHARS {
            format!("{}…", flat.chars().take(MAX_TITLE_CHARS - 1).collect::<String>())
        } else { flat }
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "mode": self.mode,
            "model": self.model,
            "updated": self.updated,
            "turns": self.turns.iter().map(|(role, content, reasoning)| json!({
                "role": role, "content": content, "reasoning": reasoning,
            })).collect::<Vec<_>>(),
            "incomplete": self.incomplete,
            "cut_off": self.cut_off,
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        let id = value.get("id").and_then(Value::as_u64).filter(|id| *id > 0 && *id <= u32::MAX as u64)? as u32;
        let mut turns = Vec::new();
        for turn in value.get("turns").and_then(Value::as_array)?.iter() {
            let role = match turn.get("role").and_then(Value::as_str) { Some("user") => "user", Some("assistant") => "assistant", _ => continue };
            let Some(content) = turn.get("content").and_then(Value::as_str) else { continue };
            let reasoning = turn.get("reasoning").and_then(Value::as_str).map(|text| text.to_owned());
            turns.push((role.to_owned(), content.to_owned(), reasoning));
        }
        Some(Self {
            id,
            title: value.get("title").and_then(Value::as_str).unwrap_or("").chars().take(MAX_TITLE_CHARS).collect(),
            mode: value.get("mode").and_then(Value::as_u64).unwrap_or(0).min(5) as u8,
            model: value.get("model").and_then(Value::as_str).map(|model| model.chars().take(200).collect()),
            updated: value.get("updated").and_then(Value::as_u64).unwrap_or(0),
            turns,
            incomplete: value.get("incomplete").and_then(Value::as_array)
                .map(|slots| slots.iter().filter_map(Value::as_u64).map(|slot| slot as usize).collect())
                .unwrap_or_default(),
            cut_off: value.get("cut_off").and_then(Value::as_array)
                .map(|slots| slots.iter().filter_map(Value::as_u64).map(|slot| slot as usize).collect())
                .unwrap_or_default(),
        })
    }
}

/// What `chats.json` holds: transcripts plus each provider's last fetched catalog.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatStore {
    pub chats: Vec<StoredChat>,
    pub catalogs: [Vec<CatalogModel>; crate::credentials::Provider::COUNT],
    pub catalog_fetched: [u64; crate::credentials::Provider::COUNT],
}

impl ChatStore {
    pub fn new() -> Self { Self { chats: Vec::new(), catalogs: std::array::from_fn(|_| Vec::new()), catalog_fetched: [0; crate::credentials::Provider::COUNT] } }

    /// Replaces or inserts one chat; empty chats are never stored.
    pub fn upsert(&mut self, chat: StoredChat) {
        if chat.is_empty() {
            self.chats.retain(|other| other.id != chat.id);
            return;
        }
        match self.chats.iter_mut().find(|other| other.id == chat.id) {
            Some(existing) => *existing = chat,
            None => self.chats.push(chat),
        }
    }

    pub fn get(&self, id: u32) -> Option<&StoredChat> {
        self.chats.iter().find(|chat| chat.id == id)
    }

    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.chats.len();
        self.chats.retain(|chat| chat.id != id);
        self.chats.len() != before
    }

    pub fn newest_first(&self) -> Vec<&StoredChat> {
        let mut chats: Vec<_> = self.chats.iter().collect();
        chats.sort_by(|a, b| b.updated.cmp(&a.updated).then(b.id.cmp(&a.id)));
        chats
    }

    pub fn store_catalog(&mut self, provider: crate::credentials::Provider, models: Vec<CatalogModel>) {
        self.catalogs[provider.index()] = models;
        self.catalog_fetched[provider.index()] = storage::now_secs();
    }

    pub fn age_of_catalog(&self, provider: crate::credentials::Provider) -> Option<u64> {
        let at = self.catalog_fetched[provider.index()];
        (at > 0).then(|| storage::now_secs().saturating_sub(at))
    }

    pub fn to_json(&self) -> Value {
        let mut catalogs = serde_json::Map::new();
        for provider in crate::credentials::Provider::ALL {
            let models = &self.catalogs[provider.index()];
            if models.is_empty() { continue; }
            catalogs.insert(provider.name().into(), json!({
                "fetched": self.catalog_fetched[provider.index()],
                "models": models.iter().map(|model| json!({
                    "id": model.id, "name": model.name, "free": model.free,
                    "router": model.router, "reasoning": model.reasoning,
                })).collect::<Vec<_>>(),
            }));
        }
        // `storage::save` adds the envelope; a second one here would nest it and
        // make the file unreadable.
        json!({
            "chats": self.chats.iter().map(StoredChat::to_json).collect::<Vec<_>>(),
            "catalogs": catalogs,
        })
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        // A bare body and a whole envelope both read, as in `PersistedSettings`.
        let body = storage::body(value).unwrap_or(value);
        let mut store = Self::new();
        // A file with no chat list is "no history", not a corrupt document.
        let chats = body.get("chats").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        for chat in chats.iter() {
            if let Some(chat) = StoredChat::from_json(chat) {
                if !chat.is_empty() { store.chats.push(chat); }
            }
        }
        if let Some(catalogs) = body.get("catalogs").and_then(Value::as_object) {
            for provider in crate::credentials::Provider::ALL {
                let Some(entry) = catalogs.get(provider.name()) else { continue };
                store.catalog_fetched[provider.index()] = entry.get("fetched").and_then(Value::as_u64).unwrap_or(0);
                if let Some(models) = entry.get("models").and_then(Value::as_array) {
                    store.catalogs[provider.index()] = models.iter().filter_map(|model| {
                        let id = model.get("id").and_then(Value::as_str)?;
                        if !crate::provider_api::valid_model(provider, id) { return None; }
                        Some(CatalogModel {
                            id: id.to_owned(),
                            name: model.get("name").and_then(Value::as_str).unwrap_or(id).chars().take(100).collect(),
                            free: model.get("free").and_then(Value::as_bool).unwrap_or(false),
                            router: model.get("router").and_then(Value::as_bool).unwrap_or(false),
                            reasoning: model.get("reasoning").and_then(Value::as_bool).unwrap_or(false),
                        })
                    }).collect();
                }
            }
        }
        Some(store)
    }

    pub fn save(&self) -> Result<(), SaveError> { storage::save(Area::Chats, self.to_json()) }

    pub fn load() -> Option<Self> { Self::load_checked().ok().flatten() }

    /// Distinguish missing data from unreadable or unsupported data. Callers
    /// must not overwrite an existing file when this returns an error.
    pub fn load_checked() -> Result<Option<Self>, ChatLoadError> {
        let bytes = match std::fs::read(Area::Chats.path()) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(ChatLoadError::Unreadable),
        };
        Self::decode_checked(&bytes).map(Some)
    }

    /// Strictly decode an existing legacy history without touching its source.
    /// Future migration code can use the same fail-closed checks as startup;
    /// successful parsing alone is not a complete or verified migration.
    pub fn decode_checked(bytes: &[u8]) -> Result<Self, ChatLoadError> {
        let value = serde_json::from_slice::<UniqueJson>(bytes).map_err(|_| ChatLoadError::Invalid)?.0;
        let envelope = value.as_object().ok_or(ChatLoadError::Invalid)?;
        if envelope.keys().any(|key| !matches!(key.as_str(), "version" | "kind" | "body"))
            || value.get("kind").and_then(Value::as_str) != Some(Area::Chats.id()) {
            return Err(ChatLoadError::Invalid);
        }
        let body = storage::body(&value).ok_or(ChatLoadError::Invalid)?;
        validate_document(body)?;
        Self::from_json(body).ok_or(ChatLoadError::Invalid)
    }
}

// serde_json::Value normally accepts duplicate object keys by retaining the
// last value. That could discard an earlier transcript during the next save or
// import, so legacy history must reject duplicates at *every* nesting level.
struct UniqueJson(Value);

impl<'de> serde::Deserialize<'de> for UniqueJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = UniqueJson;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON value without duplicate object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Self::Value, E> { Ok(UniqueJson(Value::Bool(v))) }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Self::Value, E> { Ok(UniqueJson(Value::from(v))) }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> { Ok(UniqueJson(Value::from(v))) }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Self::Value, E> {
                serde_json::Number::from_f64(v).map(|v| UniqueJson(Value::Number(v))).ok_or_else(|| E::custom("invalid number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> { Ok(UniqueJson(Value::String(v.to_owned()))) }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Self::Value, E> { Ok(UniqueJson(Value::String(v))) }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> { Ok(UniqueJson(Value::Null)) }
            fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> { Ok(UniqueJson(Value::Null)) }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while let Some(UniqueJson(value)) = seq.next_element()? { values.push(value); }
                Ok(UniqueJson(Value::Array(values)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut values = serde_json::Map::new();
                while let Some((key, UniqueJson(value))) = map.next_entry::<String, UniqueJson>()? {
                    if values.contains_key(&key) { return Err(serde::de::Error::custom("duplicate object key")); }
                    values.insert(key, value);
                }
                Ok(UniqueJson(Value::Object(values)))
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// An existing history file cannot be safely read by this version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatLoadError { Unreadable, Invalid }

fn validate_document(body: &Value) -> Result<(), ChatLoadError> {
    let object = body.as_object().ok_or(ChatLoadError::Invalid)?;
    if object.keys().any(|key| !matches!(key.as_str(), "chats" | "catalogs")) { return Err(ChatLoadError::Invalid); }
    let chats = object.get("chats").and_then(Value::as_array).ok_or(ChatLoadError::Invalid)?;
    let mut ids = std::collections::HashSet::new();
    for chat in chats {
        let chat_object = chat.as_object().ok_or(ChatLoadError::Invalid)?;
        if chat_object.keys().any(|key| !matches!(key.as_str(), "id" | "title" | "mode" | "model" | "updated" | "turns" | "incomplete" | "cut_off")) {
            return Err(ChatLoadError::Invalid);
        }
        if chat.get("title").is_some_and(|v| v.as_str().is_none_or(|s| s.chars().count() > MAX_TITLE_CHARS))
            || chat.get("mode").is_some_and(|v| v.as_u64().is_none_or(|n| n > 5))
            || chat.get("model").is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| s.chars().count() > 200))
            || chat.get("updated").is_some_and(|v| v.as_u64().is_none()) { return Err(ChatLoadError::Invalid); }
        let id = chat.get("id").and_then(Value::as_u64).filter(|id| *id > 0 && *id < u32::MAX as u64)
            .ok_or(ChatLoadError::Invalid)?;
        if !ids.insert(id) { return Err(ChatLoadError::Invalid); }
        let turns = chat.get("turns").and_then(Value::as_array).ok_or(ChatLoadError::Invalid)?;
        if turns.is_empty() { return Err(ChatLoadError::Invalid); }
        for turn in turns {
            if turn.as_object().is_none_or(|map| map.keys().any(|key| !matches!(key.as_str(), "role" | "content" | "reasoning"))) {
                return Err(ChatLoadError::Invalid);
            }
            if !matches!(turn.get("role").and_then(Value::as_str), Some("user" | "assistant"))
                || turn.get("content").and_then(Value::as_str).is_none()
                || !turn.get("reasoning").is_none_or(|r| r.is_null() || r.is_string()) {
                return Err(ChatLoadError::Invalid);
            }
        }
        for field in ["incomplete", "cut_off"] {
            if let Some(slots) = chat.get(field) {
                let slots = slots.as_array().ok_or(ChatLoadError::Invalid)?;
                if slots.iter().any(|slot| slot.as_u64().is_none_or(|slot| slot >= turns.len() as u64)) {
                    return Err(ChatLoadError::Invalid);
                }
            }
        }
    }
    if let Some(catalogs) = object.get("catalogs") {
        let catalogs = catalogs.as_object().ok_or(ChatLoadError::Invalid)?;
        for (name, entry) in catalogs {
            let provider = crate::credentials::Provider::ALL.into_iter().find(|provider| provider.name() == name.as_str())
                .ok_or(ChatLoadError::Invalid)?;
            if entry.as_object().is_none_or(|map| map.keys().any(|key| !matches!(key.as_str(), "fetched" | "models")))
                || entry.get("fetched").is_some_and(|v| v.as_u64().is_none()) { return Err(ChatLoadError::Invalid); }
            let models = entry.get("models").and_then(Value::as_array).ok_or(ChatLoadError::Invalid)?;
            for model in models {
                if model.as_object().is_none_or(|map| map.keys().any(|key| !matches!(key.as_str(), "id" | "name" | "free" | "router" | "reasoning")))
                    || model.get("name").is_some_and(|v| v.as_str().is_none_or(|s| s.chars().count() > 100))
                    || ["free", "router", "reasoning"].into_iter().any(|field| model.get(field).is_some_and(|v| !v.is_boolean())) {
                    return Err(ChatLoadError::Invalid);
                }
                let id = model.get("id").and_then(Value::as_str).ok_or(ChatLoadError::Invalid)?;
                if !crate::provider_api::valid_model(provider, id) { return Err(ChatLoadError::Invalid); }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::Provider;

    fn chat(id: u32, text: &str, updated: u64) -> StoredChat {
        StoredChat {
            id, title: StoredChat::derived_title(&[("user".into(), text.into(), None)]),
            mode: 0, model: Some("vendor/model".into()), updated,
            turns: vec![("user".into(), text.into(), None), ("assistant".into(), "Answer".into(), Some("Why".into()))],
            incomplete: Vec::new(),
            cut_off: Vec::new(),
        }
    }

    #[test]
    fn empty_chats_are_never_persisted() {
        let mut store = ChatStore::new();
        store.upsert(StoredChat { id: 4, ..StoredChat::default() });
        assert!(store.chats.is_empty());
        // Removing an existing chat by replacing it with an empty one deletes it.
        store.upsert(chat(1, "hello", 10));
        assert_eq!(store.chats.len(), 1);
        store.upsert(StoredChat { id: 1, ..StoredChat::default() });
        assert!(store.chats.is_empty());
    }

    #[test]
    fn titles_come_from_the_first_user_message_and_stay_bounded() {
        assert_eq!(StoredChat::derived_title(&[]), "New chat");
        assert_eq!(StoredChat::derived_title(&[("assistant".into(), "Hi".into(), None)]), "New chat");
        assert_eq!(StoredChat::derived_title(&[("user".into(), "  Plan\n a   trip ".into(), None)]), "Plan a trip");
        let long = StoredChat::derived_title(&[("user".into(), "word ".repeat(60), None)]);
        assert_eq!(long.chars().count(), MAX_TITLE_CHARS);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn store_round_trips_transcripts_and_reasoning() {
        let mut store = ChatStore::new();
        store.upsert(chat(1, "first question", 100));
        store.upsert(chat(2, "second question", 200));
        let restored = ChatStore::from_json(&store.to_json()).expect("document parses");
        assert_eq!(restored.chats.len(), 2);
        let first = restored.get(1).expect("chat 1");
        assert_eq!(first.title, "first question");
        assert_eq!(first.turns.len(), 2);
        assert_eq!(first.turns[1].2.as_deref(), Some("Why"));
        // Newest first by update time.
        assert_eq!(restored.newest_first()[0].id, 2);
        assert_eq!(storage::credential_field(&store.to_json()), None);
    }

    #[test]
    fn catalogs_survive_a_restart_so_the_models_page_is_not_empty() {
        let mut store = ChatStore::new();
        store.store_catalog(Provider::OpenRouter, vec![
            CatalogModel { id: "vendor/a:free".into(), name: "A".into(), free: true, router: false, reasoning: true },
            CatalogModel { id: "../bad".into(), name: "bad".into(), free: false, router: false, reasoning: false },
        ]);
        let restored = ChatStore::from_json(&store.to_json()).expect("document parses");
        assert_eq!(restored.catalogs[Provider::OpenRouter.index()].len(), 1);
        assert!(restored.catalogs[Provider::OpenRouter.index()][0].reasoning);
        assert!(restored.age_of_catalog(Provider::OpenRouter).is_some());
        assert_eq!(restored.age_of_catalog(Provider::Groq), None);
    }

    #[test]
    fn history_is_preserved_past_previous_limits_and_removable() {
        let mut store = ChatStore::new();
        for n in 1..=210 { store.upsert(chat(n, &format!("question {n}"), u64::from(n))); }
        let restored = ChatStore::from_json(&store.to_json()).unwrap();
        assert_eq!(restored.chats.len(), 210);
        assert!(restored.get(1).is_some());
        assert!(store.remove(210));
        assert!(!store.remove(9_999));
    }

    #[test]
    fn long_transcripts_and_incomplete_markers_round_trip() {
        let mut original = chat(1, "first", 1);
        original.turns = (0..450).map(|i| ("user".into(), format!("message {i}"), None)).collect();
        original.incomplete = vec![449];
        let mut store = ChatStore::new();
        store.upsert(original.clone());
        let restored = ChatStore::from_json(&store.to_json()).unwrap();
        assert_eq!(restored.get(1), Some(&original));
    }

    #[test]
    fn checked_legacy_decode_preserves_every_chat_field_and_catalog() {
        let mut store = ChatStore::new();
        let mut original = chat(3, "important", 123);
        original.incomplete = vec![1];
        original.cut_off = vec![1];
        store.upsert(original);
        store.catalogs[Provider::OpenRouter.index()] = vec![CatalogModel {
            id: "vendor/model".into(), name: "Model".into(), free: true,
            router: false, reasoning: true,
        }];
        store.catalog_fetched[Provider::OpenRouter.index()] = 42;
        let source = serde_json::to_vec(&storage::envelope("chats", store.to_json())).unwrap();
        assert_eq!(ChatStore::decode_checked(&source), Ok(store));
    }

    #[test]
    fn checked_legacy_decode_rejects_unrecognized_and_invalid_data() {
        let store = ChatStore::new();
        let valid = storage::envelope("chats", store.to_json());
        let mut cases = Vec::new();
        let mut extra = valid.clone(); extra["future_metadata"] = json!("must not discard"); cases.push(extra);
        let mut extra = valid.clone(); extra["body"]["future_field"] = json!(1); cases.push(extra);
        let mut wrong = valid.clone(); wrong["version"] = json!(999); cases.push(wrong);
        let mut wrong = valid.clone(); wrong["kind"] = json!("settings"); cases.push(wrong);
        let mut wrong = valid; wrong["body"]["chats"] = json!([{"id": 1, "turns": [{"role": "unknown", "content": "keep me"}]}]); cases.push(wrong);
        for value in cases {
            assert_eq!(ChatStore::decode_checked(&serde_json::to_vec(&value).unwrap()), Err(ChatLoadError::Invalid));
        }
        assert_eq!(ChatStore::decode_checked(b"not json"), Err(ChatLoadError::Invalid));
        for source in [
            r#"{"version":1,"kind":"chats","kind":"chats","body":{"chats":[]}}"#,
            r#"{"version":1,"kind":"chats","body":{"chats":[{"id":1,"turns":[{"role":"user","content":"first","content":"second"}]}]}}"#,
        ] {
            assert_eq!(ChatStore::decode_checked(source.as_bytes()), Err(ChatLoadError::Invalid));
        }
    }

    #[test]
    fn hostile_documents_degrade_without_panicking() {
        // No chat list at all is "no history", not a corrupt file.
        assert!(ChatStore::from_json(&json!({"version": 1, "kind": "chats"})).is_some());
        let value = json!({"version": 1, "kind": "chats", "body": {
            "chats": [{"id": 0}, {"id": "x"}, {"id": 1, "turns": [{"role": "system", "content": "no"}]}],
            "catalogs": {"Nope": {"models": []}},
        }});
        let store = ChatStore::from_json(&value).expect("body parses");
        // The id-1 chat has only an unsupported role, so it is empty and dropped.
        assert!(store.chats.is_empty());
    }
}
