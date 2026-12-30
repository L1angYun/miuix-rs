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

// Keep the three non-exact ranks only for the lifetime of an open search.
// Draining them into the visible list preserves their backing allocations.
#[derive(Default)]
pub(super) struct Filter {
    buckets: [Vec<Symbol>; 3],
}

impl Filter {
    pub(super) fn search_into(&mut self, query: &str, result: &mut Vec<Symbol>) {
        result.clear();
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        // Kotlin's ignoreCase compares single characters. These are the four
        // non-ASCII characters whose JVM upper-then-lower case matches ASCII.
        // Fold once per edit and keep the common ASCII path allocation-free.
        let mut folded = String::new();
        let query = if query.is_ascii() {
            query
        } else {
            let mut start = 0;
            for (index, c) in query.char_indices().filter(|(_, c)| !c.is_ascii()) {
                let replacement = match c {
                    '\u{0130}' | '\u{0131}' => 'i',
                    '\u{017f}' => 's',
                    '\u{212a}' => 'k',
                    _ => return,
                };
                // Reject an unsupported character before copying an ASCII
                // prefix, e.g. when a Chinese IME commits after Latin text.
                folded.push_str(&query[start..index]);
                folded.push(replacement);
                start = index + c.len_utf8();
            }
            folded.push_str(&query[start..]);
            folded.as_str()
        };
        // Search uses the generated source order, independent of the grid sections.
        for &symbol in Symbol::ALL {
            match rank(symbol.name(), query) {
                Some(0) => result.push(symbol),
                Some(i) => self.buckets[i - 1].push(symbol),
                None => {}
            }
        }
        result.reserve(self.buckets.iter().map(Vec::len).sum());
        for group in &mut self.buckets {
            result.append(group);
        }
    }
}

#[cfg(test)]
pub(super) fn search(query: &str) -> Vec<Symbol> {
    let mut result = Vec::new();
    Filter::default().search_into(query, &mut result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warmed_search_reuses_all_rank_buffers_and_drops_old_hits() {
        let mut filter = Filter::default();
        let mut result = Vec::new();
        let queries = [
            "S", "Se", "Search", "Search__", "", "中文", "Se中", "in", "WİFİ",
        ];
        let expected = queries.map(|query| {
            let folded = query.replace('İ', "i");
            let mut hits = Symbol::ALL.to_vec();
            hits.retain(|s| !folded.is_empty() && rank(s.name(), &folded).is_some());
            hits.sort_by_key(|s| rank(s.name(), &folded));
            filter.search_into(query, &mut result);
            assert_eq!(result, hits);
            hits
        });
        let buffer = |v: &Vec<Symbol>| (v.as_ptr(), v.capacity());
        let output = buffer(&result);
        let scratch = filter.buckets.each_ref().map(buffer);
        for (query, expected) in queries.into_iter().zip(expected) {
            filter.search_into(query, &mut result);
            assert_eq!(result, expected);
            assert_eq!(buffer(&result), output);
            assert_eq!(filter.buckets.each_ref().map(buffer), scratch);
            assert!(filter.buckets.iter().all(Vec::is_empty));
        }
    }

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
    fn search_uses_canonical_names_after_renames() {
        assert_eq!(search(" Whatsapp "), [Symbol::WhatsApp]);
        assert_eq!(search("WiFiAnomaly"), [Symbol::WifiAnomaly]);
        assert_eq!(search("Recent"), [Symbol::RecentTasks]);
        for query in ["Close1", "HomeScreen", "hard disk"] {
            assert!(search(query).is_empty());
        }
    }

    #[test]
    fn font_and_font_size_weight_keep_the_generated_catalog_order() {
        // GenerateSymbolIconsTask sorts canonical names before building AllVariableSymbols.
        assert!(
            Symbol::ALL
                .windows(2)
                .all(|pair| pair[0].name() < pair[1].name())
        );
        let both = [Symbol::Font, Symbol::FontSizeWeight];
        assert_eq!(search(" fOnT "), both);
        assert_eq!(search("fon"), both);
        assert_eq!(search("fontS"), [Symbol::FontSizeWeight]);
    }

    #[test]
    fn search_matches_kotlin_case_without_expanding_characters() {
        let wifi = search("wifi");
        assert!(wifi.contains(&Symbol::WifiAnomaly));
        assert_eq!(search("W\u{0130}F\u{0130}"), wifi);
        assert_eq!(search("w\u{0131}f\u{0131}"), wifi);
        assert_eq!(search("\u{017f}ettings"), search("settings"));
        assert_eq!(search("\u{212a}ey"), search("key"));
        assert!(search("\u{00df}").is_empty());
        assert!(search("\u{fb01}").is_empty());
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
