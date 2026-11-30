//! Skill crate `pirate-voice`: the skill's spec (`spec/`, an unmodified
//! Agent Skill) embedded byte for byte. It has no giggle skill, so agents
//! get it as a spec skill.

use giggle_harness::{EmbeddedFile, EmbeddedSkill, StaticSkill};

static SPEC: EmbeddedSkill = EmbeddedSkill {
    dir: "pirate-voice",
    files: &[EmbeddedFile {
        path: "SKILL.md",
        bytes: include_bytes!("../spec/SKILL.md"),
    }],
};

/// The skill, as the compiler includes it.
pub fn skill() -> StaticSkill {
    StaticSkill::spec(&SPEC)
}

#[cfg(test)]
mod tests {
    use super::*;
    use giggle_harness::SkillCatalog;
    use std::path::Path;

    #[test]
    fn spec_is_a_valid_skill() {
        let catalog = SkillCatalog::from_static(vec![skill()]).unwrap();
        assert_eq!(catalog.names(), ["pirate-voice"]);
    }

    #[test]
    fn every_spec_file_is_embedded() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("spec");
        let mut on_disk = Vec::new();
        let mut stack = vec![dir.clone()];
        while let Some(current) = stack.pop() {
            for entry in std::fs::read_dir(current).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    let relative = path.strip_prefix(&dir).unwrap().to_string_lossy();
                    on_disk.push(relative.replace('\\', "/"));
                }
            }
        }
        on_disk.sort();
        let mut embedded: Vec<&str> = SPEC.files.iter().map(|f| f.path).collect();
        embedded.sort();
        assert_eq!(on_disk, embedded, "list every file under spec/ in SPEC");
    }
}
