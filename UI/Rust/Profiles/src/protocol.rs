/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::model::ProfilesView;
use crate::store::ProfilesStore;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct ProfilesResponse {
    pub state: ProfilesView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_profile: Option<String>,
    #[serde(default)]
    pub launch_temporary: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl ProfilesResponse {
    fn from_store(store: &ProfilesStore) -> Self {
        Self {
            state: store.view(),
            launch_profile: None,
            launch_temporary: false,
            error: None,
        }
    }

    fn with_error(store: &ProfilesStore, message: impl Into<String>) -> Self {
        let mut response = Self::from_store(store);
        response.error = Some(message.into());
        response
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateProfilePayload {
    name: String,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    launch: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameProfilePayload {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetColorPayload {
    id: String,
    color: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileIdPayload {
    id: String,
}

pub fn handle_webui_message(store: &mut ProfilesStore, name: &str, data_json: &str) -> ProfilesResponse {
    match name {
        "loadProfiles" => {
            store.reload();
            ProfilesResponse::from_store(store)
        }
        "createProfile" => {
            let Ok(payload) = serde_json::from_str::<CreateProfilePayload>(data_json) else {
                return ProfilesResponse::with_error(store, "Invalid createProfile payload");
            };
            match store.create_profile(&payload.name, payload.color.as_deref()) {
                Ok(entry) => {
                    let mut response = ProfilesResponse::from_store(store);
                    if payload.launch {
                        response.launch_profile = Some(entry.id);
                    }
                    response
                }
                Err(error) => ProfilesResponse::with_error(store, error),
            }
        }
        "renameProfile" => {
            let Ok(payload) = serde_json::from_str::<RenameProfilePayload>(data_json) else {
                return ProfilesResponse::with_error(store, "Invalid renameProfile payload");
            };
            match store.rename_profile(&payload.id, &payload.name) {
                Ok(()) => ProfilesResponse::from_store(store),
                Err(error) => ProfilesResponse::with_error(store, error),
            }
        }
        "setColor" => {
            let Ok(payload) = serde_json::from_str::<SetColorPayload>(data_json) else {
                return ProfilesResponse::with_error(store, "Invalid setColor payload");
            };
            match store.set_color(&payload.id, &payload.color) {
                Ok(()) => ProfilesResponse::from_store(store),
                Err(error) => ProfilesResponse::with_error(store, error),
            }
        }
        "launchProfile" => {
            let Ok(payload) = serde_json::from_str::<ProfileIdPayload>(data_json) else {
                return ProfilesResponse::with_error(store, "Invalid launchProfile payload");
            };
            match store.mark_launched(&payload.id) {
                Ok(id) => {
                    let mut response = ProfilesResponse::from_store(store);
                    response.launch_profile = Some(id);
                    response
                }
                Err(error) => ProfilesResponse::with_error(store, error),
            }
        }
        "launchGuest" => {
            store.reload();
            let mut response = ProfilesResponse::from_store(store);
            response.launch_temporary = true;
            response
        }
        "deleteProfile" => {
            let Ok(payload) = serde_json::from_str::<ProfileIdPayload>(data_json) else {
                return ProfilesResponse::with_error(store, "Invalid deleteProfile payload");
            };
            match store.delete_profile(&payload.id) {
                Ok(()) => ProfilesResponse::from_store(store),
                Err(error) => ProfilesResponse::with_error(store, error),
            }
        }
        other => ProfilesResponse::with_error(store, format!("Unknown message: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::now_ms;
    use std::env;
    use std::fs;

    #[test]
    fn protocol_creates_renames_and_launches_profile() {
        let root = env::temp_dir().join(format!("ladybird-profiles-proto-{}", now_ms()));
        let config = root.join("config");
        let data = root.join("data");
        fs::create_dir_all(&config).expect("create config");
        fs::create_dir_all(&data).expect("create data");

        let mut store = ProfilesStore::open(&config, &data, "developer", false);
        let created = handle_webui_message(
            &mut store,
            "createProfile",
            r##"{"name":"Work","color":"#16a34a","launch":true}"##,
        );
        assert_eq!(created.launch_profile.as_deref(), Some("work"));
        assert_eq!(created.state.profiles.len(), 2);

        let renamed = handle_webui_message(
            &mut store,
            "renameProfile",
            r#"{"id":"work","name":"Work Main"}"#,
        );
        assert!(
            renamed
                .state
                .profiles
                .iter()
                .any(|p| p.id == "work" && p.display_name == "Work Main")
        );

        let _ = fs::remove_dir_all(&root);
    }
}
