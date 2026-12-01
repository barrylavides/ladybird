/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::model::{InputTab, OpenTarget, SavedTab, TabGroup, TabSaverState, next_id, now_ms};
use std::fs;
use std::path::{Path, PathBuf};

const STORAGE_FILE_NAME: &str = "saved-tabs.json";

#[derive(Debug)]
pub struct TabSaverStore {
    storage_path: PathBuf,
    state: TabSaverState,
}

impl TabSaverStore {
    pub fn open(data_dir: impl AsRef<Path>) -> Self {
        let storage_path = data_dir.as_ref().join(STORAGE_FILE_NAME);
        let state = load_state_from_disk(&storage_path).unwrap_or_default();
        Self { storage_path, state }
    }

    pub fn state(&self) -> &TabSaverState {
        &self.state
    }

    pub fn update_options(&mut self, open_target: Option<OpenTarget>, keep_on_restore: Option<bool>) {
        if let Some(target) = open_target {
            self.state.options.open_target = target;
        }
        if let Some(keep) = keep_on_restore {
            self.state.options.keep_on_restore = keep;
        }
        self.persist();
    }

    pub fn collapse_tabs(&mut self, input_tabs: Vec<InputTab>) -> usize {
        let saved_tabs: Vec<SavedTab> = input_tabs
            .into_iter()
            .filter(|tab| is_saveable_url(&tab.url))
            .map(|tab| {
                let url = tab.url.trim().to_owned();
                let title = tab.title.trim().to_owned();
                let title = if title.is_empty() { url.clone() } else { title };
                SavedTab {
                    id: next_id("tab"),
                    url,
                    title,
                }
            })
            .collect();

        let count = saved_tabs.len();
        if count == 0 {
            return 0;
        }

        let group = TabGroup {
            id: next_id("grp"),
            created_at_ms: now_ms(),
            name: None,
            locked: false,
            tabs: saved_tabs,
        };

        self.state.groups.insert(0, group);
        self.persist();
        count
    }

    pub fn restore_tab(&mut self, group_id: &str, tab_id: &str) -> Option<String> {
        let group_index = self.state.groups.iter().position(|group| group.id == group_id)?;
        let tab_index = self.state.groups[group_index]
            .tabs
            .iter()
            .position(|tab| tab.id == tab_id)?;

        let url = self.state.groups[group_index].tabs[tab_index].url.clone();

        if !self.state.groups[group_index].locked && !self.state.options.keep_on_restore {
            self.state.groups[group_index].tabs.remove(tab_index);
            if self.state.groups[group_index].tabs.is_empty() {
                self.state.groups.remove(group_index);
            }
            self.persist();
        }

        Some(url)
    }

    pub fn restore_group(&mut self, group_id: &str) -> Vec<String> {
        let Some(group_index) = self.state.groups.iter().position(|group| group.id == group_id) else {
            return Vec::new();
        };

        let urls: Vec<String> = self.state.groups[group_index]
            .tabs
            .iter()
            .map(|tab| tab.url.clone())
            .collect();

        if !self.state.groups[group_index].locked && !self.state.options.keep_on_restore {
            self.state.groups.remove(group_index);
            self.persist();
        }

        urls
    }

    pub fn delete_tab(&mut self, group_id: &str, tab_id: &str) -> bool {
        let Some(group_index) = self.state.groups.iter().position(|group| group.id == group_id) else {
            return false;
        };
        let Some(tab_index) = self.state.groups[group_index]
            .tabs
            .iter()
            .position(|tab| tab.id == tab_id)
        else {
            return false;
        };

        self.state.groups[group_index].tabs.remove(tab_index);
        if self.state.groups[group_index].tabs.is_empty() {
            self.state.groups.remove(group_index);
        }
        self.persist();
        true
    }

    pub fn delete_group(&mut self, group_id: &str) -> bool {
        let Some(group_index) = self.state.groups.iter().position(|group| group.id == group_id) else {
            return false;
        };
        self.state.groups.remove(group_index);
        self.persist();
        true
    }

    pub fn rename_group(&mut self, group_id: &str, name: &str) -> bool {
        let Some(group) = self.state.groups.iter_mut().find(|group| group.id == group_id) else {
            return false;
        };
        let trimmed = name.trim();
        group.name = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        };
        self.persist();
        true
    }

    pub fn toggle_lock(&mut self, group_id: &str) -> bool {
        let Some(group) = self.state.groups.iter_mut().find(|group| group.id == group_id) else {
            return false;
        };
        group.locked = !group.locked;
        self.persist();
        true
    }

    /// Exports all saved tab groups in OneTab's plain-text format:
    /// `https://example.com | Example Title` with blank lines separating groups.
    pub fn export_text(&self) -> String {
        self.state
            .groups
            .iter()
            .map(|group| {
                group
                    .tabs
                    .iter()
                    .map(|tab| {
                        if tab.title.is_empty() || tab.title == tab.url {
                            tab.url.clone()
                        } else {
                            format!("{} | {}", tab.url, tab.title)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Imports OneTab's plain-text format (`url | title`, blank lines separating groups).
    /// Returns the total number of tabs imported.
    pub fn import_text(&mut self, text: &str) -> usize {
        let mut parsed_groups: Vec<Vec<InputTab>> = Vec::new();
        let mut current_group: Vec<InputTab> = Vec::new();

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                if !current_group.is_empty() {
                    parsed_groups.push(std::mem::take(&mut current_group));
                }
                continue;
            }

            let (url, title) = match line.split_once('|') {
                Some((left, right)) => (left.trim(), right.trim()),
                None => (line, ""),
            };

            if is_saveable_url(url) {
                current_group.push(InputTab {
                    url: url.to_owned(),
                    title: title.to_owned(),
                });
            }
        }

        if !current_group.is_empty() {
            parsed_groups.push(current_group);
        }

        let mut total_imported = 0;
        for group_tabs in parsed_groups.into_iter().rev() {
            total_imported += self.collapse_tabs(group_tabs);
        }
        total_imported
    }

    fn persist(&self) {
        if let Some(parent) = self.storage_path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            eprintln!("TabSaver: failed to create data directory {}: {error}", parent.display());
            return;
        }

        let Ok(serialized) = serde_json::to_string_pretty(&self.state) else {
            eprintln!("TabSaver: failed to serialize saved tabs state");
            return;
        };

        let temp_path = self.storage_path.with_extension("json.tmp");
        if let Err(error) = fs::write(&temp_path, serialized) {
            eprintln!("TabSaver: failed to write {}: {error}", temp_path.display());
            return;
        }

        if let Err(error) = fs::rename(&temp_path, &self.storage_path) {
            eprintln!(
                "TabSaver: failed to replace {}: {error}",
                self.storage_path.display()
            );
        }
    }
}

pub fn is_saveable_url(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return false;
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "about:blank" || lower == "about:newtab" || lower == "about:savedtabs" {
        return false;
    }

    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("about:")
}

fn load_state_from_disk(path: &Path) -> Option<TabSaverState> {
    let contents = fs::read_to_string(path).ok()?;
    let mut state: TabSaverState = serde_json::from_str(&contents).ok()?;
    state.version = TabSaverState::CURRENT_VERSION;
    Some(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    fn temp_data_dir(label: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("ladybird-tabsaver-test-{label}-{}", next_id("dir")));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn collapse_filters_internal_pages_and_persists() {
        let dir = temp_data_dir("collapse");
        {
            let mut store = TabSaverStore::open(&dir);
            let saved = store.collapse_tabs(vec![
                InputTab {
                    url: "about:savedtabs".into(),
                    title: "Saved Tabs".into(),
                },
                InputTab {
                    url: "about:newtab".into(),
                    title: "New Tab".into(),
                },
                InputTab {
                    url: "https://ladybird.org/".into(),
                    title: "Ladybird".into(),
                },
                InputTab {
                    url: "https://rust-lang.org/".into(),
                    title: String::new(),
                },
            ]);
            assert_eq!(saved, 2);
            assert_eq!(store.state().groups.len(), 1);
            assert_eq!(store.state().groups[0].tabs[1].title, "https://rust-lang.org/");
        }

        // Reload from disk and verify persistence.
        let reloaded = TabSaverStore::open(&dir);
        assert_eq!(reloaded.state().groups.len(), 1);
        assert_eq!(reloaded.state().total_tabs(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_respects_lock_state() {
        let dir = temp_data_dir("lock");
        let mut store = TabSaverStore::open(&dir);
        store.collapse_tabs(vec![
            InputTab {
                url: "https://a.example/".into(),
                title: "A".into(),
            },
            InputTab {
                url: "https://b.example/".into(),
                title: "B".into(),
            },
        ]);

        let group_id = store.state().groups[0].id.clone();
        let tab_a_id = store.state().groups[0].tabs[0].id.clone();

        // Lock group -> restoring a tab keeps it in the list.
        assert!(store.toggle_lock(&group_id));
        assert_eq!(
            store.restore_tab(&group_id, &tab_a_id).as_deref(),
            Some("https://a.example/")
        );
        assert_eq!(store.state().total_tabs(), 2);

        // Unlock -> restoring removes the tab; restoring group removes the rest.
        assert!(store.toggle_lock(&group_id));
        assert_eq!(
            store.restore_tab(&group_id, &tab_a_id).as_deref(),
            Some("https://a.example/")
        );
        assert_eq!(store.state().total_tabs(), 1);

        let rest = store.restore_group(&group_id);
        assert_eq!(rest, vec!["https://b.example/"]);
        assert!(store.state().groups.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_and_export_onetab_text_roundtrip() {
        let dir = temp_data_dir("import-export");
        let mut store = TabSaverStore::open(&dir);

        let imported = store.import_text(
            "https://one.example/ | One\nhttps://two.example/\n\nhttps://three.example/ | Three\n",
        );
        assert_eq!(imported, 3);
        assert_eq!(store.state().groups.len(), 2);

        let exported = store.export_text();
        assert_eq!(
            exported,
            "https://one.example/ | One\nhttps://two.example/\n\nhttps://three.example/ | Three"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
