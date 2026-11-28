//! word-stats, giggle skill v1: the `word-stats` spec skill implemented in
//! Rust. The spec says to run `scripts/stats.sh` on the text; this computes
//! the same counts directly, so no script (and no shell) is needed.

use giggle_harness::{AgentToolResult, BoxFuture, EmbeddedSkill, GiggleSkill};
use std::sync::Arc;

/// The giggle skill entry point the compiler calls, with the skill's
/// embedded spec files.
pub fn giggle_skill(spec: &'static EmbeddedSkill) -> Arc<dyn GiggleSkill> {
    Arc::new(WordStats { _spec: spec })
}

struct WordStats {
    /// The spec this implements, embedded unmodified (unused at runtime).
    _spec: &'static EmbeddedSkill,
}

impl GiggleSkill for WordStats {
    fn activate(&self, input: Option<String>) -> BoxFuture<AgentToolResult> {
        let result = match input {
            Some(text) => AgentToolResult::text(stats(&text)),
            None => AgentToolResult::error("word-stats needs `input`: the text to count"),
        };
        Box::pin(async move { result })
    }
}

/// `words: N\nlines: N\nchars: N\n`, counted the way `wc -w`, `wc -l` and
/// `wc -m` count them (what `scripts/stats.sh` prints).
pub fn stats(text: &str) -> String {
    let words = text.split_whitespace().count();
    let lines = text.matches('\n').count();
    let chars = text.chars().count();
    format!("words: {words}\nlines: {lines}\nchars: {chars}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_like_the_script() {
        assert_eq!(
            stats("the quick brown fox"),
            "words: 4\nlines: 0\nchars: 19\n"
        );
        assert_eq!(
            stats("héllo  wörld\nsecond line\n"),
            "words: 4\nlines: 2\nchars: 25\n"
        );
        assert_eq!(stats(""), "words: 0\nlines: 0\nchars: 0\n");
    }

    #[tokio::test]
    async fn activation_without_input_is_an_error() {
        static SPEC: EmbeddedSkill = EmbeddedSkill {
            dir: "word-stats",
            files: &[],
        };
        assert!(giggle_skill(&SPEC).activate(None).await.is_error);
    }
}
