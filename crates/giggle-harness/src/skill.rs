//! Parsing and validating `SKILL.md` against the Agent Skills standard.
//! Shared by the compiler (build-time validation) and the harness (catalog).

use yaml_rust2::{Yaml, YamlLoader};

/// The parts of a `SKILL.md` the harness uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillMd {
    pub name: String,
    pub description: String,
    /// Everything after the frontmatter: what activation loads.
    pub body: String,
}

/// Why a `SKILL.md` is invalid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillError(pub String);

impl std::fmt::Display for SkillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SkillError {}

fn err<T>(message: impl Into<String>) -> Result<T, SkillError> {
    Err(SkillError(message.into()))
}

/// Split and parse a `SKILL.md`: `---` YAML frontmatter, then the body.
pub fn parse_skill_md(text: &str) -> Result<SkillMd, SkillError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return err("SKILL.md must start with `---` YAML frontmatter");
    };
    let mut frontmatter_end = None;
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\n', '\r']) == "---" {
            frontmatter_end = Some((offset, offset + line.len()));
            break;
        }
        offset += line.len();
    }
    let Some((yaml_end, body_start)) = frontmatter_end else {
        return err("SKILL.md frontmatter has no closing `---`");
    };
    let yaml = &rest[..yaml_end];
    let body = rest[body_start..]
        .trim_start_matches(['\n', '\r'])
        .to_string();

    let docs = YamlLoader::load_from_str(yaml)
        .map_err(|e| SkillError(format!("invalid frontmatter YAML: {e}")))?;
    let Some(doc) = docs.first() else {
        return err("SKILL.md frontmatter is empty");
    };
    if !matches!(doc, Yaml::Hash(_)) {
        return err("SKILL.md frontmatter must be a mapping");
    }
    let field = |key: &str| doc[key].as_str().map(str::to_string);
    let Some(name) = field("name") else {
        return err("frontmatter is missing `name`");
    };
    let Some(description) = field("description") else {
        return err("frontmatter is missing `description`");
    };
    validate_name(&name)?;
    let description_len = description.trim().chars().count();
    if description_len == 0 || description.chars().count() > 1024 {
        return err("`description` must be 1-1024 characters");
    }
    Ok(SkillMd {
        name,
        description,
        body,
    })
}

/// Agent Skills `name`: 1-64 lowercase letters, digits and single hyphens,
/// not starting or ending with a hyphen.
pub fn validate_name(name: &str) -> Result<(), SkillError> {
    let valid_chars = name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if name.is_empty()
        || name.len() > 64
        || !valid_chars
        || name.starts_with('-')
        || name.ends_with('-')
        || name.contains("--")
    {
        return err(format!(
            "invalid skill name `{name}`: use 1-64 lowercase letters, digits and single hyphens"
        ));
    }
    Ok(())
}

/// The standard requires `name` to match the skill's directory.
pub fn check_dir(skill: &SkillMd, dir: &str) -> Result<(), SkillError> {
    if skill.name != dir {
        return err(format!(
            "skill name `{}` does not match its directory `{dir}`",
            skill.name
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter_and_body() {
        let skill = parse_skill_md(
            "---\nname: pirate-voice\ndescription: Talk like a pirate.\n---\n\n# Body\nArr.\n",
        )
        .unwrap();
        assert_eq!(skill.name, "pirate-voice");
        assert_eq!(skill.description, "Talk like a pirate.");
        assert_eq!(skill.body, "# Body\nArr.\n");
    }

    #[test]
    fn supports_block_scalars_and_extra_fields() {
        let text = "---\nname: demo\ndescription: >\n  Folded\n  text.\nlicense: MIT\nmetadata:\n  author: me\n---\nbody";
        let skill = parse_skill_md(text).unwrap();
        assert_eq!(skill.description, "Folded text.\n");
        assert_eq!(skill.body, "body");
    }

    #[test]
    fn rejects_invalid_skills() {
        let cases = [
            ("no frontmatter", "# hi"),
            ("unclosed", "---\nname: a\n"),
            ("missing name", "---\ndescription: d\n---\n"),
            ("missing description", "---\nname: a\n---\n"),
            ("bad name", "---\nname: Bad_Name\ndescription: d\n---\n"),
            ("double hyphen", "---\nname: a--b\ndescription: d\n---\n"),
            (
                "empty description",
                "---\nname: a\ndescription: \"  \"\n---\n",
            ),
        ];
        for (label, text) in cases {
            assert!(parse_skill_md(text).is_err(), "{label} should fail");
        }
    }

    #[test]
    fn name_must_match_directory() {
        let skill = parse_skill_md("---\nname: a\ndescription: d\n---\n").unwrap();
        assert!(check_dir(&skill, "a").is_ok());
        assert!(check_dir(&skill, "b").is_err());
    }
}
