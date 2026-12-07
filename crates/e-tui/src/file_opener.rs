//! Shared file-opener configuration and declarative argv templates.

use std::{collections::BTreeMap, sync::Arc};

use serde::{Deserialize, Serialize};
use toml::Value;

#[derive(Debug, Copy, Clone, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Editor {
    Nvim,
    Vim,
    Emacs,
    Helix,
    Nano,
}

impl Editor {
    pub const ALL: [Self; 5] = [Self::Nvim, Self::Vim, Self::Emacs, Self::Helix, Self::Nano];

    pub fn id(self) -> &'static str {
        match self {
            Self::Nvim => "nvim",
            Self::Vim => "vim",
            Self::Emacs => "emacs",
            Self::Helix => "helix",
            Self::Nano => "nano",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nvim => "Neovim",
            Self::Vim => "Vim",
            Self::Emacs => "Emacs",
            Self::Helix => "Helix (experimental reuse)",
            Self::Nano => "Nano (experimental reuse)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileOpenerConfig {
    raw: Arc<Value>,
    validated: Arc<Result<Routes, String>>,
}

impl FileOpenerConfig {
    pub fn routes(&self) -> Result<&Routes, &str> {
        self.validated.as_ref().as_ref().map_err(String::as_str)
    }
}

impl<'de> Deserialize<'de> for FileOpenerConfig {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Value::deserialize(deserializer)?;
        let validated =
            Routes::compile(raw.clone()).map_err(|error| format!("file_opener: {error}"));
        Ok(Self {
            raw: Arc::new(raw),
            validated: Arc::new(validated),
        })
    }
}

impl Serialize for FileOpenerConfig {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.raw.serialize(serializer)
    }
}

pub(crate) fn merge(base: &mut Value, user: Value) {
    if let (Value::Table(base), Value::Table(user)) = (&mut *base, &user) {
        for (key, value) in user {
            if let Some(current) = base.get_mut(key) {
                merge(current, value.clone());
            } else {
                base.insert(key.clone(), value.clone());
            }
        }
    } else {
        *base = user;
    }
}

#[derive(Debug)]
pub struct Routes {
    pub enabled: bool,
    pub prewarm: bool,
    pub preferred_editor: Option<Editor>,
    pub default: String,
    pub handlers: BTreeMap<String, Handler>,
    rules: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    enabled: bool,
    prewarm: bool,
    preferred_editor: Option<Editor>,
    default: String,
    handlers: BTreeMap<String, Value>,
    rules: Vec<RuleSource>,
    pane: Value,
    execution: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleSource {
    handler: String,
    #[serde(default)]
    filenames: Vec<String>,
    #[serde(default)]
    extensions: Vec<String>,
    #[serde(default)]
    patterns: Vec<String>,
}

#[derive(Debug)]
struct Rule {
    fields: RuleSource,
    globs: Vec<glob::Pattern>,
}

#[derive(Debug, Clone)]
pub enum Handler {
    System,
    Disabled(String),
    External(Template),
    Pane(Box<PaneHandler>),
}

#[derive(Debug, Clone)]
pub struct PaneHandler {
    pub reuse: bool,
    pub pane: PaneOptions,
    pub execution: Execution,
    pub launch: Template,
    pub open: Vec<Template>,
    pub check: Vec<Template>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaneOptions {
    pub direction: Direction,
    pub ratio: f64,
    pub focus_on_launch: bool,
    pub focus_on_open: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Right,
    Down,
}

impl Direction {
    pub fn name(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Down => "down",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Execution {
    pub command_timeout_ms: u64,
    pub startup_timeout_ms: u64,
    pub check_interval_ms: u64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum HandlerSource {
    System,
    Disabled {
        #[serde(default = "disabled_message")]
        message: String,
    },
    External {
        command: Vec<String>,
    },
    Pane {
        #[serde(default = "reuse")]
        reuse: bool,
        commands: CommandSource,
        pane: Option<Value>,
        execution: Option<Value>,
    },
}

fn disabled_message() -> String {
    "This file handler is disabled".into()
}
fn reuse() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandSource {
    launch: Vec<Vec<String>>,
    #[serde(default)]
    open: Vec<Vec<String>>,
    #[serde(default)]
    check: Vec<Vec<String>>,
}

fn parse<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    value
        .try_into()
        .map_err(|error: toml::de::Error| error.to_string())
}

fn empty_table() -> Value {
    Value::Table(toml::Table::new())
}

fn take(value: &mut Value, field: &str) -> Option<Value> {
    value.as_table_mut()?.remove(field)
}

fn platform(value: &mut Value, os: &str) -> Result<Value, String> {
    let Some(variants) = take(value, "platform") else {
        return Ok(empty_table());
    };
    let variants = variants.as_table().ok_or("platform must be a table")?;
    for (name, fields) in variants {
        if !matches!(name.as_str(), "windows" | "linux" | "macos") || !fields.is_table() {
            return Err(format!("invalid platform override {name:?}"));
        }
    }
    Ok(variants.get(os).cloned().unwrap_or_else(empty_table))
}

impl Routes {
    fn compile(value: Value) -> Result<Self, String> {
        let source: Source = parse(value)?;
        validate_pane(parse(source.pane.clone())?)?;
        validate_execution(parse(source.execution.clone())?)?;
        let presets: toml::Table =
            toml::from_str(include_str!("../assets/file_opener_presets.toml"))
                .expect("embedded file opener presets must be TOML");
        let mut handlers = BTreeMap::from([("system".into(), Handler::System)]);
        for editor in Editor::ALL {
            handlers.insert(
                editor.id().into(),
                resolve_handler(presets[editor.id()].clone(), empty_table(), &source)?,
            );
        }
        for (id, definition) in &source.handlers {
            if id.is_empty()
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
            {
                return Err(format!("invalid handler name {id:?}"));
            }
            let mut user = definition.clone();
            let preset = match take(&mut user, "preset") {
                Some(name) => {
                    let name = name.as_str().ok_or("preset must be a name")?;
                    presets
                        .get(name)
                        .cloned()
                        .ok_or_else(|| format!("unknown preset {name:?}"))?
                }
                None => presets.get(id).cloned().unwrap_or_else(empty_table),
            };
            let handler = resolve_handler(preset, user, &source)
                .map_err(|error| format!("handlers.{id}: {error}"))?;
            handlers.insert(id.clone(), handler);
        }
        if !handlers.contains_key(&source.default) {
            return Err(format!("unknown default handler {:?}", source.default));
        }
        if let Some(editor) = source.preferred_editor {
            if !matches!(handlers[editor.id()], Handler::Pane(_)) {
                return Err("preferred editor must resolve to a pane handler".into());
            }
        }
        let rules = source
            .rules
            .into_iter()
            .enumerate()
            .map(|(index, mut fields)| {
                if !handlers.contains_key(&fields.handler) {
                    return Err(format!(
                        "rules[{index}] references unknown handler {:?}",
                        fields.handler
                    ));
                }
                if (fields.filenames.is_empty()
                    && fields.extensions.is_empty()
                    && fields.patterns.is_empty())
                    || fields
                        .filenames
                        .iter()
                        .chain(&fields.extensions)
                        .chain(&fields.patterns)
                        .any(|part| {
                            part.trim().is_empty()
                                || part.contains(['/', '\\'])
                                || part.chars().any(char::is_control)
                        })
                {
                    return Err(format!(
                        "rules[{index}] requires nonempty basename selectors"
                    ));
                }
                for extension in &mut fields.extensions {
                    *extension = extension
                        .strip_prefix('.')
                        .unwrap_or(extension)
                        .to_ascii_lowercase();
                    if extension.is_empty() || extension.contains('.') {
                        return Err(format!("rules[{index}] has an invalid extension"));
                    }
                }
                let globs = fields
                    .patterns
                    .iter()
                    .map(|pattern| {
                        glob::Pattern::new(pattern)
                            .map_err(|error| format!("rules[{index}] {pattern:?}: {error}"))
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Rule { fields, globs })
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            enabled: source.enabled,
            prewarm: source.prewarm,
            preferred_editor: source.preferred_editor,
            default: source.default,
            handlers,
            rules,
        })
    }

    pub fn association(&self, basename: &str, extension: &str) -> Option<&str> {
        self.rules
            .iter()
            .find(|rule| {
                rule.fields
                    .extensions
                    .iter()
                    .any(|value| value.eq_ignore_ascii_case(extension))
                    || rule.fields.filenames.iter().any(|value| value == basename)
                    || rule.globs.iter().any(|glob| glob.matches(basename))
            })
            .map(|rule| rule.fields.handler.as_str())
    }
}

fn validate_pane(pane: PaneOptions) -> Result<PaneOptions, String> {
    if !(0.1..=0.9).contains(&pane.ratio) {
        return Err("pane.ratio must be between 0.1 and 0.9".into());
    }
    Ok(pane)
}

fn validate_execution(execution: Execution) -> Result<Execution, String> {
    if [
        execution.command_timeout_ms,
        execution.startup_timeout_ms,
        execution.check_interval_ms,
    ]
    .into_iter()
    .any(|ms| !(10..=300_000).contains(&ms))
    {
        return Err("execution durations must be between 10 and 300000 ms".into());
    }
    Ok(execution)
}

fn resolve_handler(preset: Value, user: Value, source: &Source) -> Result<Handler, String> {
    // Reject invalid command templates on other platforms at load, too.
    let mut current = None;
    for os in ["windows", "linux", "macos"] {
        let (mut merged, mut user) = (preset.clone(), user.clone());
        let preset_override = platform(&mut merged, os)?;
        let user_override = platform(&mut user, os)?;
        merge(&mut merged, preset_override);
        merge(&mut merged, user);
        merge(&mut merged, user_override);
        let handler = match parse(merged)? {
            HandlerSource::System => Handler::System,
            HandlerSource::Disabled { message } => Handler::Disabled(message),
            HandlerSource::External { command } => {
                Handler::External(Template::compile(command, Stage::External)?)
            }
            HandlerSource::Pane {
                reuse,
                mut commands,
                pane,
                execution,
            } => {
                if commands.launch.len() != 1 || (reuse && commands.open.is_empty()) {
                    return Err(
                        "pane needs one launch command and, with reuse, at least one open command"
                            .into(),
                    );
                }
                let mut pane_value = source.pane.clone();
                if let Some(pane) = pane {
                    merge(&mut pane_value, pane);
                }
                let mut execution_value = source.execution.clone();
                if let Some(execution) = execution {
                    merge(&mut execution_value, execution);
                }
                Handler::Pane(Box::new(PaneHandler {
                    reuse,
                    pane: validate_pane(parse(pane_value)?)?,
                    execution: validate_execution(parse(execution_value)?)?,
                    launch: Template::compile(commands.launch.remove(0), Stage::Launch)?,
                    open: commands
                        .open
                        .into_iter()
                        .map(|args| Template::compile(args, Stage::Open))
                        .collect::<Result<_, _>>()?,
                    check: commands
                        .check
                        .into_iter()
                        .map(|args| Template::compile(args, Stage::Check))
                        .collect::<Result<_, _>>()?,
                }))
            }
        };
        if os == std::env::consts::OS || (current.is_none() && os == "linux") {
            current = Some(handler);
        }
    }
    current.ok_or_else(|| "unsupported platform".into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramKind {
    Process,
    PaneKeys,
    PaneText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    External,
    Launch,
    Open,
    Check,
}

#[derive(Debug, Clone)]
pub struct Template {
    pub kind: ProgramKind,
    pub program: String,
    argv: Vec<Vec<Part>>,
}

#[derive(Debug, Clone)]
enum Part {
    Literal(String),
    Variable(Variable, Encoding),
}

#[derive(Debug, Clone, Copy)]
pub enum Variable {
    File,
    Filename,
    Extension,
    Directory,
    Cwd,
    Handler,
    Pane,
    SourcePane,
    Session,
    Endpoint,
    SessionDir,
}

#[derive(Debug, Clone, Copy)]
enum Encoding {
    Raw,
    Sh,
    Pwsh,
    Lisp,
    Helix,
    Vim,
}

impl Template {
    fn compile(mut words: Vec<String>, stage: Stage) -> Result<Self, String> {
        if words
            .first()
            .is_none_or(|word| word.trim().is_empty() || word.contains(['{', '}']))
            || words.iter().any(|word| word.contains('\0'))
        {
            return Err("command needs a literal, nonempty executable and valid argv".into());
        }
        let program = words.remove(0);
        let kind = match program.as_str() {
            "@pane-keys"
                if stage == Stage::Open
                    && !words.is_empty()
                    && words.iter().all(|key| !key.contains(['{', '}'])) =>
            {
                ProgramKind::PaneKeys
            }
            "@pane-text" if stage == Stage::Open && words.len() == 1 => ProgramKind::PaneText,
            name if name.starts_with('@') => return Err(format!("invalid pane command {name:?}")),
            _ => ProgramKind::Process,
        };
        let argv = words
            .iter()
            .map(|word| compile_arg(word, stage))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            kind,
            program,
            argv,
        })
    }

    pub fn expand<'a>(
        &self,
        value: impl Fn(Variable) -> Option<&'a str>,
    ) -> Result<Vec<String>, String> {
        self.argv
            .iter()
            .map(|arg| {
                let mut text = String::new();
                for part in arg {
                    match part {
                        Part::Literal(s) => text.push_str(s),
                        Part::Variable(variable, encoding) => {
                            let raw = value(*variable).ok_or_else(|| {
                                format!("cannot represent {variable:?} in the command")
                            })?;
                            text.push_str(&encode(raw, *encoding)?);
                        }
                    }
                }
                Ok(text)
            })
            .collect()
    }
}

fn compile_arg(mut word: &str, stage: Stage) -> Result<Vec<Part>, String> {
    let mut parts = Vec::new();
    while let Some(index) = word.find(['{', '}']) {
        let (literal, rest) = word.split_at(index);
        if !literal.is_empty() {
            parts.push(Part::Literal(literal.into()));
        }
        if rest.starts_with("{{") || rest.starts_with("}}") {
            parts.push(Part::Literal(rest[..1].into()));
            word = &rest[2..];
            continue;
        }
        let rest = rest.strip_prefix('{').ok_or("unmatched `}` in command")?;
        let (token, rest) = rest.split_once('}').ok_or("unclosed command variable")?;
        let (name, encoding) = token.split_once(':').unwrap_or((token, ""));
        let variable = match name {
            "file" => Variable::File,
            "filename" => Variable::Filename,
            "extension" => Variable::Extension,
            "directory" => Variable::Directory,
            "cwd" => Variable::Cwd,
            "handler" => Variable::Handler,
            "pane" if stage != Stage::External => Variable::Pane,
            "source_pane" if stage != Stage::External => Variable::SourcePane,
            "session" if stage != Stage::External => Variable::Session,
            "endpoint" if stage != Stage::External => Variable::Endpoint,
            "session_dir" if stage != Stage::External => Variable::SessionDir,
            _ => return Err(format!("unknown or unavailable command variable {name:?}")),
        };
        let encoding = match encoding {
            "" => Encoding::Raw,
            "sh" => Encoding::Sh,
            "pwsh" => Encoding::Pwsh,
            "lisp" => Encoding::Lisp,
            "helix" => Encoding::Helix,
            "vim" => Encoding::Vim,
            _ => return Err(format!("unknown encoding {encoding:?}")),
        };
        parts.push(Part::Variable(variable, encoding));
        word = rest;
    }
    if !word.is_empty() {
        parts.push(Part::Literal(word.into()));
    }
    Ok(parts)
}

fn encode(raw: &str, encoding: Encoding) -> Result<String, String> {
    if raw.chars().any(char::is_control) {
        return Err("command variable contains control characters".into());
    }
    Ok(match encoding {
        Encoding::Raw => raw.into(),
        Encoding::Sh => quote_sh(raw),
        Encoding::Pwsh => quote_pwsh(raw),
        Encoding::Lisp => format!("\"{}\"", raw.replace('\\', "\\\\").replace('"', "\\\"")),
        Encoding::Vim => {
            let path = if cfg!(windows) {
                raw.replace('\\', "/")
            } else {
                raw.replace('\\', "\\\\")
            };
            format!("\"{}\"", path.replace('"', "\\\"").replace('<', "\\u003c"))
        }
        Encoding::Helix => {
            if raw.contains(['"', '\'', '%'])
                || raw.rsplit_once(':').is_some_and(|(_, suffix)| {
                    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
                })
            {
                return Err("path cannot be passed literally to the Helix command prompt".into());
            }
            let path = if cfg!(windows) {
                raw.replace('\\', "/")
            } else if raw.contains('\\') {
                return Err("path contains a Helix command-prompt escape".into());
            } else {
                raw.into()
            };
            format!("\"{path}\"")
        }
    })
}

pub fn quote_sh(raw: &str) -> String {
    format!("'{}'", raw.replace('\'', "'\\''"))
}

pub fn quote_pwsh(raw: &str) -> String {
    let quoted = raw
        .chars()
        .flat_map(|c| {
            [
                Some(c),
                matches!(c, '\'' | '‘' | '’' | '‚' | '‛').then_some(c),
            ]
        })
        .flatten()
        .collect::<String>();
    format!("'{quoted}'")
}
