//! giggle-harness: the harness (layer 3 in docs/design). So far it covers
//! **static skills**: skills compiled into the giggleagent.
//!
//! - [`SkillCatalog`] reads each embedded skill's `SKILL.md` frontmatter and
//!   renders the `<available_skills>` block for the system prompt.
//! - [`SkillTool`] is the `skill` activation tool. For a spec skill it
//!   returns the `SKILL.md` body (without frontmatter); for a skill with a
//!   [`GiggleSkill`] compiled in, it runs the giggle skill instead.
//! - [`Harness`] assembles the system prompt and the tool list.
//! - [`Plugin`]s (operator middleware) are composed by a [`PluginChain`]
//!   into the agent core's hooks; [`AgentDefinition::run`] runs the loop
//!   with them and delivers every event to them.
//!
//! Sessions, compaction and structured logging are not built yet (see
//! docs/status.md).

pub mod plugin;
pub mod skill;

pub use giggle_core::{
    AfterToolCallResult, AgentEvent, AgentToolResult, BeforeToolCallResult, BoxFuture,
    PrepareRequestContext, ToolCallContext,
};
pub use giggle_embed::{EmbeddedFile, EmbeddedSkill};
pub use plugin::{Plugin, PluginChain};

use futures_util::StreamExt;
use giggle_core::{AgentContext, AgentEventStream, AgentHooks, AgentTool, agent_loop};
use giggle_inference::Message;
use serde_json::{Map, Value, json};
use skill::{SkillError, SkillMd, check_dir, parse_skill_md};
use std::sync::Arc;

/// The activation tool's name.
pub const SKILL_TOOL: &str = "skill";

/// Shown before the catalog, so the model knows how to use it.
const SKILLS_PREAMBLE: &str = "You have skills for particular tasks. When a task matches a \
skill's description, call the `skill` tool with that skill's name, plus `input` when the skill \
works on something you have (such as a piece of text). It returns the skill's instructions to \
follow, or the skill's result.";

/// A giggle skill: a Rust implementation of a skill's spec, compiled in at
/// build time, which replaces the markdown at runtime (docs/design/skills.md).
///
/// A giggle skill crate exports
/// `pub fn giggle_skill(spec: &'static EmbeddedSkill) -> Arc<dyn GiggleSkill>`;
/// the compiler embeds the spec files unmodified and passes them in, so every
/// giggle skill carries its spec.
pub trait GiggleSkill: Send + Sync {
    /// Run the skill, in place of returning its `SKILL.md` body. `input` is
    /// the `skill` tool's optional `input` argument.
    fn activate(&self, input: Option<String>) -> BoxFuture<AgentToolResult>;
}

/// One static skill: its embedded spec, and the giggle skill compiled in for
/// it, if any.
#[derive(Clone)]
pub struct StaticSkill {
    pub spec: &'static EmbeddedSkill,
    pub giggle: Option<Arc<dyn GiggleSkill>>,
}

impl StaticSkill {
    /// A spec skill: activation returns the markdown.
    pub fn spec(spec: &'static EmbeddedSkill) -> Self {
        Self { spec, giggle: None }
    }

    /// A skill whose giggle skill replaces the markdown.
    pub fn giggle(spec: &'static EmbeddedSkill, giggle: Arc<dyn GiggleSkill>) -> Self {
        Self {
            spec,
            giggle: Some(giggle),
        }
    }
}

struct CatalogEntry {
    skill: SkillMd,
    giggle: Option<Arc<dyn GiggleSkill>>,
}

/// The static skills compiled into this giggleagent.
#[derive(Default)]
pub struct SkillCatalog {
    entries: Vec<CatalogEntry>,
}

impl SkillCatalog {
    /// Parse and validate every skill's embedded `SKILL.md`. The catalog
    /// entry comes from the spec whether or not a giggle skill is compiled in.
    pub fn from_static(skills: Vec<StaticSkill>) -> Result<Self, SkillError> {
        let mut entries: Vec<CatalogEntry> = Vec::new();
        for StaticSkill { spec, giggle } in skills {
            let text = spec
                .text("SKILL.md")
                .ok_or_else(|| SkillError(format!("skill `{}` has no UTF-8 SKILL.md", spec.dir)))?;
            let skill = parse_skill_md(text)
                .map_err(|e| SkillError(format!("skill `{}`: {e}", spec.dir)))?;
            check_dir(&skill, spec.dir)?;
            if entries.iter().any(|e| e.skill.name == skill.name) {
                return Err(SkillError(format!("duplicate skill name `{}`", skill.name)));
            }
            entries.push(CatalogEntry { skill, giggle });
        }
        Ok(Self { entries })
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn names(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.skill.name.as_str()).collect()
    }

    pub fn get(&self, name: &str) -> Option<&SkillMd> {
        self.entry(name).map(|e| &e.skill)
    }

    /// Whether `name` has a giggle skill compiled in.
    pub fn has_giggle(&self, name: &str) -> bool {
        self.entry(name).is_some_and(|e| e.giggle.is_some())
    }

    fn entry(&self, name: &str) -> Option<&CatalogEntry> {
        self.entries.iter().find(|e| e.skill.name == name)
    }

    /// The catalog block for the system prompt, in the Agent Skills
    /// integration format.
    pub fn catalog_prompt(&self) -> String {
        let mut out = String::from("<available_skills>\n");
        for entry in &self.entries {
            out.push_str(&format!(
                "<skill>\n<name>{}</name>\n<description>{}</description>\n</skill>\n",
                escape(&entry.skill.name),
                escape(entry.skill.description.trim())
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

/// The `skill` activation tool. A spec skill returns its embedded
/// `SKILL.md` body; a skill with a giggle skill runs it.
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
        "Use a skill by name. Returns the skill's instructions, or its result for skills that run \
         directly. Pass `input` when the skill works on something, such as a piece of text."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "enum": self.catalog.names(),
                    "description": "The name of the skill to use."
                },
                "input": {
                    "type": "string",
                    "description": "Input for the skill, when it works on something (e.g. the text to analyze)."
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
        let Some(name) = args.get("name").and_then(Value::as_str) else {
            return ready(AgentToolResult::error(
                "the `skill` tool needs a `name` argument",
            ));
        };
        let input = args
            .get("input")
            .and_then(Value::as_str)
            .map(str::to_string);
        match self.catalog.entry(name) {
            Some(CatalogEntry {
                giggle: Some(giggle),
                ..
            }) => giggle.activate(input),
            Some(entry) => ready(AgentToolResult::text(entry.skill.body.clone())),
            None => ready(AgentToolResult::error(format!(
                "unknown skill `{name}` (available: {})",
                self.catalog.names().join(", ")
            ))),
        }
    }
}

fn ready(result: AgentToolResult) -> BoxFuture<AgentToolResult> {
    Box::pin(async move { result })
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
    /// The manifest's plugins, in order.
    pub plugins: PluginChain,
}

impl AgentDefinition {
    /// Run the agent loop with this agent's plugins: their hooks go into the
    /// loop, and every event reaches them (in order) before the caller sees
    /// it. UX adapters run the agent through this, never `agent_loop`
    /// directly.
    pub fn run(&self, prompts: Vec<Message>, context: AgentContext) -> AgentEventStream {
        if self.plugins.is_empty() {
            return agent_loop(prompts, context, self.config.clone());
        }
        let mut config = self.config.clone();
        let hooks: Arc<dyn AgentHooks> = Arc::new(self.plugins.clone());
        config.hooks = Some(hooks);
        let plugins = self.plugins.clone();
        Box::pin(agent_loop(prompts, context, config).then(move |event| {
            let notified = plugins.notify(&event);
            async move {
                notified.await;
                event
            }
        }))
    }

    /// The system prompt for one run, given any client-supplied system text.
    /// With none, the harness's prompt is used unmodified.
    pub fn system_prompt_for(&self, client_system: &[String]) -> String {
        match self.client_system_prompt {
            ClientSystemPrompt::Append if client_system.is_empty() => self.system_prompt.clone(),
            // No prompt of its own (e.g. no instructions or skills): the
            // client's system text alone.
            ClientSystemPrompt::Append if self.system_prompt.trim().is_empty() => {
                client_system.join("\n\n")
            }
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
    pub fn new(instructions: &str, skills: Vec<StaticSkill>) -> Result<Self, SkillError> {
        let catalog = Arc::new(SkillCatalog::from_static(skills)?);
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
    use std::sync::atomic::{AtomicBool, Ordering};

    static SKILLS: &[EmbeddedSkill] = &[EmbeddedSkill {
        dir: "pirate-voice",
        files: &[EmbeddedFile {
            path: "SKILL.md",
            bytes: b"---\nname: pirate-voice\ndescription: Answer like a <pirate> & mean it.\n---\nSay arr.\n",
        }],
    }];

    #[test]
    fn no_skills_leaves_instructions_unmodified() {
        let harness = Harness::new("Be brief.\n", vec![]).unwrap();
        assert_eq!(harness.system_prompt(), "Be brief.\n");
        assert!(harness.tools().is_empty());
    }

    #[test]
    fn skills_add_the_catalog_and_the_tool() {
        let harness = Harness::new("Be brief.\n", vec![StaticSkill::spec(&SKILLS[0])]).unwrap();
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

    /// Echoes its input, and records that it ran.
    struct EchoGiggle {
        ran: Arc<AtomicBool>,
    }

    impl GiggleSkill for EchoGiggle {
        fn activate(&self, input: Option<String>) -> BoxFuture<AgentToolResult> {
            self.ran.store(true, Ordering::SeqCst);
            Box::pin(async move {
                AgentToolResult::text(format!("giggle got {}", input.unwrap_or_default()))
            })
        }
    }

    #[tokio::test]
    async fn a_giggle_skill_replaces_the_body() {
        let ran = Arc::new(AtomicBool::new(false));
        let skill = StaticSkill::giggle(&SKILLS[0], Arc::new(EchoGiggle { ran: ran.clone() }));
        let harness = Harness::new("x", vec![skill]).unwrap();
        // The catalog still comes from the spec.
        assert!(
            harness
                .system_prompt()
                .contains("<name>pirate-voice</name>")
        );
        assert!(harness.catalog().has_giggle("pirate-voice"));
        let tool = &harness.tools()[0];
        let mut args = Map::new();
        args.insert("name".into(), json!("pirate-voice"));
        args.insert("input".into(), json!("hello"));
        let result = tool.execute("c1".into(), args).await;
        assert!(ran.load(Ordering::SeqCst));
        assert_eq!(
            result.content,
            vec![Content::Text {
                text: "giggle got hello".into()
            }]
        );
    }

    #[tokio::test]
    async fn skill_tool_returns_the_body() {
        let harness = Harness::new("x", vec![StaticSkill::spec(&SKILLS[0])]).unwrap();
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
            plugins: PluginChain::default(),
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
    fn client_system_text_alone_when_agent_has_no_prompt() {
        let client = ["Use French.".to_string()];
        assert_eq!(definition("").system_prompt_for(&client), "Use French.");
        assert_eq!(definition("").system_prompt_for(&[]), "");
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
        assert!(Harness::new("x", vec![StaticSkill::spec(&BAD[0])]).is_err());
    }
}
