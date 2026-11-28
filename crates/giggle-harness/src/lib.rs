//! giggle-harness: the harness (layer 3 in docs/design). So far it covers
//! **static skills** only: skills compiled into the giggleagent.
//!
//! - [`SkillCatalog`] reads each embedded skill's `SKILL.md` frontmatter and
//!   renders the `<available_skills>` block for the system prompt.
//! - [`SkillTool`] is the `skill` activation tool: the model calls it with a
//!   skill's name and gets the `SKILL.md` body (without frontmatter) back.
//! - [`Harness`] assembles the system prompt and the tool list.
//!
//! Sessions, lifecycle hooks, compaction, logging and plugins are not built
//! yet (see docs/status.md).

pub mod skill;

use giggle_core::{AgentTool, AgentToolResult, BoxFuture};
use giggle_embed::EmbeddedSkill;
use serde_json::{Map, Value, json};
use skill::{SkillError, SkillMd, check_dir, parse_skill_md};
use std::sync::Arc;

/// The activation tool's name.
pub const SKILL_TOOL: &str = "skill";

/// Shown before the catalog, so the model knows how to use it.
const SKILLS_PREAMBLE: &str = "You have skills: specialized instructions for particular tasks. \
When a task matches a skill's description, call the `skill` tool with that skill's name to load \
its full instructions, then follow them.";

/// The static skills compiled into this giggleagent.
#[derive(Clone, Debug, Default)]
pub struct SkillCatalog {
    skills: Vec<SkillMd>,
}

impl SkillCatalog {
    /// Parse and validate every embedded skill.
    pub fn from_embedded(skills: &[EmbeddedSkill]) -> Result<Self, SkillError> {
        let mut parsed: Vec<SkillMd> = Vec::new();
        for embedded in skills {
            let text = embedded.text("SKILL.md").ok_or_else(|| {
                SkillError(format!("skill `{}` has no UTF-8 SKILL.md", embedded.dir))
            })?;
            let skill = parse_skill_md(text)
                .map_err(|e| SkillError(format!("skill `{}`: {e}", embedded.dir)))?;
            check_dir(&skill, embedded.dir)?;
            if parsed.iter().any(|s| s.name == skill.name) {
                return Err(SkillError(format!("duplicate skill name `{}`", skill.name)));
            }
            parsed.push(skill);
        }
        Ok(Self { skills: parsed })
    }

    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }

    pub fn names(&self) -> Vec<&str> {
        self.skills.iter().map(|s| s.name.as_str()).collect()
    }

    pub fn get(&self, name: &str) -> Option<&SkillMd> {
        self.skills.iter().find(|s| s.name == name)
    }

    /// The catalog block for the system prompt, in the Agent Skills
    /// integration format.
    pub fn catalog_prompt(&self) -> String {
        let mut out = String::from("<available_skills>\n");
        for skill in &self.skills {
            out.push_str(&format!(
                "<skill>\n<name>{}</name>\n<description>{}</description>\n</skill>\n",
                escape(&skill.name),
                escape(skill.description.trim())
            ));
        }
        out.push_str("</available_skills>");
        out
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The `skill` activation tool. For a static spec skill, activation returns
/// the embedded `SKILL.md` body.
pub struct SkillTool {
    catalog: Arc<SkillCatalog>,
}

impl SkillTool {
    pub fn new(catalog: Arc<SkillCatalog>) -> Self {
        Self { catalog }
    }
}

impl AgentTool for SkillTool {
    fn name(&self) -> &str {
        SKILL_TOOL
    }

    fn description(&self) -> &str {
        "Load a skill's full instructions by name. Use it when a task matches one of the available skills."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "enum": self.catalog.names(),
                    "description": "The name of the skill to load."
                }
            },
            "required": ["name"],
            "additionalProperties": false
        })
    }

    fn execute(
        &self,
        _tool_call_id: String,
        args: Map<String, Value>,
    ) -> BoxFuture<AgentToolResult> {
        let result = match args.get("name").and_then(Value::as_str) {
            None => AgentToolResult::error("the `skill` tool needs a `name` argument"),
            Some(name) => match self.catalog.get(name) {
                Some(skill) => AgentToolResult::text(skill.body.clone()),
                None => AgentToolResult::error(format!(
                    "unknown skill `{name}` (available: {})",
                    self.catalog.names().join(", ")
                )),
            },
        };
        Box::pin(async move { result })
    }
}

/// How a client's own system text (OpenAI `system`/`developer` messages,
/// say) combines with the agent's system prompt. Only `Append` exists so
/// far; the manifest also names `replace` and `ignore`, which the compiler
/// rejects until they're built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClientSystemPrompt {
    /// The agent's system prompt, a blank line, then the client's text.
    Append,
}

/// Everything a UX adapter needs to run one giggleagent. Built by the
/// generated `main` from the [`Harness`] and the runtime configuration.
#[derive(Clone)]
pub struct AgentDefinition {
    /// The giggleagent's name (e.g. listed by `/v1/models`).
    pub name: String,
    /// The harness's system prompt (instructions plus skill catalog).
    pub system_prompt: String,
    pub client_system_prompt: ClientSystemPrompt,
    pub config: giggle_core::AgentLoopConfig,
}

impl AgentDefinition {
    /// The system prompt for one run, given any client-supplied system text.
    /// With none, the harness's prompt is used unmodified.
    pub fn system_prompt_for(&self, client_system: &[String]) -> String {
        match self.client_system_prompt {
            ClientSystemPrompt::Append if client_system.is_empty() => self.system_prompt.clone(),
            ClientSystemPrompt::Append => format!(
                "{}\n\n{}",
                self.system_prompt.trim_end(),
                client_system.join("\n\n")
            ),
        }
    }
}

/// The harness for one giggleagent: its system prompt and tools.
pub struct Harness {
    system_prompt: String,
    catalog: Arc<SkillCatalog>,
}

impl Harness {
    /// Build from the agent's instructions and its static skills. With no
    /// skills, the instructions are the system prompt, unmodified.
    pub fn new(instructions: &str, skills: &[EmbeddedSkill]) -> Result<Self, SkillError> {
        let catalog = Arc::new(SkillCatalog::from_embedded(skills)?);
        let system_prompt = if catalog.is_empty() {
            instructions.to_string()
        } else {
            format!(
                "{}\n\n{SKILLS_PREAMBLE}\n\n{}",
                instructions.trim_end(),
                catalog.catalog_prompt()
            )
        };
        Ok(Self {
            system_prompt,
            catalog,
        })
    }

    pub fn system_prompt(&self) -> &str {
        &self.system_prompt
    }

    pub fn catalog(&self) -> &SkillCatalog {
        &self.catalog
    }

    /// The tools to give the agent core: `skill` when there are skills.
    pub fn tools(&self) -> Vec<Arc<dyn AgentTool>> {
        if self.catalog.is_empty() {
            Vec::new()
        } else {
            vec![Arc::new(SkillTool::new(self.catalog.clone()))]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giggle_embed::EmbeddedFile;
    use giggle_inference::Content;

    static SKILLS: &[EmbeddedSkill] = &[EmbeddedSkill {
        dir: "pirate-voice",
        files: &[EmbeddedFile {
            path: "SKILL.md",
            bytes: b"---\nname: pirate-voice\ndescription: Answer like a <pirate> & mean it.\n---\nSay arr.\n",
        }],
    }];

    #[test]
    fn no_skills_leaves_instructions_unmodified() {
        let harness = Harness::new("Be brief.\n", &[]).unwrap();
        assert_eq!(harness.system_prompt(), "Be brief.\n");
        assert!(harness.tools().is_empty());
    }

    #[test]
    fn skills_add_the_catalog_and_the_tool() {
        let harness = Harness::new("Be brief.\n", SKILLS).unwrap();
        let prompt = harness.system_prompt();
        assert!(prompt.starts_with("Be brief.\n\nYou have skills"));
        assert!(prompt.ends_with(
            "<available_skills>\n<skill>\n<name>pirate-voice</name>\n\
             <description>Answer like a &lt;pirate&gt; &amp; mean it.</description>\n\
             </skill>\n</available_skills>"
        ));
        let tools = harness.tools();
        assert_eq!(tools[0].name(), "skill");
        assert_eq!(
            tools[0].parameters()["properties"]["name"]["enum"],
            json!(["pirate-voice"])
        );
    }

    #[tokio::test]
    async fn skill_tool_returns_the_body() {
        let harness = Harness::new("x", SKILLS).unwrap();
        let tool = &harness.tools()[0];
        let mut args = Map::new();
        args.insert("name".into(), json!("pirate-voice"));
        let result = tool.execute("c1".into(), args).await;
        assert_eq!(
            result.content,
            vec![Content::Text {
                text: "Say arr.\n".into()
            }]
        );
        let mut args = Map::new();
        args.insert("name".into(), json!("nope"));
        assert!(tool.execute("c2".into(), args).await.is_error);
    }

    fn definition(system_prompt: &str) -> AgentDefinition {
        AgentDefinition {
            name: "a".into(),
            system_prompt: system_prompt.into(),
            client_system_prompt: ClientSystemPrompt::Append,
            config: giggle_core::AgentLoopConfig::new(
                Arc::new(giggle_inference::openai_completions::OpenAiCompletions::new()),
                giggle_inference::Model {
                    id: "m".into(),
                    name: "m".into(),
                    api: "openai-completions".into(),
                    provider: "p".into(),
                    base_url: String::new(),
                    context_window: None,
                    max_tokens: None,
                },
                giggle_inference::StreamOptions::default(),
            ),
        }
    }

    #[test]
    fn system_prompt_alone_is_unmodified() {
        assert_eq!(
            definition("Be brief.\n").system_prompt_for(&[]),
            "Be brief.\n"
        );
    }

    #[test]
    fn client_system_text_is_appended() {
        let client = ["Use French.".to_string(), "No emoji.".to_string()];
        assert_eq!(
            definition("Be brief.\n").system_prompt_for(&client),
            "Be brief.\n\nUse French.\n\nNo emoji."
        );
    }

    #[test]
    fn mismatched_directory_is_rejected() {
        static BAD: &[EmbeddedSkill] = &[EmbeddedSkill {
            dir: "other",
            files: &[EmbeddedFile {
                path: "SKILL.md",
                bytes: b"---\nname: pirate-voice\ndescription: d\n---\n",
            }],
        }];
        assert!(Harness::new("x", BAD).is_err());
    }
}
