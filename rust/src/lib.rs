//! Installs the maintained Claude instruction chain for Codex, as the Go package does: the
//! chain's CLAUDE.md files with their `@` imports expanded become Codex's AGENTS.md, each
//! maintained skill becomes a Codex skill with its adapters and invocation policy, Codex's
//! config.toml gains the two settings the chain needs, and a manifest records what it owns,
//! so a later run removes only what it wrote. Both home-sync and agent-guidance use it.
//!
//! The Go package beside it stays until its last Go user has converted (ATT-94, ATT-52).
//! Every text it writes, and every error, is the Go's, byte for byte; README.md says how
//! that was measured and what differs.

mod cli;
mod flags;
mod gostr;
mod osops;

#[cfg(test)]
mod compare;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::sync::LazyLock;

use netfs::filepath;
use regex::bytes::{NoExpand, Regex};
use sha2::{Digest, Sha256};

pub use cli::main;

/// Where the chain and Codex live.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub shell_config: String,
    pub profile_root: String,
    pub home_profile_root: String,
    pub codex_home: String,
}

gojson::go_struct! {
    /// What a run owns: the digest of each source it read and each file it wrote, and the
    /// maintained file of each skill, as guidance-manifest.json records them.
    pub struct Manifest as "codexguidance.Manifest" {
        pub format: i64 = "format" as "int",
        pub sources: Option<BTreeMap<String, String>> = "sources" as "map[string]string",
        pub files: Option<BTreeMap<String, String>> = "files" as "map[string]string",
        pub skills: Option<BTreeMap<String, String>> = "skills" as "map[string]string",
    }
}

gojson::go_struct! {
    /// What `reconcile` found or did, as agent-guidance prints it.
    pub struct Outcome as "codexguidance.Result" {
        pub skills: i64 = "skills" as "int",
        pub changed: Vec<String> = "changed" as "[]string",
        pub removed: Vec<String> = "removed" as "[]string",
        pub current: bool = "current" as "bool",
    }
}

gojson::go_struct! {
    /// guidance.json's marker: only its format is read (an anonymous struct in Go).
    struct Marker as "" {
        pub format: i64 = "format" as "int",
    }
}

/// What Codex's home should hold: each file by its path there, with slashes.
#[derive(Clone, Debug)]
pub struct Plan {
    pub options: Options,
    pub files: BTreeMap<String, Vec<u8>>,
    pub manifest: Manifest,
}

/// A failure, worded as the Go package words it; a file call's failure is its source.
#[derive(Debug)]
pub struct Error {
    msg: String,
    source: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl Error {
    fn new(msg: impl Into<String>) -> Error {
        Error {
            msg: msg.into(),
            source: None,
        }
    }
    /// A file call's error as Go returns it.
    fn io(e: io::Error) -> Error {
        Error {
            msg: netfs::error_text(&e),
            source: Some(Box::new(e)),
        }
    }
    /// Go's `fmt.Errorf("<prefix>: %w", e)`.
    fn wrap(prefix: &str, e: impl std::error::Error + Send + Sync + 'static) -> Error {
        Error {
            msg: format!("{prefix}: {e}"),
            source: Some(Box::new(e)),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::io(e)
    }
}

const MANIFEST_NAME: &str = "guidance-manifest.json";

fn re(pattern: &str) -> Regex {
    // Byte-wise, as Go's regexp reads a string's bytes; every pattern here is ASCII.
    Regex::new(&format!("(?-u){pattern}")).unwrap()
}

static FRONTMATTER: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)\A---\n(.*?)\n---(?:\n|$)(.*)\z"));
static SKILL_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^name:[ \t]*([^\n]+)$"));
static VALID_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"^[a-z0-9]+(?:-[a-z0-9]+)*$"));
static EXPLICIT_ONLY: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)^disable-model-invocation:[ \t]*true[ \t]*$"));
static CLAUDE_FIELDS: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?m)^(?:disable-model-invocation|user-invocable|argument-hint):[^\n]*\n?")
});
static DESCRIPTION: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^description:"));
static POLICY_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)^[ \t]*allow_implicit_invocation:[^\n]*"));
static POLICY_HEADER: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^policy:[ \t]*$"));
static SECTION: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^[ \t]*\["));

/// The guidance sources, which on a home PC are the home profile on the NAS: over a slow
/// link a read that fails with a network error is retried and logged to stderr, not
/// failed (netfs). Local files read once.
static SHARE: LazyLock<netfs::Fs> = LazyLock::new(|| netfs::Fs::new(netfs::Options::default()));

fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// Go's `normalized`: a leading byte-order mark dropped and CRLF made LF.
fn normalized(b: &[u8]) -> Vec<u8> {
    let b = b.strip_prefix("\u{feff}".as_bytes()).unwrap_or(b);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
            out.push(b'\n');
            i += 2;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// A path from file text, as Go converts a string to a Windows path.
fn path_text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn sources(m: &mut Manifest) -> &mut BTreeMap<String, String> {
    m.sources.get_or_insert_with(BTreeMap::new)
}

/// One maintained skill found in a layer.
#[derive(Clone)]
struct Skill {
    file: String,
    header: Vec<u8>,
    body: Vec<u8>,
    explicit: bool,
    shared: bool,
}

impl Plan {
    fn read(&mut self, file: &str) -> Result<Vec<u8>, Error> {
        let b = SHARE
            .read_file(file)
            .map_err(|e| Error::wrap(&format!("guidance source {file}"), GoText(e)))?;
        sources(&mut self.manifest).insert(file.to_string(), digest(&b));
        Ok(b)
    }

    /// Resolves Claude's line imports now; Codex does not expand @ imports. Source labels
    /// also keep the base folder for relative topic references.
    fn expand(&mut self, file: &str, stack: &mut Vec<String>) -> Result<Vec<u8>, Error> {
        let file = filepath::clean(file);
        if stack.contains(&file) {
            return Err(Error::new(format!("instruction import cycle at {file}")));
        }
        stack.push(file.clone());
        let r = self.expand_file(&file, stack);
        stack.retain(|f| f != &file);
        r
    }

    fn expand_file(&mut self, file: &str, stack: &mut Vec<String>) -> Result<Vec<u8>, Error> {
        let b = self.read(file)?;
        let mut out = format!(
            "\n\n<!-- Maintained source: {}; resolve relative topic paths from this file. -->\n\n",
            filepath::to_slash(file)
        )
        .into_bytes();
        for line in normalized(&b).split(|&c| c == b'\n') {
            if line.starts_with(b"@") && gostr::trim_space(line).len() > 1 {
                let p = gostr::trim_ascii_set(gostr::trim_space(&line[1..]), b"\"");
                let home = "S:/shell-config-profile-home/".len();
                let path = if gostr::lower_has_prefix(p, "s:/shell-config-profile-home/")
                    || gostr::lower_has_prefix(p, r"s:\shell-config-profile-home\")
                {
                    let rest = path_text(&p[home..]).replace('\\', "/");
                    filepath::join(&[
                        &self.options.home_profile_root,
                        &filepath::from_slash(&rest),
                    ])
                } else {
                    let p = path_text(p);
                    if filepath::is_abs(&p) {
                        p
                    } else {
                        filepath::join(&[&filepath::dir(file), &filepath::from_slash(&p)])
                    }
                };
                out.extend(self.expand(&path, stack)?);
            } else {
                out.extend_from_slice(line);
                out.push(b'\n');
            }
        }
        Ok(out)
    }

    /// Go's `Reconcile`: compares what Codex's home holds with the plan and, unless `dry`,
    /// writes what differs and removes what an earlier run owned and the plan no longer
    /// has.
    pub fn reconcile(&self, dry: bool) -> Result<Outcome, Error> {
        reconcile(self, dry)
    }
}

/// Go's `Build`: reads the chain and the skills and plans what Codex's home should hold.
pub fn build(o: Options) -> Result<Plan, Error> {
    let mut p = Plan {
        options: o.clone(),
        files: BTreeMap::new(),
        manifest: Manifest {
            format: 1,
            sources: Some(BTreeMap::new()),
            files: Some(BTreeMap::new()),
            skills: Some(BTreeMap::new()),
        },
    };
    if o.shell_config.is_empty() || o.codex_home.is_empty() {
        return Err(Error::new("shell-config and Codex home are required"));
    }
    // The marker keeps an older config checkout from reinstalling whole native forks.
    let marker = p.read(&filepath::join(&[
        &o.shell_config,
        "setup",
        "codex",
        "guidance.json",
    ]))?;
    match gojson::unmarshal::<Marker>(&marker) {
        Ok(m) if m.format == 1 => {}
        _ => return Err(Error::new("unsupported shared guidance format")),
    }
    let compat = p.read(&filepath::join(&[
        &o.shell_config,
        "setup",
        "codex",
        "claude-compat.md",
    ]))?;
    let adapter = p.read(&filepath::join(&[
        &o.shell_config,
        "setup",
        "codex",
        "AGENTS.md",
    ]))?;
    let mut core = b"# Generated Codex guidance\n\nGenerated by agent-guidance from the maintained Claude chain. Edit the labelled source files; home-sync replaces this output.\n\n".to_vec();
    core.extend(normalized(&compat));
    core.extend_from_slice(b"\n\n");
    core.extend(normalized(&adapter));
    let mut layers = vec![o.shell_config.clone()];
    let mut core_files = vec![filepath::join(&[
        &o.shell_config,
        "setup",
        "claude",
        "CLAUDE.md",
    ])];
    if !o.home_profile_root.is_empty() {
        core_files.push(filepath::join(&[
            &o.home_profile_root,
            "claude",
            "CLAUDE.md",
        ]));
    }
    if !o.profile_root.is_empty() {
        core_files.push(filepath::join(&[&o.profile_root, "claude", "CLAUDE.md"]));
    }
    for file in &core_files {
        let text = p.expand(file, &mut Vec::new())?;
        core.extend(text);
    }
    // Skill precedence matches Claude: global, numbered profile, home.
    if !o.profile_root.is_empty() {
        layers.push(o.profile_root.clone());
    }
    if !o.home_profile_root.is_empty() {
        layers.push(o.home_profile_root.clone());
    }
    let mut skills: BTreeMap<String, Skill> = BTreeMap::new();
    let mut adapters: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for layer in &layers {
        let base = if *layer == o.shell_config {
            filepath::join(&[layer, "setup"])
        } else {
            layer.clone()
        };
        for kind in ["claude", "codex"] {
            let dir = filepath::join(&[&base, kind, "skills"]);
            let entries = match SHARE.read_dir(&dir) {
                Ok(e) => e,
                Err(e) if osops::is_not_exist(&e) => Vec::new(),
                Err(e) => return Err(e.into()),
            };
            for entry in entries {
                if !entry.is_dir() {
                    continue;
                }
                let file = filepath::join(&[&dir, entry.name(), "SKILL.md"]);
                if let Err(e) = SHARE.stat(&file)
                    && osops::is_not_exist(&e)
                {
                    continue;
                }
                let b = p.read(&file)?;
                let text = normalized(&b);
                let Some(parts) = FRONTMATTER.captures(&text) else {
                    return Err(Error::new(format!("invalid skill frontmatter: {file}")));
                };
                let (head, body) = (&parts[1], &parts[2]);
                let Some(nm) = SKILL_NAME.captures(head) else {
                    return Err(Error::new(format!("missing skill name: {file}")));
                };
                let name = path_text(gostr::trim_ascii_set(gostr::trim_space(&nm[1]), b"\"'"))
                    .replace('_', "-");
                if !VALID_NAME.is_match(name.as_bytes())
                    || name.len() > 64
                    || !DESCRIPTION.is_match(head)
                {
                    return Err(Error::new(format!("invalid skill metadata: {file}")));
                }
                let shared = kind == "claude";
                if let Some(old) = skills.get(&name)
                    && old.shared != shared
                {
                    return Err(Error::new(format!(
                        "native skill {name} replaces a maintained Claude workflow; use codex/adapters/{name}.md"
                    )));
                }
                let renamed = format!("name: {name}");
                let header = SKILL_NAME.replace_all(head, NoExpand(renamed.as_bytes()));
                let header = CLAUDE_FIELDS
                    .replace_all(&header, NoExpand(b""))
                    .into_owned();
                skills.insert(
                    name,
                    Skill {
                        file,
                        header,
                        body: body.to_vec(),
                        explicit: EXPLICIT_ONLY.is_match(head),
                        shared,
                    },
                );
            }
        }
        let adapter_dir = filepath::join(&[&base, "codex", "adapters"]);
        let entries = match SHARE.read_dir(&adapter_dir) {
            Ok(e) => e,
            Err(e) if osops::is_not_exist(&e) => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            if !entry.is_dir()
                && let Some(name) = entry.name().strip_suffix(".md")
            {
                adapters
                    .entry(name.to_string())
                    .or_default()
                    .push(filepath::join(&[&adapter_dir, entry.name()]));
            }
        }
    }
    for (name, s) in &skills {
        let prefix = filepath::to_slash(&filepath::join(&["skills", name]));
        let root = filepath::dir(&s.file);
        let mut walk_err: Option<Error> = None;
        let walked = SHARE.walk_dir(&root, |path, d, err| {
            if let Some(e) = err {
                return Err(netfs::Walk::Err(e));
            }
            let file = path.to_string_lossy().into_owned();
            let d = d.expect("an entry without an error");
            if d.is_symlink() {
                walk_err = Some(Error::new(format!("linked skill resource: {file}")));
                return Err(netfs::Walk::SkipAll);
            }
            if d.is_dir() {
                return Ok(());
            }
            let rel = filepath::to_slash(&rel_under(&root, &file));
            if rel == "SKILL.md" || rel == "agents/openai.yaml" {
                return Ok(());
            }
            match p.read(&file) {
                Ok(b) => {
                    p.files.insert(format!("{prefix}/{rel}"), b);
                    Ok(())
                }
                Err(e) => {
                    walk_err = Some(e);
                    Err(netfs::Walk::SkipAll)
                }
            }
        });
        if let Some(e) = walk_err {
            return Err(e);
        }
        walked?;
        let mut body = gostr::trim_space(&s.body).to_vec();
        if s.shared {
            let mut adaptation = normalized(&compat);
            for file in adapters.get(name).into_iter().flatten() {
                let b = p.read(file)?;
                adaptation.extend_from_slice(b"\n\n");
                adaptation.extend(normalized(&b));
            }
            adaptation.extend_from_slice(
                format!(
                    "\n\n## Maintained workflow\n\nSource: `{}`.\n\n",
                    filepath::to_slash(&s.file)
                )
                .as_bytes(),
            );
            adaptation.extend(body);
            body = adaptation;
        }
        let mut skill_md = b"---\n".to_vec();
        skill_md.extend_from_slice(gostr::trim_space(&s.header));
        skill_md.extend_from_slice(b"\n---\n\n");
        skill_md.extend(body);
        skill_md.push(b'\n');
        p.files.insert(format!("{prefix}/SKILL.md"), skill_md);
        // Invocation policy belongs to the maintained workflow, including updates to it.
        let meta_path = filepath::join(&[&root, "agents", "openai.yaml"]);
        let mut meta = Vec::new();
        match SHARE.read_file(&meta_path) {
            Ok(b) => {
                sources(&mut p.manifest).insert(meta_path, digest(&b));
                meta = normalized(&b);
            }
            Err(e) if osops::is_not_exist(&e) => {}
            Err(e) => return Err(e.into()),
        }
        let policy = format!("  allow_implicit_invocation: {}", !s.explicit);
        if !s.shared && !meta.is_empty() {
            // Standalone native skills keep their own Codex invocation metadata.
        } else if POLICY_LINE.is_match(&meta) {
            meta = POLICY_LINE
                .replace_all(&meta, NoExpand(policy.as_bytes()))
                .into_owned();
        } else if POLICY_HEADER.is_match(&meta) {
            let with = format!("policy:\n{policy}");
            meta = POLICY_HEADER
                .replace_all(&meta, NoExpand(with.as_bytes()))
                .into_owned();
        } else {
            let mut m = gostr::trim_space(&meta).to_vec();
            m.extend_from_slice(format!("\npolicy:\n{policy}\n").as_bytes());
            meta = m;
        }
        let mut yaml = gostr::trim_space(&meta).to_vec();
        yaml.push(b'\n');
        p.files.insert(format!("{prefix}/agents/openai.yaml"), yaml);
        p.manifest
            .skills
            .get_or_insert_with(BTreeMap::new)
            .insert(name.clone(), s.file.clone());
    }
    for name in adapters.keys() {
        if !skills.contains_key(name) {
            return Err(Error::new(format!(
                "adapter {name} has no maintained workflow"
            )));
        }
    }
    core.push(b'\n');
    let agents_len = core.len();
    p.files.insert("AGENTS.md".to_string(), core);
    let config_file = filepath::join(&[&o.codex_home, "config.toml"]);
    let config = match SHARE.read_file(&config_file) {
        Ok(b) => b,
        Err(e) if osops::is_not_exist(&e) => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    let config = merge_config(&config, agents_len)?;
    p.files.insert("config.toml".to_string(), config);
    let files = p.manifest.files.get_or_insert_with(BTreeMap::new);
    for (file, b) in &p.files {
        if file != "config.toml" {
            files.insert(file.clone(), digest(b));
        }
    }
    let mut b =
        gojson::marshal_indent(&p.manifest, "", "  ").map_err(|e| Error::new(e.to_string()))?;
    b.push(b'\n');
    p.files.insert(MANIFEST_NAME.to_string(), b);
    Ok(p)
}

/// Go's `filepath.Rel(root, file)` for a file a walk from `root` found under it.
fn rel_under(root: &str, file: &str) -> String {
    let rest = file.strip_prefix(root).unwrap_or(file);
    let sep = |c: char| c == '/' || (cfg!(windows) && c == '\\');
    if root.ends_with(sep) {
        rest.to_string()
    } else {
        rest.strip_prefix(sep).unwrap_or(rest).to_string()
    }
}

/// A netfs error as Go's `%w` prints it inside another.
#[derive(Debug)]
struct GoText(io::Error);

impl fmt::Display for GoText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&netfs::error_text(&self.0))
    }
}

impl std::error::Error for GoText {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

/// A TOML failure, its text the parser's.
#[derive(Debug)]
struct TomlError(String);

impl fmt::Display for TomlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TomlError {}

/// Reads TOML as go-toml reads it into a map: text that isn't UTF-8 or isn't TOML fails.
fn toml_table(b: &[u8]) -> Result<toml::Table, TomlError> {
    // go-toml reads a byte-order mark as the start of a key, and refuses it; the toml
    // crate skips it.
    if b.starts_with(b"\xef\xbb\xbf") {
        return Err(TomlError(
            "toml: invalid character at start of key: U+00EF 'ï'".into(),
        ));
    }
    let text = std::str::from_utf8(b).map_err(|_| TomlError("toml: invalid UTF-8".into()))?;
    text.parse::<toml::Table>()
        .map_err(|e| TomlError(format!("toml: {}", e.message())))
}

/// Edits only the two owned top-level settings, keeping the rest of the TOML and its
/// comments (Go's `mergeConfig`).
fn merge_config(b: &[u8], guidance_bytes: usize) -> Result<Vec<u8>, Error> {
    let data = toml_table(b).map_err(|e| Error::wrap("Codex config", e))?;
    let mut names: Vec<String> = Vec::new();
    if let Some(v) = data.get("project_doc_fallback_filenames") {
        let Some(array) = v.as_array() else {
            return Err(Error::new("fallback filenames must be an array"));
        };
        for v in array {
            let Some(s) = v.as_str() else {
                return Err(Error::new("fallback filename must be a string"));
            };
            names.push(s.to_string());
        }
    }
    if !names.iter().any(|s| s == "CLAUDE.md") {
        names.push("CLAUDE.md".to_string());
    }
    let mut limit: i64 = 131072;
    if let Some(n) = data
        .get("project_doc_max_bytes")
        .and_then(|v| v.as_integer())
        && n > limit
    {
        limit = n;
    }
    if guidance_bytes as i64 > limit {
        return Err(Error::new(format!(
            "generated guidance exceeds instruction budget: {guidance_bytes} > {limit}"
        )));
    }
    let encoded = gojson::marshal(&names).map_err(|e| Error::new(e.to_string()))?;
    let wanted = [
        ("project_doc_fallback_filenames", encoded),
        ("project_doc_max_bytes", limit.to_string().into_bytes()),
    ];
    let text = normalized(b);
    let split = SECTION.find(&text).map_or(text.len(), |m| m.start());
    let (mut head, tail) = (text[..split].to_vec(), &text[split..]);
    for (key, value) in &wanted {
        let re = re(&format!(r"(?m)^{key}[ \t]*=[ \t]*(?:\[[\s\S]*?\]|[^\n]*)"));
        let mut line = format!("{key} = ").into_bytes();
        line.extend_from_slice(value);
        if re.is_match(&head) {
            head = re.replace_all(&head, NoExpand(&line)).into_owned();
        } else {
            line.push(b'\n');
            line.extend(head);
            head = line;
        }
    }
    head.extend_from_slice(tail);
    toml_table(&head).map_err(|e| Error::wrap("updated Codex config", e))?;
    Ok(head)
}

fn reconcile(p: &Plan, dry: bool) -> Result<Outcome, Error> {
    let mut r = Outcome {
        skills: p.manifest.skills.as_ref().map_or(0, |s| s.len()) as i64,
        changed: Vec::new(),
        removed: Vec::new(),
        current: false,
    };
    let home = &p.options.codex_home;
    for rel in p.files.keys() {
        target(home, rel)?;
    }
    // A global override would silently shadow the generated entry point.
    if let Ok(b) = SHARE.read_file(filepath::join(&[home, "AGENTS.override.md"]))
        && !gostr::trim_space(&b).is_empty()
    {
        return Err(Error::new(
            "AGENTS.override.md shadows shared guidance; reconcile that override first",
        ));
    }
    let mut old = Manifest {
        format: 0,
        sources: None,
        files: None,
        skills: None,
    };
    if let Ok(b) = SHARE.read_file(filepath::join(&[home, MANIFEST_NAME])) {
        gojson::unmarshal_into(&b, &mut old).map_err(|e| Error::new(e.to_string()))?;
    }
    let old_files = old.files.unwrap_or_default();
    for rel in old_files.keys() {
        target(home, rel)?;
    }
    // Only files an earlier run owned are removed. Unrelated skills and resources stay.
    for rel in old_files.keys() {
        if p.files.contains_key(rel) {
            continue;
        }
        let file = target(home, rel)?;
        if let Err(e) = SHARE.stat(&file)
            && osops::is_not_exist(&e)
        {
            continue;
        }
        r.removed.push(rel.clone());
        if !dry {
            osops::remove(&file)?;
        }
    }
    for (rel, want) in &p.files {
        let file = target(home, rel)?;
        let have = match SHARE.read_file(&file) {
            Ok(b) => b,
            Err(e) if osops::is_not_exist(&e) => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        if have == *want {
            continue;
        }
        r.changed.push(rel.clone());
        if dry {
            continue;
        }
        osops::mkdir_all(&filepath::dir(&file))?;
        if SHARE.stat(&file).is_ok() && (rel == "AGENTS.md" || rel == "config.toml") {
            let backup = format!("{file}.before-shared-guidance");
            if let Err(e) = SHARE.stat(&backup)
                && osops::is_not_exist(&e)
            {
                SHARE.write_file(&backup, &have, 0o600)?;
            }
        }
        osops::atomic_write(&file, want)?;
    }
    r.removed.sort();
    r.current = r.changed.is_empty() && r.removed.is_empty();
    Ok(r)
}

/// Where a managed file goes in Codex's home: refused if it would leave it, or if any
/// folder on the way, or the file, is a link.
fn target(home: &str, rel: &str) -> Result<String, Error> {
    let clean = filepath::clean(&filepath::from_slash(rel));
    let sep = std::path::MAIN_SEPARATOR;
    if filepath::is_abs(&clean) || clean == ".." || clean.starts_with(&format!("..{sep}")) {
        return Err(Error::new(format!(
            "invalid managed path {}",
            gostr::quote(rel)
        )));
    }
    let file = filepath::join(&[home, &clean]);
    let home_clean = filepath::clean(home);
    let mut dir = file.clone();
    loop {
        if let Ok(info) = SHARE.lstat(&dir)
            && info.is_symlink()
        {
            return Err(Error::new(format!("linked guidance target: {dir}")));
        }
        if dir == home_clean {
            break;
        }
        let up = filepath::dir(&dir);
        if up == dir {
            return Err(Error::new("target escapes Codex home"));
        }
        dir = up;
    }
    Ok(file)
}
