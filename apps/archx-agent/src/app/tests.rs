//! Purpose: Verifies the Agent's user-visible rules: empty-chat handling, key rotation, model health, persistence and wiping.

use super::*;
use archx_shared::health::KeyHealthSet;

/// A per-test storage directory.
///
/// It is **thread-local** (see `archx_shared::storage::set_thread_directory`),
/// so parallel tests cannot delete each other's files. The old version pointed
/// the process-wide `ARCHX_CONFIG_DIR` at a shared path and serialised tests
/// with a mutex; a single test that forgot the guard then wrote into, or wiped,
/// whatever directory a neighbour had just set. That is why the empty-chat and
/// text-size tests failed one at a time and never together.
struct ConfigDir {
    path: std::path::PathBuf,
    previous: Option<std::path::PathBuf>,
}

impl ConfigDir {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let unique = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir()
            .join(format!("archx-{tag}-{}-{unique}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        let previous = archx_shared::storage::set_thread_directory(Some(path.clone()));
        Self { path, previous }
    }
}

impl Drop for ConfigDir {
    fn drop(&mut self) {
        archx_shared::storage::set_thread_directory(self.previous.take());
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn app() -> App {
    App::new(None)
}

/// A configured, offline app: one provider, two models, no network.
///
/// Any test that saves or wipes storage starts with `ConfigDir::new(..)`, which
/// gives the test its own thread-local directory. A test that forgets is now
/// isolated rather than dangerous, because it can only reach its own thread.
fn configured() -> App {
    let mut app = app();
    app.settings.provider = Provider::OpenRouter;
    app.settings.models[Provider::OpenRouter.index()] = vec!["vendor/one".into(), "vendor/two".into()];
    app.settings.chosen[Provider::OpenRouter.index()] = Some(0);
    app.model_health.sync(&app.settings.models[Provider::OpenRouter.index()]);
    app
}

#[test]
fn new_chat_does_not_pile_up_empty_drafts() {
    let mut app = app();
    assert_eq!(app.drafts.len(), 1);
    // Clicking New chat on an empty draft must not create a second one.
    for _ in 0..5 {
        let _ = app.update(Message::NewChat);
        assert_eq!(app.drafts.len(), 1, "an empty chat must not spawn another");
    }
    // Give the first chat content; only then does a new one appear.
    app.drafts[0].turns.push(Turn { role: "user", content: "hello".into() });
    let _ = app.update(Message::NewChat);
    assert_eq!(app.drafts.len(), 2);
    assert_eq!(app.selected_draft, app.drafts[1].id);
    // And empty chats are never listed as history.
    assert_eq!(app.saved_drafts().count(), 1);
}

#[test]
fn an_empty_chat_is_never_written_to_disk() {
    let _dir = ConfigDir::new("empty");
    let mut app = configured();
    app.drafts[0].turns.push(Turn { role: "user", content: "persisted".into() });
    app.persist_chat(app.drafts[0].id);
    // A second, empty draft is added and persisted: it must be ignored.
    let _ = app.update(Message::NewChat);
    let empty_id = app.selected_draft;
    app.persist_chat(empty_id);
    let store = archx_shared::transcripts::ChatStore::load().expect("store written");
    assert_eq!(store.chats.len(), 1);
    assert!(store.get(empty_id).is_none());
}

#[test]
fn transcripts_survive_a_restart_with_reasoning() {
    let _dir = ConfigDir::new("restart");
    let mut app = configured();
    app.drafts[0].turns = vec![
        Turn { role: "user", content: "explain".into() },
        Turn { role: "assistant", content: "answer".into() },
    ];
    app.drafts[0].reasoning = vec![None, Some("because".into())];
    app.drafts[0].model = Some("vendor/one".into());
    let saved = app.settings_document();
    saved.save().expect("settings");
    app.persist_chat(app.drafts[0].id);

    let restored = App::new(archx_shared::persist::PersistedSettings::load());
    assert_eq!(restored.drafts.len(), 1);
    assert_eq!(restored.drafts[0].turns.len(), 2);
    assert_eq!(restored.drafts[0].turns[1].content, "answer");
    assert_eq!(restored.drafts[0].reasoning[1].as_deref(), Some("because"));
    assert_eq!(restored.drafts[0].model.as_deref(), Some("vendor/one"));
    assert_eq!(restored.settings.chosen[Provider::OpenRouter.index()], Some(0));
}

#[test]
fn wiping_chats_keeps_provider_settings_and_vault_keys() {
    let _dir = ConfigDir::new("wipe-chats");
    let mut app = configured();
    app.settings.key_ids = vec![1, 2];
    app.drafts[0].turns.push(Turn { role: "user", content: "keep me out of the wipe".into() });
    let _ = app.update(Message::WipeArea(storage::Area::Chats));
    assert_eq!(app.drafts.len(), 1);
    assert!(app.drafts[0].turns.is_empty(), "the transcript text is gone");
    assert_eq!(app.settings.key_ids, vec![1, 2], "vault keys are untouched");
    assert_eq!(app.settings.models[Provider::OpenRouter.index()].len(), 2);
    assert!(app.notice.is_some());
}

#[test]
fn wiping_settings_clears_configuration_but_not_chats() {
    let _dir = ConfigDir::new("wipe-settings");
    let mut app = configured();
    app.drafts[0].turns.push(Turn { role: "user", content: "chat survives".into() });
    let _ = app.update(Message::WipeArea(storage::Area::Settings));
    assert!(app.settings.models[Provider::OpenRouter.index()].is_empty());
    assert_eq!(app.settings.chosen, [None; Provider::COUNT]);
    assert_eq!(app.drafts[0].turns.len(), 1);
}

#[test]
fn a_resting_key_is_skipped_and_another_key_is_tried_once() {
    let mut app = configured();
    app.settings.key_ids = vec![1, 2];
    app.keys.sync(&app.settings.key_ids);
    app.keys.auto_rotate = true;
    // Key 1 is resting after a quota failure.
    let now = storage::now_secs();
    app.keys.record_failure(1, &archx_shared::diagnostics::from_http(429, Some("quota exceeded")), now);
    let plan = app.key_plan(now);
    assert_eq!(plan.first(), Some(&2), "the healthy key is chosen first");
    assert_eq!(plan.len(), 1, "only one healthy key remains");
    // With both healthy, the plan has a primary and exactly one fallback.
    let mut fresh = KeyHealthSet::new();
    fresh.sync(&[1, 2, 3]);
    app.keys = fresh;
    let plan = app.key_plan(now);
    assert_eq!(plan.len(), 2, "one primary plus one fallback");
    assert_ne!(plan[0], plan[1]);
    // Consecutive turns must actually move through the keys: an advanced cursor
    // is the difference between rotation and using the first key forever.
    let mut used = Vec::new();
    for _ in 0..3 { used.push(app.key_plan(now)[0]); }
    let mut distinct = used.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), 3, "three turns used three different keys: {used:?}");
}

#[test]
fn rotation_can_be_switched_off() {
    let mut app = configured();
    app.settings.key_ids = vec![1, 2];
    app.keys.sync(&app.settings.key_ids);
    app.keys.auto_rotate = false;
    assert_eq!(app.key_plan(storage::now_secs()).len(), 1);
    let _ = app.update(Message::ToggleAutoRotate);
    assert!(app.keys.auto_rotate);
}

#[test]
fn a_retired_model_is_disabled_and_cannot_stay_selected() {
    let mut app = configured();
    app.settings.chosen[Provider::OpenRouter.index()] = Some(0);
    let diagnosis = archx_shared::diagnostics::from_http(404, Some("this model has been decommissioned"));
    let note = app.model_health.record_failure("vendor/one", &diagnosis, storage::now_secs());
    assert!(note.is_some());
    assert!(!app.model_health.is_enabled("vendor/one"));
    // The model menu cannot select a disabled id.
    let before = app.settings.chosen[Provider::OpenRouter.index()];
    let _ = app.update(Message::ChooseModel(0));
    assert_eq!(app.settings.chosen[Provider::OpenRouter.index()], before);
    // Re-enabling brings it back.
    let _ = app.update(Message::ToggleModelEnabled("vendor/one".into()));
    assert!(app.model_health.is_enabled("vendor/one"));
}

#[test]
fn the_sweep_disables_only_models_a_source_calls_gone_and_undoes_cleanly() {
    let _dir = ConfigDir::new("sweep");
    let mut app = configured();
    app.settings.models[Provider::OpenRouter.index()].push("vendor/retired".into());
    app.settings.models[Provider::OpenRouter.index()].push("vendor/private-hand-typed".into());
    app.model_health.sync(&app.settings.models[Provider::OpenRouter.index()]);
    app.settings.chosen[Provider::OpenRouter.index()] = Some(2);
    // The provider still lists `vendor/retired`; models.dev says it is retired.
    // `vendor/private-hand-typed` is in no source at all, as a private model is.
    app.settings.meta = Some(archx_shared::model_meta::parse_models_dev(&serde_json::json!({
        "openrouter": {"models": {"vendor/retired": {"type": "chat", "status": "deprecated"}}}
    })));
    let live = vec!["vendor/one".to_owned(), "vendor/two".to_owned(), "vendor/retired".to_owned()];
    let _ = app.update(Message::SweepChecked(Provider::OpenRouter, app.settings.sweep_nonce, Ok(live)));
    let sweep = app.settings.sweep.clone().expect("a verdict is shown, nothing changed yet");
    assert_eq!(sweep.ids(), vec!["vendor/retired".to_owned()]);
    assert_eq!(sweep.unlisted, vec!["vendor/private-hand-typed".to_owned()],
        "a private hand-typed id is reported, never swept");
    assert!(app.model_health.is_enabled("vendor/retired"), "checking alone disables nothing");

    let _ = app.update(Message::SweepApply);
    assert!(!app.model_health.is_enabled("vendor/retired"));
    assert!(app.model_health.is_enabled("vendor/one"));
    assert_eq!(app.settings.chosen[Provider::OpenRouter.index()], None, "a disabled model cannot stay chosen");
    let reason = app.model_health.slot("vendor/retired").map(|slot| slot.reason.clone()).unwrap_or_default();
    assert_eq!(reason, "marked deprecated by models.dev", "the row keeps why it went");
    assert!(app.model_health.is_enabled("vendor/private-hand-typed"), "never touched");
    assert_eq!(app.settings.sweep_undo, vec!["vendor/retired".to_owned()]);

    let _ = app.update(Message::SweepUndo);
    assert!(app.model_health.is_enabled("vendor/retired"), "undo re-enables exactly what the sweep disabled");
    assert!(app.settings.sweep_undo.is_empty());
}

#[test]
fn a_failed_provider_list_never_retires_a_model() {
    let mut app = configured();
    app.model_health.sync(&app.settings.models[Provider::OpenRouter.index()]);
    app.settings.meta = None;
    // The live fetch failed: absence from it must not be read as removal.
    let _ = app.update(Message::SweepChecked(Provider::OpenRouter, app.settings.sweep_nonce,
        Err("OpenRouter did not respond.".into())));
    let sweep = app.settings.sweep.clone().expect("the failure is reported");
    assert!(!sweep.provider_checked);
    assert!(sweep.gone.is_empty());
    assert_eq!(sweep.unknown.len(), 2);
    let _ = app.update(Message::SweepApply);
    assert!(app.model_health.is_enabled("vendor/one"));
    assert!(app.model_health.is_enabled("vendor/two"));
}

#[test]
fn bulk_actions_only_touch_ticked_models_in_list_order() {
    let mut app = configured();
    app.settings.models[Provider::OpenRouter.index()].push("vendor/three".into());
    app.model_health.sync(&app.settings.models[Provider::OpenRouter.index()]);
    let _ = app.update(Message::BulkSelect(0, true));
    let _ = app.update(Message::BulkSelect(2, true));
    assert_eq!(app.selected_in_order(), vec!["vendor/one".to_owned(), "vendor/three".to_owned()]);
    let _ = app.update(Message::BulkDisableSelected);
    assert!(!app.model_health.is_enabled("vendor/one"));
    assert!(app.model_health.is_enabled("vendor/two"), "untouched model stays enabled");
    assert!(app.settings.bulk_selected.is_empty(), "selection clears after the action");
    // Removing the ticked models leaves the middle one.
    let _ = app.update(Message::BulkSelectMatching);
    let _ = app.update(Message::BulkSelect(1, false));
    let _ = app.update(Message::BulkRemoveSelected);
    assert_eq!(app.settings.models[Provider::OpenRouter.index()], vec!["vendor/two".to_owned()]);
}

#[test]
fn model_pages_are_bounded_and_never_render_the_whole_list() {
    let mut app = configured();
    let models: Vec<String> = (0..120).map(|n| format!("vendor/model-{n}")).collect();
    app.settings.models[Provider::OpenRouter.index()] = models;
    app.model_health.sync(&app.settings.models[Provider::OpenRouter.index()]);
    assert_eq!(app.settings.model_page_size, 25);
    let _ = app.update(Message::ModelPageNext);
    assert_eq!(app.settings.model_page, 1);
    let _ = app.update(Message::ModelPagePrevious);
    assert_eq!(app.settings.model_page, 0);
    // A filter reset returns to the first page.
    app.settings.model_page = 3;
    let _ = app.update(Message::SearchModels("model-1".into()));
    assert_eq!(app.settings.model_page, 0);
}

#[test]
fn endpoints_are_editable_validated_and_resettable() {
    let mut app = configured();
    let _ = app.update(Message::EditEndpoint(archx_shared::endpoints::Kind::Chat, "https://gateway.example/v1/{model}".into()));
    let _ = app.update(Message::SaveEndpoint(archx_shared::endpoints::Kind::Chat));
    assert_eq!(app.endpoints.value(Provider::OpenRouter, archx_shared::endpoints::Kind::Chat), "https://gateway.example/v1/{model}");
    // A plain-HTTP remote URL is refused and the previous value stays.
    let _ = app.update(Message::EditEndpoint(archx_shared::endpoints::Kind::Chat, "http://evil.example/v1".into()));
    let _ = app.update(Message::SaveEndpoint(archx_shared::endpoints::Kind::Chat));
    assert_eq!(app.endpoints.value(Provider::OpenRouter, archx_shared::endpoints::Kind::Chat), "https://gateway.example/v1/{model}");
    let _ = app.update(Message::ResetEndpoint(archx_shared::endpoints::Kind::Chat));
    assert_eq!(app.endpoints.value(Provider::OpenRouter, archx_shared::endpoints::Kind::Chat),
        archx_shared::endpoints::default_value(Provider::OpenRouter, archx_shared::endpoints::Kind::Chat));
}

#[test]
fn the_provider_picker_opens_and_closes() {
    let mut app = app();
    assert!(!app.settings.provider_picker);
    let _ = app.update(Message::OpenProviderPicker);
    assert!(app.settings.provider_picker);
    let _ = app.update(Message::SelectProvider(Provider::Groq));
    assert_eq!(app.settings.provider, Provider::Groq);
    assert!(!app.settings.provider_picker, "choosing a provider closes the list");
}

#[test]
fn provider_counts_show_loading_error_and_ignore_stale_responses() {
    use crate::settings::KeyCount;
    let _dir = ConfigDir::new("provider-count-states");
    let mut app = configured();
    let provider = Provider::OpenRouter;
    let other = Provider::Gemini;
    assert_eq!(app.settings.key_counts[provider.index()], KeyCount::Unknown);
    let _ = app.update(Message::OpenProviderPicker);
    assert_eq!(app.settings.key_counts[provider.index()], KeyCount::Loading);
    let first = app.settings.key_count_nonce[provider.index()];
    let _ = app.update(Message::ProviderKeyCount(provider, first, Ok(2)));
    assert_eq!(app.settings.key_counts[provider.index()], KeyCount::Known(2));
    assert_eq!(app.settings.key_counts[other.index()], KeyCount::Loading);
    let _ = app.update(Message::OpenProviderPicker);
    let second = app.settings.key_count_nonce[provider.index()];
    let _ = app.update(Message::ProviderKeyCount(provider, first, Ok(99)));
    assert_eq!(app.settings.key_counts[provider.index()], KeyCount::Loading);
    let _ = app.update(Message::ProviderKeyCount(provider, second, Err(VaultError::Unavailable)));
    assert_eq!(app.settings.key_counts[provider.index()], KeyCount::Error(VaultError::Unavailable));
    assert_eq!(app.settings.key_counts[provider.index()].label(), "vault error");
    let _ = app.update(Message::OpenProviderPicker);
    let latest = app.settings.key_count_nonce[provider.index()];
    let _ = app.update(Message::ProviderKeyCount(provider, latest, Ok(0)));
    assert_eq!(app.settings.key_counts[provider.index()], KeyCount::Known(0));
    assert_eq!(app.settings.key_counts[provider.index()].label(), "0 saved keys");
}

#[test]
fn stale_key_list_cannot_replace_a_newer_refresh_or_vault_mutation() {
    use crate::settings::KeyCount;
    let _dir = ConfigDir::new("key-list-stale");
    let mut app = configured();
    let provider = app.settings.provider;
    let _ = app.update(Message::RefreshKeys);
    let first = app.settings.key_list_nonce[provider.index()];
    let _ = app.update(Message::RefreshKeys);
    let second = app.settings.key_list_nonce[provider.index()];
    let _ = app.update(Message::KeysLoaded(provider, second, Ok(vec![1, 2])));
    let _ = app.update(Message::KeysLoaded(provider, first, Ok(vec![])));
    assert_eq!(app.settings.key_ids, vec![1, 2]);
    assert_eq!(app.settings.key_counts[provider.index()], KeyCount::Known(2));
    let _ = app.update(Message::RemoveKey(1));
    let _ = app.update(Message::KeysLoaded(provider, second, Ok(vec![])));
    assert_eq!(app.settings.key_counts[provider.index()], KeyCount::Loading);
}

#[test]
fn probe_results_are_saved_and_reloaded_until_overwritten() {
    let _dir = ConfigDir::new("probes");
    let mut app = configured();
    app.settings.probe_results.push(("vendor/one".into(), true, "42 ms · expected word found · OK".into()));
    app.persist_tests();
    // A fresh start for the same provider reads them back.
    let mut restored = configured();
    restored.load_probe_results();
    assert_eq!(restored.settings.probe_results.len(), 1);
    assert_eq!(restored.settings.probe_results[0].0, "vendor/one");
    // Re-running replaces rather than appending.
    restored.settings.probe_results = vec![("vendor/two".into(), false, "HTTP 404".into())];
    restored.persist_tests();
    let mut again = configured();
    again.load_probe_results();
    assert_eq!(again.settings.probe_results.len(), 1);
    assert_eq!(again.settings.probe_results[0].0, "vendor/two");
}

#[test]
fn the_journal_records_attempts_and_never_prompt_text() {
    let mut app = configured();
    let id = app.journal.begin("OpenRouter", "vendor/one".into(), 1, true, 900);
    app.journal.finish_ok(id, 1_200, 400, 30, 2_000);
    let entry = &app.journal.entries()[0];
    assert_eq!(entry.id, id);
    assert!(entry.is_success());
    let export = app.journal.export();
    assert!(export.contains("no prompt or reply text"));
    assert!(!export.contains("vendor/one is a prompt"));
}

#[test]
fn runtime_matrix_releases_what_it_says_it_releases() {
    let mut app = configured();
    app.store.store_catalog(Provider::OpenRouter, vec![CatalogModel {
        id: "vendor/one".into(), name: "One".into(), free: true, router: false, reasoning: false,
    }]);
    app.refresh_usage();
    let before = app.memory_usage.iter().find(|usage| usage.item == archx_shared::memory::Item::ModelCatalog)
        .map(|usage| usage.entries).unwrap_or(0);
    assert!(before > 0, "a fetched catalog is measured");
    app.release(archx_shared::memory::Item::ModelCatalog);
    let after = app.memory_usage.iter().find(|usage| usage.item == archx_shared::memory::Item::ModelCatalog)
        .map(|usage| usage.entries).unwrap_or(0);
    assert_eq!(after, 0, "releasing actually empties the measured cache");
    // The configured model list is not a cache and must survive.
    assert_eq!(app.settings.models[Provider::OpenRouter.index()].len(), 2);
}

#[test]
fn display_scale_is_per_area_and_saved() {
    let _dir = ConfigDir::new("scale");
    let mut app = configured();
    let _ = app.update(Message::ScaleIn(Area::Chat));
    let _ = app.update(Message::ScaleIn(Area::Chat));
    assert_eq!(app.display.chat.percent(), 110);
    assert_eq!(app.display.settings.percent(), 100, "only chat changed");
    app.settings_document().save().expect("save");
    let restored = App::new(archx_shared::persist::PersistedSettings::load());
    assert_eq!(restored.display.chat.percent(), 110);
    assert_eq!(restored.display.settings.percent(), 100);
}

#[test]
fn other_modes_cannot_send_and_send_without_a_model_says_so() {
    let mut app = configured();
    let _ = app.update(Message::SelectMode(3));
    app.drafts[0].text = "private unsent".into();
    let _ = app.update(Message::SendChat);
    assert!(app.drafts[0].turns.is_empty(), "preview modes never send");
    let _ = app.update(Message::SelectMode(0));
    app.settings.chosen[Provider::OpenRouter.index()] = None;
    let _ = app.update(Message::SendChat);
    assert!(app.drafts[0].turns.is_empty());
    assert!(app.drafts[0].error.is_some(), "the user is told why nothing was sent");
}

#[test]
fn deleting_a_chat_leaves_a_usable_blank_one() {
    let mut app = configured();
    app.drafts[0].turns.push(Turn { role: "user", content: "old".into() });
    let id = app.drafts[0].id;
    let _ = app.update(Message::DeleteChat(id));
    assert_eq!(app.drafts.len(), 1);
    assert!(app.drafts[0].turns.is_empty());
    assert_ne!(app.drafts[0].id, id, "a fresh id, so a stale save cannot resurrect it");
}

#[test]
fn debug_help_is_acknowledged_once_and_can_be_reopened() {
    let _dir = ConfigDir::new("debug-help-once");
    let mut app = configured();
    assert!(app.debug_help_open);
    assert!(!app.debug_help_seen);
    let _ = app.update(Message::DebugHelpToggle);
    assert!(app.debug_help_open, "first explanation requires OK");
    let _ = app.update(Message::DebugHelpOk);
    assert!(app.debug_help_seen);
    assert!(!app.debug_help_open);
    let mut restored = App::new(PersistedSettings::load());
    assert!(restored.debug_help_seen);
    assert!(!restored.debug_help_open);
    let _ = restored.update(Message::DebugHelpToggle);
    assert!(restored.debug_help_open);
    let _ = restored.update(Message::DebugHelpOk);
    assert!(!restored.debug_help_open);
}

#[test]
fn memory_subpage_navigation_keeps_runtime_under_memory() {
    use crate::settings::Section;
    let _dir = ConfigDir::new("memory-navigation");
    let mut app = configured();
    let _ = app.update(Message::SettingsSection(Section::Memory));
    assert_eq!(app.settings.section, Section::Memory);
    let _ = app.update(Message::SettingsSection(Section::Runtime));
    assert_eq!(app.settings.section, Section::Runtime);
    assert!(Section::ALL.contains(&Section::Memory));
    assert!(!Section::ALL.contains(&Section::Runtime));
}

#[test]
fn synthetic_chat_render_cache_releases_on_real_stage_transition() {
    use archx_shared::memory::{Item, Stage};
    let _dir = ConfigDir::new("synthetic-chat-cache-stage");
    let mut app = configured();
    app.drafts[0].turns = (0..500).map(|i| Turn { role: "assistant", content: format!("**Reply {i}** {}", "synthetic data ".repeat(32)) }).collect();
    app.drafts[0].reasoning = (0..500).map(|_| None).collect();
    app.memory_budget.set(Stage::AgentIdle, Item::ChatBodies, true);
    app.memory_budget.set(Stage::Settings, Item::ChatBodies, false);
    app.enter_surface("agent");
    assert_eq!(app.drafts[0].formatted.len(), 500);
    app.enter_surface("settings");
    assert!(app.drafts[0].formatted.is_empty());
    assert_eq!(app.drafts[0].turns.len(), 500, "original turns survive cache eviction");
    app.enter_surface("agent");
    assert_eq!(app.drafts[0].formatted.len(), 500, "rendered content is rebuilt");
    assert!(app.drafts[0].turns[499].content.starts_with("**Reply 499**"));
}

#[test]
fn memory_is_a_settings_category_without_an_agent_memory_entry() {
    use crate::settings::Section;
    let labels: Vec<_> = Section::ALL.iter().map(|section| section.label()).collect();
    assert!(labels.contains(&"Memory"));
    assert!(!labels.contains(&"Agent memory"));
    assert!(!labels.contains(&"Runtime memory"));
}

#[test]
fn synthetic_catalog_cache_grows_then_is_released_without_losing_models() {
    let _dir = ConfigDir::new("synthetic-memory");
    let mut app = configured();
    let synthetic: Vec<_> = (0..5000).map(|i| CatalogModel {
        id: format!("vendor/model-{i:05}"), name: format!("Synthetic model {i:05}"),
        free: false, router: false, reasoning: false,
    }).collect();
    app.store.store_catalog(Provider::OpenRouter, synthetic);
    app.refresh_usage();
    let find = |app: &App| *app.memory_usage.iter().find(|u| u.item == archx_shared::memory::Item::ModelCatalog).unwrap();
    let before = find(&app);
    assert_eq!(before.entries, 5000);
    assert!(before.bytes > 100_000);
    app.release(archx_shared::memory::Item::ModelCatalog);
    let after = find(&app);
    assert_eq!((after.entries, after.bytes), (0, 0));
    assert_eq!(app.settings.models[Provider::OpenRouter.index()].len(), 2);
}

#[test]
fn probe_events_persist_request_metadata_and_no_reply_body() {
    let _dir = ConfigDir::new("probe-debug");
    let mut app = configured();
    app.settings.probe_busy = true;
    let nonce = app.settings.probe_nonce;
    let provider = app.settings.provider;
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Started("vendor/one".into(), 7, 123, std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0)))));
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Finished(7, 20, 5, 50, None)));
    assert_eq!(app.journal.entries().len(), 1);
    assert_eq!(app.journal.entries()[0].key_id, 7);
    assert_eq!(app.journal.entries()[0].outcome, debug_log::Outcome::Ok);
    let persisted = debug_log::Journal::from_json(&storage::load_body(storage::Area::Debug).unwrap());
    assert_eq!(persisted.entries().len(), 1);
    assert_eq!(persisted.entries()[0].request_bytes, 123);
}

/// Linux runner records the process RSS alongside the cache's own partial
/// indicator. The allocator may retain released pages, so we do not equate a
/// falling cache count with an immediate drop in operating-system RSS.
#[cfg(target_os = "linux")]
#[test]
fn synthetic_cache_rss_review() {
    fn rss_kib() -> u64 {
        std::fs::read_to_string("/proc/self/status").unwrap().lines()
            .find_map(|line| line.strip_prefix("VmRSS:")?.split_whitespace().next()?.parse().ok())
            .expect("Linux VmRSS")
    }
    let _dir = ConfigDir::new("rss-review");
    let mut app = configured();
    let before = rss_kib();
    let models: Vec<_> = (0..20_000).map(|i| CatalogModel {
        id: format!("model-{i:05}"), name: "x".repeat(2048),
        free: false, router: false, reasoning: false,
    }).collect();
    app.store.store_catalog(Provider::OpenRouter, models);
    app.refresh_usage();
    let loaded = rss_kib();
    let usage = app.memory_usage.iter().find(|u| u.item == archx_shared::memory::Item::ModelCatalog).unwrap();
    assert_eq!(usage.entries, 20_000);
    assert!(usage.bytes > 40_000_000);
    app.release(archx_shared::memory::Item::ModelCatalog);
    let after = rss_kib();
    let usage = app.memory_usage.iter().find(|u| u.item == archx_shared::memory::Item::ModelCatalog).unwrap();
    assert_eq!((usage.entries, usage.bytes), (0, 0));
    println!("MEMORY REVIEW: VmRSS before={before} KiB loaded={loaded} KiB after-release={after} KiB; RSS may stay high due to allocator retention");
    if std::env::var_os("ARCHX_ISOLATED_RSS_TEST").is_some() {
        assert!(loaded > before + 8_000, "synthetic data should cause observable RSS growth in the isolated run");
    }
}

#[test]
fn failing_model_probe_deselects_only_the_failed_model() {
    let _dir = ConfigDir::new("failed-probe-selection");
    let mut app = configured();
    let provider = app.settings.provider;
    let index = provider.index();
    app.settings.probe_busy = true;
    app.settings.bulk_selected.insert("vendor/one".into());
    app.settings.bulk_selected.insert("vendor/two".into());
    app.settings.catalog_selected[index] = vec!["vendor/one".into(), "vendor/two".into()];
    let nonce = app.settings.probe_nonce;
    let _ = app.update(Message::CatalogProbeProgress(provider, nonce, "vendor/one".into(), Err("HTTP 429 · rate limited".into()), crate::test_journal::Source::Provider));
    assert!(!app.settings.bulk_selected.contains("vendor/one"));
    assert!(app.settings.bulk_selected.contains("vendor/two"));
    assert_eq!(app.settings.catalog_selected[index], vec!["vendor/two"]);
    assert_eq!(app.settings.chosen[index], None);
}

#[test]
fn retest_replaces_old_success_and_provider_switch_clears_evidence() {
    let _dir = ConfigDir::new("latest-probe-selection");
    let mut app = configured();
    let provider = app.settings.provider;
    let index = provider.index();
    app.settings.catalog[index].push(CatalogModel { id: "vendor/new".into(), name: "New".into(), free: false, router: false, reasoning: false });
    app.settings.catalog_only_verified = true;
    app.settings.catalog_selected[index] = vec!["vendor/new".into()];
    app.settings.probe_busy = true;
    let nonce = app.settings.probe_nonce;
    let _ = app.update(Message::CatalogProbeProgress(provider, nonce, "vendor/new".into(),
        Ok((SecretText::new("OK".into()), 10)), crate::test_journal::Source::Provider));
    assert_eq!(app.settings.importable_catalog_ids(), vec!["vendor/new"]);
    let _ = app.update(Message::CatalogProbeProgress(provider, nonce, "vendor/new".into(),
        Err("HTTP 429 · rate limited".into()), crate::test_journal::Source::Provider));
    assert_eq!(app.settings.probe_results.len(), 1);
    app.settings.catalog_selected[index] = vec!["vendor/new".into()];
    assert!(app.settings.importable_catalog_ids().is_empty());
    app.settings.probe_busy = false;
    let _ = app.update(Message::SelectProvider(Provider::Gemini));
    assert!(app.settings.probe_results.is_empty());
}

#[test]
fn explicit_probe_distinguishes_temporary_failure_from_invalid_model() {
    let _dir = ConfigDir::new("probe-transient-classification");
    let mut app = configured();
    app.settings.probe_busy = true;
    app.keys.sync(&[1]);
    let provider = app.settings.provider;
    let nonce = app.settings.probe_nonce;
    for _ in 0..4 {
        app.settings.bulk_selected.insert("vendor/one".into());
        app.settings.catalog_selected[provider.index()] = vec!["vendor/one".into()];
        let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Started("vendor/one".into(), 1, 100, std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0)))));
        let failure = Failure { diagnosis: diagnostics::from_http(503, Some("overloaded")),
            trace: provider_api::Trace::default(), may_have_billed: true };
        let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Finished(1, 25, 0, 30, Some(failure))));
        let _ = app.update(Message::CatalogProbeProgress(provider, nonce, "vendor/one".into(),
            Err("HTTP 503 · overloaded".into()), crate::test_journal::Source::Provider));
        assert!(!app.settings.bulk_selected.contains("vendor/one"));
        assert!(app.settings.catalog_selected[provider.index()].is_empty());
    }
    assert!(app.model_health.is_enabled("vendor/one"));
    assert!(app.settings.probe_results.last().unwrap().2.contains("not necessarily mean"));
}

#[test]
fn explicit_probe_uses_real_model_diagnosis_not_guessed_status() {
    let _dir = ConfigDir::new("probe-actual-diagnosis");
    let mut app = configured();
    app.settings.probe_busy = true;
    app.keys.sync(&[1]);
    let provider = app.settings.provider;
    let nonce = app.settings.probe_nonce;
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Started("vendor/one".into(), 1, 100, std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0)))));
    let failure = Failure { diagnosis: diagnostics::from_http(400, Some("unknown model")),
        trace: provider_api::Trace::default(), may_have_billed: true };
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Finished(1, 25, 0, 30, Some(failure))));
    assert!(!app.model_health.is_enabled("vendor/one"));
    assert!(app.model_health.is_enabled("vendor/two"));
}

#[test]
fn late_single_test_does_not_deselect_another_provider() {
    let _dir = ConfigDir::new("late-single-test-selection");
    let mut app = configured();
    let _ = app.update(Message::SelectProvider(Provider::Gemini));
    let index = Provider::Gemini.index();
    app.settings.models[index] = vec!["vendor/one".into()];
    app.settings.chosen[index] = Some(0);
    app.settings.bulk_selected.insert("vendor/one".into());
    app.settings.catalog_selected[index] = vec!["vendor/one".into()];
    let outcome = AttemptOutcome { provider: Provider::OpenRouter, key_failures: vec![], model: "vendor/one".into(),
        reply: provider_api::Reply { content: "unexpected".into(), ..Default::default() },
        trace: provider_api::Trace::default(), attempts: 1, key_id: 1, journal_id: 0 };
    let _ = app.update(Message::AttemptDone(0, true, Box::new(outcome)));
    assert!(app.settings.bulk_selected.contains("vendor/one"));
    assert_eq!(app.settings.catalog_selected[index], vec!["vendor/one"]);
    assert_eq!(app.settings.chosen[index], Some(0));
}

#[test]
fn chat_refreshes_even_a_nonempty_stale_key_cache_before_sending() {
    let _dir = ConfigDir::new("chat-refresh-stale-cache");
    let mut app = configured();
    app.settings.key_ids = vec![1];
    app.drafts[0].text = "keep my draft".into();
    let _ = app.send_chat(false);
    assert!(app.key_refresh_pending);
    assert_eq!(app.drafts[0].text, "keep my draft");
    assert!(app.drafts[0].turns.is_empty());
    assert!(app.journal.entries().is_empty());
}

#[test]
fn successful_live_vault_lookup_continues_chat_with_those_keys() {
    let _dir = ConfigDir::new("chat-live-vault-keys");
    let mut app = configured();
    app.drafts[0].text = "message for provider".into();
    app.settings.key_ids = vec![999]; // stale list, not the actual vault answer
    let provider = app.settings.provider;
    let id = app.selected_draft;
    let _ = app.send_chat(false);
    let nonce = app.settings.key_list_nonce[provider.index()];
    let _ = app.update(Message::ChatKeysResolved(provider, nonce, id, false, "vendor/one".into(),
        SecretText::new("message for provider".into()), Ok(vec![7])));
    assert_eq!(app.settings.key_ids, vec![7]);
    assert!(app.drafts[0].busy);
    assert_eq!(app.drafts[0].turns[0].content, "message for provider");
    assert_eq!(app.journal.entries().last().unwrap().key_id, 7);
}

#[test]
fn changed_vault_during_chat_lookup_never_sends_stale_keys() {
    let _dir = ConfigDir::new("chat-lookup-invalidated");
    let mut app = configured();
    app.drafts[0].text = "keep my draft".into();
    let provider = app.settings.provider;
    let id = app.selected_draft;
    let _ = app.send_chat(false);
    let nonce = app.settings.key_list_nonce[provider.index()];
    let _ = app.update(Message::RefreshKeys);
    let _ = app.update(Message::ChatKeysResolved(provider, nonce, id, false, "vendor/one".into(),
        SecretText::new("keep my draft".into()), Ok(vec![1])));
    assert_eq!(app.drafts[0].text, "keep my draft");
    assert!(app.drafts[0].turns.is_empty());
    assert!(app.journal.entries().is_empty());
    assert!(app.settings.status.contains("no request was sent"));
}

#[test]
fn vault_lookup_failure_keeps_the_unsent_draft() {
    let _dir = ConfigDir::new("vault-lookup-draft");
    let mut app = configured();
    app.drafts[0].text = "do not lose this".into();
    app.key_refresh_pending = true;
    let provider = app.settings.provider;
    let id = app.selected_draft;
    let _ = app.update(Message::ChatKeysResolved(provider, app.settings.key_list_nonce[provider.index()], id, false, "vendor/one".into(),
        SecretText::new("do not lose this".into()), Err(VaultError::Unavailable)));
    assert_eq!(app.drafts[0].text, "do not lose this");
    assert!(!app.drafts[0].busy);
    assert!(!app.key_refresh_pending);
    assert!(app.drafts[0].error.as_deref().unwrap().contains("vault"));
}

#[test]
fn a_changed_draft_is_not_sent_after_a_delayed_key_lookup() {
    let _dir = ConfigDir::new("vault-lookup-changed");
    let mut app = configured();
    app.drafts[0].text = "new draft".into();
    app.key_refresh_pending = true;
    let provider = app.settings.provider;
    let id = app.selected_draft;
    let _ = app.update(Message::ChatKeysResolved(provider, app.settings.key_list_nonce[provider.index()], id, false, "vendor/one".into(),
        SecretText::new("old draft".into()), Ok(vec![42])));
    assert_eq!(app.drafts[0].text, "new draft");
    assert!(!app.drafts[0].busy);
    assert!(app.settings.status.contains("no request was sent"));
}

#[test]
fn personalisation_is_saved_and_prefix_is_only_for_chat_requests() {
    let _dir = ConfigDir::new("names");
    let mut app = configured();
    let _ = app.update(Message::SetUserName("Mina".into()));
    let _ = app.update(Message::SetAgentName("Nova".into()));
    let saved = PersistedSettings::load().expect("names saved");
    assert_eq!(saved.user_name, "Mina");
    assert_eq!(saved.agent_name, "Nova");
    let prefix = personalisation_prefix(&saved.user_name, &saved.agent_name);
    assert!(prefix.contains("call me Mina"));
    assert!(prefix.contains("name Nova"));
    assert_eq!(personalisation_prefix("", ""), "");
    assert!(!personalisation_prefix("a\nb", "").contains("a\nb"));
}

#[test]
fn key_rate_limits_do_not_disable_the_tested_model() {
    let _dir = ConfigDir::new("probe-rate-limit");
    let mut app = configured();
    let provider = app.settings.provider;
    app.settings.probe_busy = true;
    let nonce = app.settings.probe_nonce;
    for _ in 0..4 {
        let _ = app.update(Message::CatalogProbeProgress(provider, nonce, "vendor/one".into(),
            Err("HTTP 429 · rate limited".into()), crate::test_journal::Source::Provider));
    }
    assert!(app.model_health.is_enabled("vendor/one"), "a key rate limit is not a model failure");
}

#[test]
fn runtime_stage_keeps_catalog_safe_for_future_chat_saves() {
    use archx_shared::memory::{Item, Stage};
    let _dir = ConfigDir::new("stage-catalog");
    let mut app = configured();
    let provider = Provider::OpenRouter;
    let fake = CatalogModel { id: "vendor/cache".into(), name: "Cached model".into(), free: false, router: false, reasoning: false };
    app.store.store_catalog(provider, vec![fake.clone()]);
    app.settings.catalog[provider.index()] = vec![fake];
    app.memory_budget.set(Stage::Settings, Item::ModelCatalog, true);
    app.memory_budget.set(Stage::AgentIdle, Item::ModelCatalog, false);
    app.enter_surface("settings");
    assert_eq!(app.store.catalogs[provider.index()].len(), 1);
    assert_eq!(app.settings.catalog[provider.index()].len(), 1);
    app.enter_surface("agent");
    assert_eq!(app.store.catalogs[provider.index()].len(), 1);
    assert_eq!(app.settings.catalog[provider.index()].len(), 1);
    app.persist_chats_store();
    assert_eq!(archx_shared::transcripts::ChatStore::load().unwrap().catalogs[provider.index()].len(), 1);
    assert_eq!(app.settings.models[provider.index()].len(), 2);
}

#[test]
fn dropped_chat_render_cache_is_rebuilt_without_losing_transcript() {
    use archx_shared::memory::{Item, Stage};
    let _dir = ConfigDir::new("stage-chat");
    let mut app = configured();
    app.drafts[0].turns.push(Turn { role: "assistant", content: "**hello**".into() });
    app.drafts[0].reasoning.push(Some("reason".into()));
    app.drafts[0].formatted.push((0, markdown::Content::parse("**hello**"), Some("reason".into()), false));
    app.memory_budget.set(Stage::Settings, Item::ChatBodies, false);
    app.memory_budget.set(Stage::AgentIdle, Item::ChatBodies, true);
    app.enter_surface("settings");
    assert!(app.drafts[0].formatted.is_empty());
    assert_eq!(app.drafts[0].turns[0].content, "**hello**");
    app.enter_surface("agent");
    assert_eq!(app.drafts[0].formatted.len(), 1);
    assert_eq!(app.drafts[0].formatted[0].2.as_deref(), Some("reason"));
}

#[test]
fn changing_a_different_stage_does_not_release_the_current_cache() {
    use archx_shared::memory::{Item, Stage};
    let _dir = ConfigDir::new("stage-toggle");
    let mut app = configured();
    let provider = Provider::OpenRouter;
    app.store.store_catalog(provider, vec![CatalogModel { id: "x".into(), name: "x".into(), free: false, router: false, reasoning: false }]);
    app.memory_budget.set(Stage::Settings, Item::ModelCatalog, true);
    app.memory_budget.set(Stage::Launcher, Item::ModelCatalog, true);
    app.enter_surface("settings");
    let _ = app.update(Message::ToggleRuntime(Stage::Launcher, Item::ModelCatalog));
    assert_eq!(app.store.catalogs[provider.index()].len(), 1);
    let _ = app.leave_app();
    assert_eq!(app.store.catalogs[provider.index()].len(), 1);
}

#[test]
fn resting_keys_do_not_send_or_consume_the_draft() {
    let _dir = ConfigDir::new("resting-keys");
    let mut app = configured();
    app.settings.key_ids = vec![1, 2];
    app.keys.sync(&[1, 2]);
    let now = storage::now_secs();
    let rate = archx_shared::diagnostics::from_http(429, Some("rate limit"));
    app.keys.record_failure(1, &rate, now);
    app.keys.record_failure(2, &rate, now);
    app.drafts[0].text = "keep my message".into();
    let _ = app.send_chat_with_fresh_keys(false);
    assert_eq!(app.drafts[0].text, "keep my message");
    assert!(app.drafts[0].turns.is_empty());
    assert!(app.drafts[0].error.as_deref().unwrap_or("").contains("resting"));
    assert!(app.journal.entries().is_empty());
}

#[test]
fn failed_attempt_updates_the_used_key_not_the_next_rotation_pick() {
    let _dir = ConfigDir::new("actual-key-failure");
    let mut app = configured();
    app.keys.sync(&[1, 2]);
    let now = storage::now_secs();
    let plan = app.key_plan(now);
    let rate = archx_shared::diagnostics::from_http(429, Some("rate limit"));
    let failure = Failure { diagnosis: rate.clone(), trace: provider_api::Trace::default(), may_have_billed: true };
    let journal = app.journal.begin(Provider::OpenRouter.name(), "vendor/one".into(), plan[0], false, 0);
    app.fail_attempt(&failure, 1, journal, Provider::OpenRouter, "vendor/one", &[(plan[0], rate)], false);
    assert!(app.keys.slot(plan[0]).unwrap().cooling(now));
    assert!(!app.keys.slot(plan[1]).unwrap().cooling(now));
}

#[test]
fn old_provider_failure_does_not_change_new_provider_key_or_model_health() {
    let _dir = ConfigDir::new("provider-switch-outcome");
    let mut app = configured();
    app.settings.provider = Provider::Gemini;
    app.keys.sync(&[1]);
    let rate = archx_shared::diagnostics::from_http(429, Some("rate limit"));
    let failure = Failure { diagnosis: rate.clone(), trace: provider_api::Trace::default(), may_have_billed: true };
    let journal = app.journal.begin(Provider::OpenRouter.name(), "vendor/one".into(), 1, false, 0);
    app.fail_attempt(&failure, 1, journal, Provider::OpenRouter, "vendor/one", &[(1, rate)], false);
    assert_eq!(app.keys.slot(1).unwrap().failures, 0);
    assert_eq!(app.model_health.slots.iter().find(|slot| slot.id == "vendor/one").unwrap().provider_failures, 0);
}

#[test]
fn successful_fallback_still_rests_the_key_that_failed() {
    let _dir = ConfigDir::new("fallback-key-failure");
    let mut app = configured();
    app.keys.sync(&[1, 2]);
    let rate = archx_shared::diagnostics::from_http(429, Some("rate limit"));
    let journal = app.journal.begin(Provider::OpenRouter.name(), "vendor/one".into(), 1, false, 0);
    let outcome = AttemptOutcome {
        provider: Provider::OpenRouter, model: "vendor/one".into(), key_failures: vec![(1, rate)],
        reply: Reply { content: "ok".into(), ..Reply::default() }, trace: provider_api::Trace::default(),
        attempts: 2, key_id: 2, journal_id: journal,
    };
    app.finish_attempt(&outcome);
    assert!(app.keys.slot(1).unwrap().cooling(storage::now_secs()));
    assert!(!app.keys.slot(2).unwrap().cooling(storage::now_secs()));
}

#[test]
fn provider_switch_and_restart_keep_key_health_separate() {
    let _dir = ConfigDir::new("provider-health-scoping");
    let mut app = configured();
    app.keys.sync(&[1]);
    let now = storage::now_secs();
    let rate = archx_shared::diagnostics::from_http(429, Some("rate limit"));
    app.keys.record_failure(1, &rate, now);
    app.settings.models[Provider::Gemini.index()] = vec!["gemini-test".into()];
    let _ = app.update(Message::SelectProvider(Provider::Gemini));
    app.keys.sync(&[1]);
    assert!(app.model_health.slot("gemini-test").is_some());
    assert!(!app.keys.slot(1).unwrap().cooling(now));
    let saved = app.settings_document();
    saved.save().unwrap();
    let mut restored = App::new(archx_shared::persist::PersistedSettings::load());
    restored.keys.sync(&[1]);
    assert!(!restored.keys.slot(1).unwrap().cooling(now));
    let _ = restored.update(Message::SelectProvider(Provider::OpenRouter));
    assert!(restored.keys.slot(1).unwrap().cooling(now));
}

#[test]
fn late_failure_is_attributed_to_inactive_provider_and_survives_reload() {
    let _dir = ConfigDir::new("late-provider-outcome");
    let mut app = configured();
    app.keys.sync(&[1]);
    let _ = app.update(Message::SelectProvider(Provider::Gemini));
    app.keys.sync(&[1]);
    let rate = archx_shared::diagnostics::from_http(429, Some("rate limit"));
    let failure = Failure { diagnosis: rate.clone(), trace: provider_api::Trace::default(), may_have_billed: true };
    let journal = app.journal.begin(Provider::OpenRouter.name(), "vendor/one".into(), 1, false, 0);
    app.fail_attempt(&failure, 1, journal, Provider::OpenRouter, "vendor/one", &[(1, rate)], false);
    assert!(!app.keys.slot(1).unwrap().cooling(storage::now_secs()));
    let mut restored = App::new(archx_shared::persist::PersistedSettings::load());
    let _ = restored.update(Message::SelectProvider(Provider::OpenRouter));
    assert!(restored.keys.slot(1).unwrap().cooling(storage::now_secs()));
}

#[test]
fn a_probe_that_was_not_sent_preserves_the_model_selection() {
    let _dir = ConfigDir::new("unsent-probe-selection");
    let mut app = configured();
    let provider = app.settings.provider;
    let index = provider.index();
    app.settings.probe_busy = true;
    app.settings.bulk_selected.insert("vendor/one".into());
    app.settings.catalog_selected[index] = vec!["vendor/one".into()];
    let nonce = app.settings.probe_nonce;
    let _ = app.update(Message::CatalogProbeProgress(provider, nonce, "vendor/one".into(),
        Err("No saved key; no test was sent.".into()), crate::test_journal::Source::NotSent));
    assert!(app.settings.bulk_selected.contains("vendor/one"));
    assert_eq!(app.settings.catalog_selected[index], vec!["vendor/one"]);
    assert_eq!(app.settings.chosen[index], Some(0));
}

#[test]
fn a_probe_records_cooldown_for_the_actual_key() {
    let _dir = ConfigDir::new("probe-key-cooldown");
    let mut app = configured();
    app.settings.probe_busy = true;
    app.keys.sync(&[1, 2]);
    let provider = app.settings.provider;
    let nonce = app.settings.probe_nonce;
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Started("vendor/one".into(), 1, 100, std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0)))));
    let failure = Failure { diagnosis: archx_shared::diagnostics::from_http(429, Some("rate limit")),
        trace: provider_api::Trace::default(), may_have_billed: true };
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Finished(1, 25, 0, 30, Some(failure))));
    assert!(app.keys.slot(1).unwrap().cooling(storage::now_secs()));
    assert!(!app.keys.slot(2).unwrap().cooling(storage::now_secs()));
}

#[test]
fn starting_a_bulk_probe_does_not_clear_untested_selection() {
    let _dir = ConfigDir::new("bulk-probe-pending-selection");
    let mut app = configured();
    app.settings.bulk_selected.insert("vendor/one".into());
    app.settings.bulk_selected.insert("vendor/two".into());
    let _pending = app.update(Message::BulkRunSelected);
    assert!(app.settings.probe_busy);
    assert!(app.settings.bulk_selected.contains("vendor/one"));
    assert!(app.settings.bulk_selected.contains("vendor/two"));
}

#[test]
fn corrupt_chat_history_is_protected_from_automatic_overwrite() {
    let _dir = ConfigDir::new("corrupt-history-protection");
    std::fs::create_dir_all(storage::root()).unwrap();
    let original = b"{broken history";
    std::fs::write(storage::Area::Chats.path(), original).unwrap();
    let mut app = configured();
    assert!(app.chat_storage_blocked);
    app.drafts[0].turns.push(Turn { role: "user", content: "new unsaved message".into() });
    app.persist_chat(app.selected_draft);
    app.persist_now();
    assert_eq!(std::fs::read(storage::Area::Chats.path()).unwrap(), original.to_vec());
    assert!(app.notice.as_deref().unwrap_or("").contains("not saved"));
    let _ = app.update(Message::WipeArea(storage::Area::Chats));
    assert!(!app.chat_storage_blocked);
    assert!(!storage::Area::Chats.path().exists());
}

#[test]
fn unsupported_chat_document_is_protected_instead_of_partially_loaded() {
    let _dir = ConfigDir::new("unsupported-history-protection");
    let body = serde_json::json!({"chats": [{"id": 1, "turns": [
        {"role":"user", "content":"important"}, {"role":"tool", "content":"future data"}
    ]}], "catalogs": {}});
    storage::save(storage::Area::Chats, body).unwrap();
    let original = std::fs::read(storage::Area::Chats.path()).unwrap();
    let mut app = configured();
    assert!(app.chat_storage_blocked);
    app.persist_now();
    assert_eq!(std::fs::read(storage::Area::Chats.path()).unwrap(), original);
}

#[test]
fn long_chat_history_survives_app_restart() {
    let _dir = ConfigDir::new("long-history-restart");
    let mut app = configured();
    app.drafts[0].turns = (0..450).map(|i| Turn { role: "user", content: format!("message {i}") }).collect();
    app.drafts[0].reasoning = vec![None; 450];
    app.drafts[0].incomplete_slots = vec![449];
    app.persist_chat(app.selected_draft);
    let restored = App::new(None);
    assert!(!restored.chat_storage_blocked);
    assert_eq!(restored.drafts[0].turns.len(), 450);
    assert_eq!(restored.drafts[0].turns[449].content, "message 449");
    assert_eq!(restored.drafts[0].incomplete_slots, vec![449]);
}

#[test]
fn saving_other_chats_does_not_replace_their_recorded_model() {
    let _dir = ConfigDir::new("chat-model-attribution");
    let mut app = configured();
    app.drafts[0].model = Some("vendor/one".into());
    app.drafts[0].turns.push(Turn { role: "user", content: "hello".into() });
    app.settings.chosen[Provider::OpenRouter.index()] = Some(1);
    app.persist_chats();
    let stored = archx_shared::transcripts::ChatStore::load().unwrap();
    assert_eq!(stored.get(app.selected_draft).unwrap().model.as_deref(), Some("vendor/one"));
}

#[test]
fn single_test_vault_failure_does_not_deselect_an_unattempted_model() {
    let _dir = ConfigDir::new("single-test-missing-key");
    let mut app = configured();
    let provider = app.settings.provider;
    let index = provider.index();
    app.settings.bulk_selected.insert("vendor/one".into());
    app.settings.catalog_selected[index] = vec!["vendor/one".into()];
    app.settings.test_busy = true;
    let mut diagnosis = diagnostics::invalid_input();
    diagnosis.summary = VaultError::MissingKey.message().into();
    let failure = Failure { diagnosis, trace: provider_api::Trace::default(), may_have_billed: false };
    let _ = app.update(Message::AttemptFailed(1, true, Box::new(failure), 1, 0, provider,
        "vendor/one".into(), vec![], false));
    assert_eq!(app.settings.chosen[index], Some(0));
    assert!(app.settings.bulk_selected.contains("vendor/one"));
    assert_eq!(app.settings.catalog_selected[index], vec!["vendor/one"]);
    assert!(!app.settings.test_busy);
    assert!(app.settings.status.contains("not sent"));
    assert!(app.settings.status.contains("no longer available"));
}

#[test]
fn single_test_with_earlier_sent_attempt_is_still_deselected_after_vault_failure() {
    let _dir = ConfigDir::new("single-test-retry-missing-key");
    let mut app = configured();
    let provider = app.settings.provider;
    let index = provider.index();
    app.settings.bulk_selected.insert("vendor/one".into());
    app.settings.catalog_selected[index] = vec!["vendor/one".into()];
    let mut diagnosis = diagnostics::invalid_input();
    diagnosis.summary = VaultError::MissingKey.message().into();
    let failure = Failure { diagnosis, trace: provider_api::Trace::default(), may_have_billed: false };
    let _ = app.update(Message::AttemptFailed(1, true, Box::new(failure), 2, 0, provider,
        "vendor/one".into(), vec![], true));
    assert_eq!(app.settings.chosen[index], None);
    assert!(!app.settings.bulk_selected.contains("vendor/one"));
    assert!(app.settings.catalog_selected[index].is_empty());
    assert!(app.settings.status.contains("model deselected"));
}

#[test]
fn chat_vault_failure_after_key_selection_restores_the_draft() {
    let _dir = ConfigDir::new("chat-key-disappeared");
    let mut app = configured();
    app.drafts[0].text = "keep this message".into();
    app.settings.key_ids = vec![7];
    let id = app.selected_draft;
    let provider = app.settings.provider;
    let _ = app.send_chat_with_fresh_keys(false);
    assert!(app.drafts[0].busy);
    let mut diagnosis = diagnostics::invalid_input();
    diagnosis.summary = VaultError::MissingKey.message().into();
    let failure = Failure { diagnosis, trace: provider_api::Trace::default(), may_have_billed: false };
    let _ = app.update(Message::AttemptFailed(id, false, Box::new(failure), 1, 0, provider,
        "vendor/one".into(), vec![], false));
    assert!(!app.drafts[0].busy);
    assert_eq!(app.drafts[0].text, "keep this message");
    assert!(app.drafts[0].turns.is_empty());
    assert!(app.drafts[0].error.as_deref().unwrap().contains("no longer available"));
}

#[test]
fn debug_clear_reports_disk_removal_failure_and_preserves_export_warning() {
    let _dir = ConfigDir::new("debug-clear-disk-error");
    let mut app = configured();
    app.journal.begin("OpenRouter", "vendor/model".into(), 1, false, 42);
    let path = storage::Area::Debug.path();
    // A directory at the file path is a deterministic removal failure on all OSes.
    std::fs::create_dir_all(&path).unwrap();
    let _ = app.update(Message::DebugWipe);
    assert!(app.journal.is_empty());
    assert!(path.is_dir());
    let notice = app.notice.as_deref().unwrap();
    assert!(notice.contains("could not be removed"));
    assert!(notice.contains("exported files are not deleted"));
}

#[test]
fn debug_clear_reports_retained_temporary_file() {
    let _dir = ConfigDir::new("debug-clear-temp-error");
    let mut app = configured();
    let temporary = storage::Area::Debug.path().with_extension("json.tmp");
    std::fs::create_dir_all(&temporary).unwrap();
    let _ = app.update(Message::DebugWipe);
    assert!(app.notice.as_deref().unwrap().contains("could not be removed"));
    assert!(temporary.is_dir());
}

#[test]
fn debug_clear_removes_saved_journal_and_reports_export_limitation() {
    let _dir = ConfigDir::new("debug-clear-success");
    let mut app = configured();
    let path = storage::Area::Debug.path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "synthetic legacy journal").unwrap();
    let _ = app.update(Message::DebugWipe);
    assert!(!path.exists());
    let notice = app.notice.as_deref().unwrap();
    assert!(notice.contains("journal cleared"));
    assert!(notice.contains("exported files are not deleted"));
}

#[test]
fn model_probe_echoed_credentials_are_not_saved_or_displayed() {
    let _dir = ConfigDir::new("probe-echo-privacy");
    let mut app = configured();
    let provider = app.settings.provider;
    let fake_secret = "synthetic-echo-sensitive-value";
    let reply = format!("OK {fake_secret}");
    app.settings.probe_busy = true;
    let nonce = app.settings.probe_nonce;
    let _ = app.update(Message::CatalogProbeProgress(provider, nonce, "vendor/one".into(),
        Ok((SecretText::new(reply.clone()), 10)), crate::test_journal::Source::Provider));
    assert!(app.settings.probe_results[0].1);
    assert!(!app.settings.probe_results[0].2.contains(fake_secret));
    let disk = std::fs::read_to_string(storage::Area::ModelTests.path()).unwrap();
    assert!(!disk.contains(fake_secret));

    let outcome = AttemptOutcome {
        provider, model: "vendor/one".into(), key_failures: vec![],
        reply: Reply { content: reply, ..Reply::default() }, trace: provider_api::Trace::default(),
        attempts: 1, key_id: 1, journal_id: 0,
    };
    let _ = app.update(Message::AttemptDone(0, true, Box::new(outcome)));
    assert!(app.settings.test_evidence.as_deref().unwrap().contains("found"));
    assert!(!app.settings.test_evidence.as_deref().unwrap().contains(fake_secret));
    let disk = std::fs::read_to_string(storage::Area::ModelTests.path()).unwrap();
    assert!(!disk.contains(fake_secret));
}

#[test]
fn probe_cancel_marks_inflight_and_ignores_late_events() {
    let _dir = ConfigDir::new("probe-cancel-inflight");
    let mut app = configured();
    let provider = app.settings.provider;
    app.settings.probe_busy = true;
    let nonce = app.settings.probe_nonce;
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Started("vendor/one".into(), 1, 42, std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0)))));
    assert_eq!(app.journal.entries().len(), 1);
    assert_eq!(app.journal.entries()[0].outcome, debug_log::Outcome::Pending);
    let _ = app.update(Message::CancelCatalogProbe);
    assert!(!app.settings.probe_busy);
    assert_eq!(app.journal.entries()[0].outcome, debug_log::Outcome::Failed);
    assert!(app.probe_journal_pending.is_none());
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Finished(1, 5, 5, 10, None)));
    assert_eq!(app.journal.entries()[0].outcome, debug_log::Outcome::Failed);
    assert!(app.settings.probe_results.is_empty());
}

#[test]
fn probe_start_acknowledges_only_after_journal_persistence() {
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::Arc;
    let dir = ConfigDir::new("probe-journal-ack");
    let mut app = configured();
    let provider = app.settings.provider;
    app.settings.probe_busy = true;
    let nonce = app.settings.probe_nonce;
    let ok = Arc::new(AtomicU8::new(0));
    let _ = app.update(Message::ProbeEvent(provider, nonce,
        ProbeEvent::Started("vendor/one".into(), 1, 42, ok.clone())));
    assert_eq!(ok.load(Ordering::Acquire), 1);
    assert!(storage::load_body(storage::Area::Debug).is_some());
    let _ = app.update(Message::ProbeEvent(provider, nonce, ProbeEvent::Finished(1, 1, 1, 1, None)));
    // A directory at the temporary-file path reliably prevents the next save.
    std::fs::create_dir_all(dir.path.join("debug-journal.json.tmp")).unwrap();
    let failed = Arc::new(AtomicU8::new(0));
    let _ = app.update(Message::ProbeEvent(provider, nonce,
        ProbeEvent::Started("vendor/two".into(), 1, 42, failed.clone())));
    assert_eq!(failed.load(Ordering::Acquire), 2);
    assert!(app.probe_journal_pending.is_none());
    assert_eq!(app.journal.entries().last().unwrap().outcome, debug_log::Outcome::Failed);
}

#[test]
fn navigating_settings_does_not_cancel_a_model_test_run() {
    let _dir = ConfigDir::new("probe-navigation");
    let mut app = configured();
    app.settings.probe_busy = true;
    let provider = app.settings.provider;
    let nonce = app.settings.probe_nonce;
    let _ = app.update(Message::SettingsSection(Section::General));
    assert!(app.settings.probe_busy);
    assert_eq!(app.settings.probe_nonce, nonce);
    let ack = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(0));
    let _ = app.update(Message::ProbeEvent(provider, nonce,
        ProbeEvent::Started("vendor/one".into(), 1, 42, ack.clone())));
    assert_eq!(ack.load(std::sync::atomic::Ordering::Acquire), 1);
    let _ = app.update(Message::CancelCatalogProbe);
    assert!(!app.settings.probe_busy);
}
