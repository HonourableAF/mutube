//! YouTube quality-of-life: keep-offline, download progress, cache management.

use super::*;

impl App {
    pub(super) fn is_kept(&self, id: &str) -> bool {
        self.cfg.kept.iter().any(|k| k == id)
    }

}
