// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconPage.kt, filterIconIndices and isWordBoundaryMatch.

use miuix::Symbol;

pub(super) struct Section {
    pub label: String,
    pub range: std::ops::Range<usize>,
}

// The generated catalog never changes. Keep the section boundaries alongside
// the sorted symbols, independent of the number of columns or scroll offset.
pub(super) fn grid() -> (Vec<Symbol>, Vec<Section>) {
    let mut icons = Symbol::ALL.to_vec();
    icons.sort_by_key(|&s| (super::icon_initial(s), s.name()));
    let mut start = 0;
    let sections = icons
        .chunk_by(|a, b| super::icon_initial(*a) == super::icon_initial(*b))
        .map(|group| {
            let label = super::icon_initial(group[0]).to_string();
            let range = start..start + group.len();
            start = range.end;
            Section { label, range }
        })
        .collect();
    (icons, sections)
}

// Names are ASCII identifiers. Inspect every occurrence (including overlaps)
// because a later one may be at the beginning of a word.
fn rank(name: &str, query: &str) -> Option<usize> {
    let bytes = name.as_bytes();
    let mut substring = None;
    for (i, part) in bytes.windows(query.len()).enumerate() {
        if !part.eq_ignore_ascii_case(query.as_bytes()) {
            continue;
        }
        if i == 0 {
            return Some(usize::from(name.len() != query.len()));
        }
        if bytes[i].is_ascii_uppercase() || !bytes[i - 1].is_ascii_alphanumeric() {
            return Some(2);
        }
        substring = Some(3);
    }
    substring
}

pub(super) fn search(query: &str) -> Vec<Symbol> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    // Search uses the generated source order, independent of the grid sections.
    let mut buckets = [const { Vec::new() }; 4];
    for &symbol in Symbol::ALL {
        if let Some(i) = rank(symbol.name(), query) {
            buckets[i].push(symbol);
        }
    }
    // Like filterIconIndices, keep a single matching bucket as-is. If
    // several ranks matched, grow the first buffer once in source order.
    let total: usize = buckets.iter().map(Vec::len).sum();
    let mut groups = buckets.into_iter().filter(|group| !group.is_empty());
    let Some(mut result) = groups.next() else {
        return Vec::new();
    };
    result.reserve_exact(total - result.len());
    for group in groups {
        result.extend(group);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_prioritizes_exact_prefix_and_later_word_boundaries() {
        assert_eq!(rank("Search", "SEarCH"), Some(0));
        assert_eq!(rank("SearchZoom", "search"), Some(1));
        assert_eq!(rank("ResearchSearch", "search"), Some(2));
        assert_eq!(rank("Quick_search", "search"), Some(2));
        assert_eq!(rank("Research", "search"), Some(3));
        assert_eq!(rank("ReSearch", "ear"), Some(3));
        assert_eq!(rank("AaAa", "aa"), Some(1));
        assert_eq!(rank("baAa", "aa"), Some(2));
        assert_eq!(rank("Settings", "search"), None);
    }

    #[test]
    fn blank_search_is_empty_and_each_bucket_preserves_source_order() {
        assert!(search(" \t ").is_empty());
        assert!(search("🔎").is_empty());
        assert_eq!(search("  sEarcH  ").first(), Some(&Symbol::Search));
        assert!(Symbol::ALL.iter().all(|s| s.name().is_ascii()));
        let query = "in";
        let mut expected = Symbol::ALL.to_vec();
        expected.retain(|s| s.name().to_ascii_lowercase().contains(query));
        expected.sort_by_key(|s| rank(s.name(), query));
        assert_eq!(search(query), expected);
    }
}
