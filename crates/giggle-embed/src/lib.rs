//! giggle-embed: the embed library from docs/design/skills.md.
//!
//! It only *holds* files: a skill directory's spec files, embedded byte for
//! byte with `include_bytes!` by code the compiler generates. It never
//! parses, renders or rewrites anything; the harness does the parsing.

/// One embedded file, at its path relative to the skill directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmbeddedFile {
    /// Relative path with `/` separators, e.g. `SKILL.md`.
    pub path: &'static str,
    pub bytes: &'static [u8],
}

/// A static skill: its directory name and its spec files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmbeddedSkill {
    /// The skill directory's name (the Agent Skills `name` must match it).
    pub dir: &'static str,
    pub files: &'static [EmbeddedFile],
}

impl EmbeddedSkill {
    pub fn file(&self, path: &str) -> Option<&'static EmbeddedFile> {
        self.files.iter().find(|f| f.path == path)
    }

    /// A file's contents as UTF-8 text, if it exists and is valid UTF-8.
    pub fn text(&self, path: &str) -> Option<&'static str> {
        std::str::from_utf8(self.file(path)?.bytes).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static SKILL: EmbeddedSkill = EmbeddedSkill {
        dir: "demo",
        files: &[EmbeddedFile {
            path: "SKILL.md",
            bytes: b"---\nname: demo\n---\nbody\n",
        }],
    };

    #[test]
    fn lookup_returns_raw_bytes() {
        assert_eq!(SKILL.text("SKILL.md"), Some("---\nname: demo\n---\nbody\n"));
        assert!(SKILL.file("missing.md").is_none());
    }
}
