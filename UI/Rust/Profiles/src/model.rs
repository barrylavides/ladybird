/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PROFILE_COLORS: [&str; 8] = [
    "#6366f1", // indigo
    "#2563eb", // blue
    "#0d9488", // teal
    "#16a34a", // green
    "#d97706", // amber
    "#ea580c", // orange
    "#dc2626", // red
    "#db2777", // pink
];

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
}

pub fn default_color_for_index(index: usize) -> String {
    PROFILE_COLORS[index % PROFILE_COLORS.len()].to_owned()
}

pub fn is_valid_profile_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-')
}

pub fn slugify_profile_name(name: &str) -> String {
    let mut slug = String::new();
    let mut last_was_dash = false;

    for ch in name.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() || lower == '_' {
            slug.push(lower);
            last_was_dash = false;
        } else if (lower.is_whitespace() || lower == '-') && !slug.is_empty() && !last_was_dash {
            slug.push('-');
            last_was_dash = true;
        }
    }

    while slug.ends_with('-') {
        slug.pop();
    }

    if slug.is_empty() {
        "profile".to_owned()
    } else {
        slug
    }
}

pub fn default_display_name(id: &str) -> String {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return "Profile".to_owned();
    };
    let mut result = first.to_uppercase().to_string();
    for ch in chars {
        if ch == '-' || ch == '_' {
            result.push(' ');
        } else {
            result.push(ch);
        }
    }
    result
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileEntry {
    pub id: String,
    pub display_name: String,
    pub color: String,
    #[serde(default)]
    pub last_used_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfilesCatalog {
    pub version: u32,
    pub profiles: Vec<ProfileEntry>,
}

impl ProfilesCatalog {
    pub const CURRENT_VERSION: u32 = 1;

    pub fn new() -> Self {
        Self {
            version: Self::CURRENT_VERSION,
            profiles: Vec::new(),
        }
    }
}

impl Default for ProfilesCatalog {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfileViewItem {
    pub id: String,
    pub display_name: String,
    pub color: String,
    pub is_current: bool,
    pub last_used_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProfilesView {
    pub current_id: String,
    pub is_temporary: bool,
    pub colors: Vec<String>,
    pub profiles: Vec<ProfileViewItem>,
}
