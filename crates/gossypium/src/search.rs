use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Term -> document ID -> weight. Title matches count more than body matches.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SearchIndex(pub(crate) BTreeMap<String, BTreeMap<String, u32>>);

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

impl SearchIndex {
    /// Index a document once, after all profile filtering and expansion.
    pub fn insert(&mut self, id: &str, title: &str, body: &str) {
        for (text, weight) in [(title, 8), (body, 1)] {
            for word in words(text) {
                let score = self
                    .0
                    .entry(word)
                    .or_default()
                    .entry(id.to_owned())
                    .or_default();
                *score = score.saturating_add(weight);
            }
        }
    }

    /// Case-insensitive intersection of term prefixes, best score first.
    pub fn query(&self, query: &str) -> Vec<&str> {
        let terms: BTreeSet<_> = words(query).collect();
        let mut results = BTreeMap::<&str, u64>::new();
        for (i, term) in terms.iter().enumerate() {
            let mut matches = BTreeMap::<&str, u64>::new();
            for (_, entries) in self
                .0
                .range(term.clone()..)
                .take_while(|(key, _)| key.starts_with(term))
            {
                for (id, score) in entries {
                    *matches.entry(id).or_default() += u64::from(*score);
                }
            }
            if i == 0 {
                results = matches;
            } else {
                results.retain(|id, total| {
                    if let Some(weight) = matches.get(id) {
                        *total += weight;
                        true
                    } else {
                        false
                    }
                });
            }
            if results.is_empty() {
                break;
            }
        }
        let mut ranked: Vec<_> = results.into_iter().collect();
        ranked.sort_unstable_by_key(|&(id, score)| (std::cmp::Reverse(score), id));
        ranked.into_iter().map(|(id, _)| id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intersect_and_rank_unicode_prefixes() {
        let mut index = SearchIndex::default();
        index.insert("b", "Anvil", "Épée at the forge");
        index.insert("a", "Épée", "Forged steel");
        assert_eq!(index.query("ÉP for"), ["a", "b"]);
        assert_eq!(index.query("steel Épée"), ["a"]);
        assert!(index.query("   ").is_empty());
    }
}
