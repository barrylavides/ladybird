/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::model::{InputTab, OpenTarget, TabSaverState};
use crate::store::TabSaverStore;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct ProtocolResponse {
    pub state: TabSaverState,
    pub total_tabs: usize,
    pub open_urls: Vec<String>,
    pub open_target: OpenTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl ProtocolResponse {
    fn from_store(store: &TabSaverStore) -> Self {
        let state = store.state().clone();
        let total_tabs = state.total_tabs();
        let open_target = state.options.open_target;
        Self {
            state,
            total_tabs,
            open_urls: Vec::new(),
            open_target,
            export_text: None,
            saved_count: None,
            error: None,
        }
    }

    fn with_error(store: &TabSaverStore, message: impl Into<String>) -> Self {
        let mut response = Self::from_store(store);
        response.error = Some(message.into());
        response
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TabRefPayload {
    group_id: String,
    tab_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupRefPayload {
    group_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameGroupPayload {
    group_id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportTextPayload {
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateOptionsPayload {
    #[serde(default)]
    open_target: Option<OpenTarget>,
    #[serde(default)]
    keep_on_restore: Option<bool>,
}

pub fn handle_collapse_tabs(store: &mut TabSaverStore, tabs_json: &str) -> ProtocolResponse {
    let tabs: Vec<InputTab> = match serde_json::from_str(tabs_json) {
        Ok(tabs) => tabs,
        Err(error) => return ProtocolResponse::with_error(store, format!("Invalid tabs payload: {error}")),
    };

    let saved_count = store.collapse_tabs(tabs);
    let mut response = ProtocolResponse::from_store(store);
    response.saved_count = Some(saved_count);
    response
}

pub fn handle_webui_message(store: &mut TabSaverStore, name: &str, data_json: &str) -> ProtocolResponse {
    match name {
        "loadState" => ProtocolResponse::from_store(store),
        "restoreTab" => {
            let Ok(payload) = serde_json::from_str::<TabRefPayload>(data_json) else {
                return ProtocolResponse::with_error(store, "Invalid restoreTab payload");
            };
            let url = store.restore_tab(&payload.group_id, &payload.tab_id);
            let mut response = ProtocolResponse::from_store(store);
            if let Some(url) = url {
                response.open_urls.push(url);
            }
            response
        }
        "restoreGroup" => {
            let Ok(payload) = serde_json::from_str::<GroupRefPayload>(data_json) else {
                return ProtocolResponse::with_error(store, "Invalid restoreGroup payload");
            };
            let urls = store.restore_group(&payload.group_id);
            let mut response = ProtocolResponse::from_store(store);
            response.open_urls = urls;
            response
        }
        "deleteTab" => {
            let Ok(payload) = serde_json::from_str::<TabRefPayload>(data_json) else {
                return ProtocolResponse::with_error(store, "Invalid deleteTab payload");
            };
            store.delete_tab(&payload.group_id, &payload.tab_id);
            ProtocolResponse::from_store(store)
        }
        "deleteGroup" => {
            let Ok(payload) = serde_json::from_str::<GroupRefPayload>(data_json) else {
                return ProtocolResponse::with_error(store, "Invalid deleteGroup payload");
            };
            store.delete_group(&payload.group_id);
            ProtocolResponse::from_store(store)
        }
        "renameGroup" => {
            let Ok(payload) = serde_json::from_str::<RenameGroupPayload>(data_json) else {
                return ProtocolResponse::with_error(store, "Invalid renameGroup payload");
            };
            store.rename_group(&payload.group_id, &payload.name);
            ProtocolResponse::from_store(store)
        }
        "toggleLock" => {
            let Ok(payload) = serde_json::from_str::<GroupRefPayload>(data_json) else {
                return ProtocolResponse::with_error(store, "Invalid toggleLock payload");
            };
            store.toggle_lock(&payload.group_id);
            ProtocolResponse::from_store(store)
        }
        "exportText" => {
            let mut response = ProtocolResponse::from_store(store);
            response.export_text = Some(store.export_text());
            response
        }
        "importText" => {
            let Ok(payload) = serde_json::from_str::<ImportTextPayload>(data_json) else {
                return ProtocolResponse::with_error(store, "Invalid importText payload");
            };
            let imported = store.import_text(&payload.text);
            let mut response = ProtocolResponse::from_store(store);
            response.saved_count = Some(imported);
            response
        }
        "updateOptions" => {
            let Ok(payload) = serde_json::from_str::<UpdateOptionsPayload>(data_json) else {
                return ProtocolResponse::with_error(store, "Invalid updateOptions payload");
            };
            store.update_options(payload.open_target, payload.keep_on_restore);
            ProtocolResponse::from_store(store)
        }
        other => ProtocolResponse::with_error(store, format!("Unknown message: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::next_id;
    use std::env;
    use std::fs;

    #[test]
    fn protocol_handles_collapse_rename_and_restore() {
        let dir = env::temp_dir().join(format!("ladybird-tabsaver-proto-{}", next_id("dir")));
        fs::create_dir_all(&dir).expect("create temp dir");
        let mut store = TabSaverStore::open(&dir);

        let collapsed = handle_collapse_tabs(
            &mut store,
            r#"[{"url":"https://ladybird.org/","title":"Ladybird"},{"url":"https://example.com/","title":"Example"}]"#,
        );
        assert_eq!(collapsed.saved_count, Some(2));
        assert_eq!(collapsed.total_tabs, 2);

        let group_id = collapsed.state.groups[0].id.clone();
        let renamed = handle_webui_message(
            &mut store,
            "renameGroup",
            &serde_json::json!({ "groupId": group_id, "name": "Research" }).to_string(),
        );
        assert_eq!(renamed.state.groups[0].name.as_deref(), Some("Research"));

        let restored = handle_webui_message(
            &mut store,
            "restoreGroup",
            &serde_json::json!({ "groupId": group_id }).to_string(),
        );
        assert_eq!(
            restored.open_urls,
            vec!["https://ladybird.org/", "https://example.com/"]
        );
        assert_eq!(restored.total_tabs, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn protocol_persists_options_and_keeps_tabs_on_restore() {
        let dir = env::temp_dir().join(format!("ladybird-tabsaver-opts-{}", next_id("dir")));
        fs::create_dir_all(&dir).expect("create temp dir");
        let mut store = TabSaverStore::open(&dir);

        let collapsed = handle_collapse_tabs(
            &mut store,
            r#"[{"url":"https://ladybird.org/","title":"Ladybird"}]"#,
        );
        let group_id = collapsed.state.groups[0].id.clone();
        let tab_id = collapsed.state.groups[0].tabs[0].id.clone();

        let updated = handle_webui_message(
            &mut store,
            "updateOptions",
            r#"{"openTarget":"new_window","keepOnRestore":true}"#,
        );
        assert_eq!(updated.open_target, OpenTarget::NewWindow);
        assert!(updated.state.options.keep_on_restore);

        let restored = handle_webui_message(
            &mut store,
            "restoreTab",
            &serde_json::json!({ "groupId": group_id, "tabId": tab_id }).to_string(),
        );
        assert_eq!(restored.open_target, OpenTarget::NewWindow);
        assert_eq!(restored.open_urls, vec!["https://ladybird.org/"]);
        assert_eq!(restored.total_tabs, 1);

        let reloaded = TabSaverStore::open(&dir);
        assert_eq!(reloaded.state().options.open_target, OpenTarget::NewWindow);
        assert!(reloaded.state().options.keep_on_restore);

        let _ = fs::remove_dir_all(&dir);
    }
}
