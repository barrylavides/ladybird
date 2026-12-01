/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::model::{
    PROFILE_COLORS, ProfileEntry, ProfileViewItem, ProfilesCatalog, ProfilesView,
    default_color_for_index, default_display_name, is_valid_profile_id, now_ms,
    slugify_profile_name,
};
use std::fs;
use std::path::{Path, PathBuf};

const CATALOG_FILE_NAME: &str = "profiles.json";

#[derive(Debug)]
pub struct ProfilesStore {
    config_profiles_dir: PathBuf,
    data_profiles_dir: PathBuf,
    current_id: String,
    is_temporary: bool,
    catalog: ProfilesCatalog,
}

impl ProfilesStore {
    pub fn open(
        config_profiles_dir: impl AsRef<Path>,
        data_profiles_dir: impl AsRef<Path>,
        current_id: &str,
        is_temporary: bool,
    ) -> Self {
        let mut store = Self {
            config_profiles_dir: config_profiles_dir.as_ref().to_path_buf(),
            data_profiles_dir: data_profiles_dir.as_ref().to_path_buf(),
            current_id: current_id.to_owned(),
            is_temporary,
            catalog: ProfilesCatalog::new(),
        };
        store.sync_from_disk();
        store.touch_current_profile();
        store
    }

    pub fn reload(&mut self) {
        self.sync_from_disk();
    }

    pub fn view(&self) -> ProfilesView {
        let mut profiles: Vec<ProfileViewItem> = self
            .catalog
            .profiles
            .iter()
            .map(|entry| ProfileViewItem {
                id: entry.id.clone(),
                display_name: entry.display_name.clone(),
                color: entry.color.clone(),
                is_current: !self.is_temporary && entry.id == self.current_id,
                last_used_ms: entry.last_used_ms,
            })
            .collect();

        profiles.sort_by(|a, b| {
            b.is_current
                .cmp(&a.is_current)
                .then_with(|| b.last_used_ms.cmp(&a.last_used_ms))
                .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
        });

        ProfilesView {
            current_id: self.current_id.clone(),
            is_temporary: self.is_temporary,
            colors: PROFILE_COLORS.iter().map(|c| (*c).to_owned()).collect(),
            profiles,
        }
    }

    pub fn create_profile(&mut self, display_name: &str, color: Option<&str>) -> Result<ProfileEntry, String> {
        self.sync_from_disk();

        let trimmed = display_name.trim();
        if trimmed.is_empty() {
            return Err("Profile name cannot be empty".to_owned());
        }

        let base_slug = slugify_profile_name(trimmed);
        let mut candidate = base_slug.clone();
        let mut suffix: u32 = 2;
        while self.catalog.profiles.iter().any(|entry| entry.id == candidate)
            || self.config_profiles_dir.join(&candidate).exists()
        {
            candidate = format!("{base_slug}-{suffix}");
            suffix += 1;
        }

        let chosen_color = color
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map_or_else(
                || default_color_for_index(self.catalog.profiles.len()),
                ToOwned::to_owned,
            );

        let entry = ProfileEntry {
            id: candidate.clone(),
            display_name: trimmed.to_owned(),
            color: chosen_color,
            last_used_ms: now_ms(),
        };

        let profile_config_dir = self.config_profiles_dir.join(&candidate);
        if let Err(error) = fs::create_dir_all(&profile_config_dir) {
            return Err(format!("Failed to create profile directory: {error}"));
        }

        self.catalog.profiles.push(entry.clone());
        self.persist();
        Ok(entry)
    }

    pub fn rename_profile(&mut self, id: &str, display_name: &str) -> Result<(), String> {
        self.sync_from_disk();

        let trimmed = display_name.trim();
        if trimmed.is_empty() {
            return Err("Profile name cannot be empty".to_owned());
        }

        let Some(entry) = self.catalog.profiles.iter_mut().find(|entry| entry.id == id) else {
            return Err(format!("Profile '{id}' not found"));
        };
        entry.display_name = trimmed.to_owned();
        self.persist();
        Ok(())
    }

    pub fn set_color(&mut self, id: &str, color: &str) -> Result<(), String> {
        self.sync_from_disk();

        let trimmed = color.trim();
        if trimmed.is_empty() {
            return Err("Color cannot be empty".to_owned());
        }

        let Some(entry) = self.catalog.profiles.iter_mut().find(|entry| entry.id == id) else {
            return Err(format!("Profile '{id}' not found"));
        };
        entry.color = trimmed.to_owned();
        self.persist();
        Ok(())
    }

    pub fn delete_profile(&mut self, id: &str) -> Result<(), String> {
        self.sync_from_disk();

        if !is_valid_profile_id(id) {
            return Err(format!("Invalid profile id '{id}'"));
        }
        if !self.is_temporary && id == self.current_id {
            return Err("Cannot delete the currently active profile".to_owned());
        }

        let Some(index) = self.catalog.profiles.iter().position(|entry| entry.id == id) else {
            return Err(format!("Profile '{id}' not found"));
        };
        self.catalog.profiles.remove(index);
        self.persist();

        for base_dir in [&self.config_profiles_dir, &self.data_profiles_dir] {
            let target = base_dir.join(id);
            if target.exists() {
                let _ = fs::remove_dir_all(&target);
            }
        }

        Ok(())
    }

    pub fn mark_launched(&mut self, id: &str) -> Result<String, String> {
        self.sync_from_disk();

        if !is_valid_profile_id(id) {
            return Err(format!("Invalid profile id '{id}'"));
        }
        if let Some(entry) = self.catalog.profiles.iter_mut().find(|entry| entry.id == id) {
            entry.last_used_ms = now_ms();
            self.persist();
        }
        Ok(id.to_owned())
    }

    fn catalog_path(&self) -> PathBuf {
        self.config_profiles_dir.join(CATALOG_FILE_NAME)
    }

    fn sync_from_disk(&mut self) {
        let mut catalog = fs::read_to_string(self.catalog_path())
            .ok()
            .and_then(|text| serde_json::from_str::<ProfilesCatalog>(&text).ok())
            .unwrap_or_default();
        catalog.version = ProfilesCatalog::CURRENT_VERSION;

        // Discover any profile folders created via CLI (--profile <name>) that aren't in profiles.json yet.
        let mut discovered = false;
        if let Ok(entries) = fs::read_dir(&self.config_profiles_dir) {
            for entry in entries.flatten() {
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                if !file_type.is_dir() {
                    continue;
                }
                let name = entry.file_name();
                let Some(id) = name.to_str() else {
                    continue;
                };
                if !is_valid_profile_id(id) {
                    continue;
                }
                if !catalog.profiles.iter().any(|p| p.id == id) {
                    let color = default_color_for_index(catalog.profiles.len());
                    catalog.profiles.push(ProfileEntry {
                        id: id.to_owned(),
                        display_name: default_display_name(id),
                        color,
                        last_used_ms: 0,
                    });
                    discovered = true;
                }
            }
        }

        self.catalog = catalog;
        if discovered {
            self.persist();
        }
    }

    fn touch_current_profile(&mut self) {
        if self.is_temporary || !is_valid_profile_id(&self.current_id) {
            return;
        }
        let ts = now_ms();
        if let Some(entry) = self
            .catalog
            .profiles
            .iter_mut()
            .find(|entry| entry.id == self.current_id)
        {
            entry.last_used_ms = ts;
        } else {
            let color = default_color_for_index(self.catalog.profiles.len());
            self.catalog.profiles.push(ProfileEntry {
                id: self.current_id.clone(),
                display_name: default_display_name(&self.current_id),
                color,
                last_used_ms: ts,
            });
        }
        self.persist();
    }

    fn persist(&self) {
        if let Err(error) = fs::create_dir_all(&self.config_profiles_dir) {
            eprintln!(
                "Profiles: failed to create {}: {error}",
                self.config_profiles_dir.display()
            );
            return;
        }

        let Ok(serialized) = serde_json::to_string_pretty(&self.catalog) else {
            eprintln!("Profiles: failed to serialize profiles catalog");
            return;
        };

        let path = self.catalog_path();
        let temp_path = path.with_extension("json.tmp");
        if let Err(error) = fs::write(&temp_path, serialized) {
            eprintln!("Profiles: failed to write {}: {error}", temp_path.display());
            return;
        }

        if let Err(error) = fs::rename(&temp_path, &path) {
            eprintln!("Profiles: failed to replace {}: {error}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(1);

    fn temp_roots(label: &str) -> (PathBuf, PathBuf) {
        let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!("ladybird-profiles-test-{label}-{seq}-{}", now_ms()));
        let config = root.join("config");
        let data = root.join("data");
        fs::create_dir_all(&config).expect("create config dir");
        fs::create_dir_all(&data).expect("create data dir");
        (config, data)
    }

    #[test]
    fn discovers_existing_folders_and_creates_unique_slugs() {
        let (config, data) = temp_roots("discover");
        fs::create_dir_all(config.join("developer")).expect("create developer dir");

        let mut store = ProfilesStore::open(&config, &data, "developer", false);
        assert_eq!(store.view().profiles.len(), 1);
        assert!(store.view().profiles[0].is_current);

        let work1 = store.create_profile("Work Profile", Some("#2563eb")).expect("create work1");
        assert_eq!(work1.id, "work-profile");
        assert_eq!(work1.display_name, "Work Profile");

        let work2 = store.create_profile("Work Profile", None).expect("create work2");
        assert_eq!(work2.id, "work-profile-2");

        let _ = fs::remove_dir_all(config.parent().expect("parent"));
    }

    #[test]
    fn prevents_deleting_active_profile_and_deletes_inactive() {
        let (config, data) = temp_roots("delete");
        let mut store = ProfilesStore::open(&config, &data, "developer", false);
        let work = store.create_profile("Work", None).expect("create work");
        fs::create_dir_all(data.join(&work.id)).expect("create work data dir");

        assert!(store.delete_profile("developer").is_err());
        assert!(store.delete_profile(&work.id).is_ok());
        assert!(!config.join(&work.id).exists());
        assert!(!data.join(&work.id).exists());

        let _ = fs::remove_dir_all(config.parent().expect("parent"));
    }
}
