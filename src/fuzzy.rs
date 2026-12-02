//! Instant fuzzy multi-field search: every whitespace-separated term must match somewhere
//! (title / artist / album), either as a substring (best) or as an in-order subsequence (typo-friendly).

/// Pre-lowercased searchable fields of one item.
#[derive(Clone, Default)]
pub struct Fields {
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl Fields {
    pub fn new(title: &str, artist: &str, album: &str) -> Self {
        Self { title: title.to_lowercase(), artist: artist.to_lowercase(), album: album.to_lowercase() }
    }
}

pub struct Query {
    terms: Vec<Vec<char>>,
}

impl Query {
    pub fn new(q: &str) -> Self {
        Self { terms: q.to_lowercase().split_whitespace().map(|t| t.chars().collect()).collect() }
    }
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
}

fn is_boundary(prev: Option<char>) -> bool {
    prev.map(|c| !c.is_alphanumeric()).unwrap_or(true)
}

/// Score one term against one lowercased string (higher = better).
fn term_score(term: &[char], hay: &str) -> Option<i32> {
    if term.is_empty() {
        return Some(0);
    }
    let needle: String = term.iter().collect();
    if let Some(byte_pos) = hay.find(&needle) {
        let prev = hay[..byte_pos].chars().last();
        let mut s = 1000;
        if byte_pos == 0 {
            s += 400;
        } else if is_boundary(prev) {
            s += 200;
        }
        s -= (hay.chars().count() as i32 - term.len() as i32).min(200) / 4;
        return Some(s);
    }
    if term.len() < 3 {
        return None; // short terms: substring only, otherwise everything matches
    }
    // in-order subsequence
    let mut ti = 0;
    let mut score = 400;
    let mut last: Option<usize> = None;
    let mut prev: Option<char> = None;
    for (i, c) in hay.chars().enumerate() {
        if ti < term.len() && c == term[ti] {
            if let Some(l) = last {
                let gap = (i - l - 1) as i32;
                score -= gap.min(12) * 6;
                if gap == 0 {
                    score += 25;
                }
            } else {
                score -= (i as i32).min(30);
            }
            if is_boundary(prev) {
                score += 30;
            }
            last = Some(i);
            ti += 1;
        }
        prev = Some(c);
    }
    if ti == term.len() {
        Some(score.max(1))
    } else {
        None
    }
}

/// Total score, or None when some term matches nowhere.
pub fn score(q: &Query, f: &Fields) -> Option<i32> {
    let mut total = 0;
    for t in &q.terms {
        let best = [
            term_score(t, &f.title).map(|s| s * 3 / 2),
            term_score(t, &f.artist).map(|s| s * 6 / 5),
            term_score(t, &f.album),
        ]
        .into_iter()
        .flatten()
        .max()?;
        total += best;
    }
    Some(total)
}

/// Indices of `items` matching `q`, best first (stable for ties). Empty query = everything, in order.
pub fn search(q: &Query, items: &[Fields]) -> Vec<usize> {
    if q.is_empty() {
        return (0..items.len()).collect();
    }
    let mut hits: Vec<(i32, usize)> = items.iter().enumerate().filter_map(|(i, f)| score(q, f).map(|s| (s, i))).collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<Fields> {
        vec![
            Fields::new("Come Together", "The Beatles", "Abbey Road"),
            Fields::new("Neon Drive", "Kavinsky Lite", "Neon Drive"),
            Fields::new("Slow Tides", "Marin Hale", "Slow Tides"),
            Fields::new("Tides of Neon", "Pale Fern", "Verdant"),
        ]
    }

    #[test]
    fn multi_term_across_fields() {
        let r = search(&Query::new("kav neon"), &items());
        assert_eq!(r, vec![1]);
        let r = search(&Query::new("beatles road"), &items());
        assert_eq!(r, vec![0]);
    }

    #[test]
    fn fuzzy_subsequence_and_ranking() {
        // typo-ish / abbreviated query still finds it
        assert_eq!(search(&Query::new("cmtogthr"), &items()), vec![0]);
        // prefix beats mid-word match
        let r = search(&Query::new("neon"), &items());
        assert_eq!(r[0], 1);
        assert!(r.contains(&3));
        assert!(search(&Query::new("zzzz"), &items()).is_empty());
    }

    #[test]
    fn empty_query_returns_all_in_order() {
        assert_eq!(search(&Query::new("  "), &items()), vec![0, 1, 2, 3]);
    }
}
