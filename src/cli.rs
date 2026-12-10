//! Thin wrapper around the `skills` CLI (`npx skills`).
//!
//! The app never reads or writes skill state on its own: every list, add,
//! remove and update goes through the same CLI a person runs in a terminal,
//! so the app and `npx skills` can never disagree.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
    time::{Duration, Instant},
};

use serde::Deserialize;

/// Where a command applies: the user's global skills, or one project folder.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Global,
    Project(PathBuf),
}

impl Scope {
    pub fn label(&self) -> String {
        match self {
            Scope::Global => "Global".into(),
            Scope::Project(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
        }
    }

    /// Folder the CLI runs in. Global commands run from the home folder so a
    /// project `node_modules` never changes which CLI is picked up.
    fn cwd(&self) -> PathBuf {
        match self {
            Scope::Global => home_dir(),
            Scope::Project(path) => path.clone(),
        }
    }

    fn global_flag(&self) -> Option<&'static str> {
        matches!(self, Scope::Global).then_some("-g")
    }
}

/// One installed skill, exactly as `skills ls --json` reports it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledSkill {
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub agents: Vec<String>,
    pub source: Option<String>,
    pub source_url: Option<String>,
    pub source_type: Option<String>,
    pub renamed_from: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
}

impl InstalledSkill {
    /// Link to the skill's page on skills.sh, when it came from GitHub.
    pub fn skills_sh_url(&self) -> Option<String> {
        let source = self.source.as_deref()?;
        if self.source_type.as_deref() != Some("github") || source.contains("://") {
            return None;
        }
        let name = self.renamed_from.as_deref().unwrap_or(&self.name);
        Some(format!("https://skills.sh/{source}/{name}"))
    }
}

/// One hit from `skills find <query>`.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    /// `owner/repo@skill`, which `skills add` accepts as is.
    pub package: String,
    pub installs: String,
    pub url: Option<String>,
}

impl SearchHit {
    pub fn skill_name(&self) -> &str {
        self.package
            .rsplit_once('@')
            .map(|(_, skill)| skill)
            .unwrap_or(&self.package)
    }

    pub fn source(&self) -> &str {
        self.package
            .rsplit_once('@')
            .map(|(source, _)| source)
            .unwrap_or(&self.package)
    }
}

/// The record of one CLI run, kept for the activity log.
#[derive(Clone, Debug)]
pub struct Run {
    pub command: String,
    pub cwd: PathBuf,
    pub stdout: String,
    pub stderr: String,
    pub success: bool,
    pub duration: Duration,
}

impl Run {
    /// Combined, colour-free output for display.
    pub fn output(&self) -> String {
        let mut text = strip_ansi(&self.stdout);
        let stderr = strip_ansi(&self.stderr);
        if !stderr.trim().is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&stderr);
        }
        text
    }

    /// The most useful line to show when the command failed.
    pub fn error_summary(&self) -> String {
        let output = self.output();
        output
            .lines()
            .map(|line| line.trim_matches(|c: char| c.is_whitespace() || "│◆◇●■▲└".contains(c)))
            .filter(|line| !line.is_empty())
            .find(|line| {
                let lower = line.to_lowercase();
                lower.contains("error") || lower.contains("failed") || lower.contains("not found")
            })
            .or_else(|| {
                output
                    .lines()
                    .rev()
                    .map(str::trim)
                    .find(|line| !line.is_empty())
            })
            .unwrap_or("The command failed without output.")
            .to_string()
    }
}

#[derive(Debug)]
pub struct CliError {
    pub message: String,
    pub run: Option<Box<Run>>,
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<Run> for CliError {
    fn from(run: Run) -> Self {
        Self {
            message: run.error_summary(),
            run: Some(Box::new(run)),
        }
    }
}

pub type CliResult<T> = Result<(T, Run), CliError>;

/// `skills ls --json`, global or for one project.
pub fn list(scope: &Scope) -> CliResult<Vec<InstalledSkill>> {
    let mut args = vec!["ls", "--json"];
    args.extend(scope.global_flag());
    let run = run_skills(&args, &scope.cwd())?;
    if !run.success {
        return Err(run.into());
    }
    let json = extract_json(&run.stdout).unwrap_or("[]");
    match serde_json::from_str::<Vec<InstalledSkill>>(json) {
        Ok(mut skills) => {
            skills.sort_by_cached_key(|skill| skill.name.to_lowercase());
            Ok((skills, run))
        }
        Err(err) => Err(CliError {
            message: format!("Couldn’t read the skill list: {err}"),
            run: Some(Box::new(run)),
        }),
    }
}

/// Arguments for `skills add <package> -y [-g] [--skill …] [--agent …]`.
pub fn add_args(scope: &Scope, package: &str, skills: &[String], agents: &[String]) -> Vec<String> {
    let mut args: Vec<String> = vec!["add".into(), package.into(), "-y".into()];
    args.extend(scope.global_flag().map(String::from));
    for skill in skills {
        args.push("--skill".into());
        args.push(skill.clone());
    }
    for agent in agents {
        args.push("--agent".into());
        args.push(agent.clone());
    }
    args
}

/// `skills add <package> -y [-g] [--skill …] [--agent …]`.
pub fn add(scope: &Scope, package: &str, skills: &[String], agents: &[String]) -> CliResult<()> {
    simple(scope, &add_args(scope, package, skills, agents))
}

/// `skills remove <name> -y [-g]`.
pub fn remove(scope: &Scope, names: &[String]) -> CliResult<()> {
    let mut args: Vec<String> = vec!["remove".into()];
    args.extend(names.iter().cloned());
    args.push("-y".into());
    args.extend(scope.global_flag().map(String::from));
    simple(scope, &args)
}

/// `skills update [names…] -y -g|-p`.
pub fn update(scope: &Scope, names: &[String]) -> CliResult<()> {
    let mut args: Vec<String> = vec!["update".into()];
    args.extend(names.iter().cloned());
    args.push("-y".into());
    args.push(match scope {
        Scope::Global => "-g".into(),
        Scope::Project(_) => "-p".into(),
    });
    simple(scope, &args)
}

/// `skills check [-g]`, read into what it reports. Exits 1 when updates
/// exist, which is not a failure.
pub fn check(scope: &Scope) -> CliResult<CheckReport> {
    let mut args = vec!["check"];
    args.extend(scope.global_flag());
    let mut run = run_skills(&args, &scope.cwd())?;
    let report = parse_check(&run.output());
    let understood = report.checked_sources > 0
        || !report.updates.is_empty()
        || !report.modified.is_empty()
        || run.output().contains("up to date");
    if !run.success && !understood {
        return Err(run.into());
    }
    // `check` exits 1 to signal updates (for CI); that is a result, not a failure.
    run.success = true;
    Ok((report, run))
}

/// A skill read with `skills use`, without installing it.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillPreview {
    pub description: Option<String>,
    /// SKILL.md without its front matter.
    pub body: String,
    /// What the CLI printed about it on stderr, such as skills.sh security
    /// audit findings.
    pub notes: Option<String>,
}

/// `skills use <owner/repo@skill>`: prints the skill's SKILL.md (wrapped in a
/// prompt) without installing anything or reporting an install.
pub fn preview(package: &str) -> CliResult<SkillPreview> {
    let run = run_skills(&["use", package], &home_dir())?;
    if !run.success {
        return Err(run.into());
    }
    let stdout = strip_ansi(&run.stdout);
    let Some(skill_md) = stdout
        .split_once("<SKILL.md>")
        .and_then(|(_, rest)| rest.rsplit_once("</SKILL.md>"))
        .map(|(md, _)| md.trim())
    else {
        return Err(CliError {
            message: "The CLI didn’t return a SKILL.md for this skill.".into(),
            run: Some(Box::new(run)),
        });
    };
    let doc = parse_skill_doc(skill_md);
    let notes = strip_ansi(&run.stderr).trim().to_string();
    let preview = SkillPreview {
        description: doc.description,
        body: doc.body,
        notes: (!notes.is_empty()).then_some(notes),
    };
    Ok((preview, run))
}

/// `skills update --discover --source <source> -y -g|-p`: installs the skills
/// a tracked repo added since it was installed, the way the CLI suggests.
pub fn install_new_from_source(scope: &Scope, source: &str) -> CliResult<()> {
    let args = vec![
        "update".to_string(),
        "--discover".into(),
        "--source".into(),
        source.into(),
        "-y".into(),
        match scope {
            Scope::Global => "-g".into(),
            Scope::Project(_) => "-p".into(),
        },
    ];
    simple(scope, &args)
}

/// What `skills check` found, per skill and per source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckReport {
    /// Installed skills with a newer version upstream.
    pub updates: Vec<String>,
    /// Project skills whose files differ from `skills-lock.json`.
    pub modified: Vec<String>,
    /// Skills a tracked source added since they were installed.
    pub new_skills: Vec<NewSkills>,
    /// Sources the CLI couldn't reach.
    pub failed_sources: Vec<String>,
    pub checked_sources: usize,
}

impl CheckReport {
    pub fn new_in(&self, source: &str) -> Option<&NewSkills> {
        self.new_skills.iter().find(|n| n.source == source)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewSkills {
    pub source: String,
    pub count: usize,
    /// The first few names; the CLI shortens long lists with "and N more".
    pub preview: Vec<String>,
}

fn parse_check(output: &str) -> CheckReport {
    let mut report = CheckReport::default();
    for raw in output.lines() {
        let line = raw.trim();
        if line.starts_with("Checking skills from source:") {
            report.checked_sources += 1;
        } else if let Some(name) = line
            .strip_prefix("↑ ")
            .and_then(|rest| rest.strip_suffix(" has an update"))
        {
            report.updates.push(name.trim().to_string());
        } else if let Some(name) = line
            .strip_prefix("✎ ")
            .and_then(|rest| rest.strip_suffix(" has local changes"))
        {
            report.modified.push(name.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("✗ Failed to check skills from ") {
            let source = rest.split_once(':').map_or(rest, |(source, _)| source);
            report.failed_sources.push(source.trim().to_string());
        } else if let Some((head, tail)) = line.split_once(" available from ") {
            // `14 new skills available from owner/repo: a, b, and 9 more`
            let Some(count) = head
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<usize>().ok())
            else {
                continue;
            };
            if !head.contains("new skill") {
                continue;
            }
            let (source, names) = tail.split_once(": ").unwrap_or((tail, ""));
            let preview = names
                .split(", ")
                .map(|name| name.trim().trim_start_matches("and ").trim())
                .filter(|name| !name.is_empty() && !name.ends_with(" more"))
                .map(str::to_string)
                .collect();
            report.new_skills.push(NewSkills {
                source: source.trim().trim_end_matches(':').to_string(),
                count,
                preview,
            });
        }
    }
    report
}

/// A coding agent the CLI can install into.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub global_skills_dir: Option<String>,
    #[serde(default)]
    pub universal: bool,
}

/// Every agent the CLI supports, and the ones `skills add -y` would pick.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct AgentCatalog {
    pub supported: Vec<AgentInfo>,
    /// Ids, in the CLI's order.
    pub detected: Vec<String>,
}

/// One skill a source offers.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SourceSkill {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// `getSupportedAgents()` and `detectAgents()` from the `skills` package.
pub fn agents(scope: &Scope) -> CliResult<AgentCatalog> {
    let cwd = scope.cwd();
    let args = serde_json::json!({ "op": "agents", "cwd": cwd });
    run_api(&args, &cwd, "detectAgents()")
}

/// `resolveSource(source)` from the `skills` package: every skill a repo
/// offers, with descriptions, without installing anything.
pub fn source_skills(source: &str) -> CliResult<Vec<SourceSkill>> {
    let cwd = home_dir();
    let args = serde_json::json!({ "op": "resolve", "source": source, "cwd": cwd });
    #[derive(Deserialize)]
    struct Resolved {
        skills: Vec<SourceSkill>,
    }
    let (resolved, run) =
        run_api::<Resolved>(&args, &cwd, &format!("resolveSource(\"{source}\")"))?;
    Ok((resolved.skills, run))
}

/// Script run by `npx -p skills -c 'node -e …'`. It loads the same `skills`
/// package `npx skills` runs and calls its documented API.
const API_HELPER: &str = r#"
const fs = require("fs"), path = require("path"), url = require("url");
(async () => {
  const names = process.platform === "win32" ? ["skills.cmd", "skills"] : ["skills"];
  const dirs = (process.env.PATH || "").split(path.delimiter);
  let bin;
  for (const dir of dirs) for (const name of names) {
    const file = path.join(dir, name);
    try { if (!bin && fs.statSync(file).isFile()) bin = file; } catch {}
  }
  if (!bin) throw new Error("Couldn’t find the skills package that npx installed.");
  let root = path.resolve(path.dirname(fs.realpathSync(bin)), "..");
  if (!fs.existsSync(path.join(root, "dist/index.mjs"))) {
    root = path.resolve(path.dirname(bin), "..", "skills");
  }
  const skills = await import(url.pathToFileURL(path.join(root, "dist/index.mjs")).href);
  const args = JSON.parse(process.env.SKILLS_DESK_ARGS || "{}");
  let out;
  if (args.op === "agents") {
    const detected = await skills.detectAgents({ cwd: args.cwd });
    out = { supported: skills.getSupportedAgents(), detected: detected.agents.map((a) => a.id) };
  } else if (args.op === "resolve") {
    const source = await skills.resolveSource(args.source, { cwd: args.cwd });
    try {
      out = { skills: source.skills.map((s) => ({ name: s.name, description: s.description ?? null })) };
    } finally {
      await source.dispose();
    }
  } else {
    throw new Error("Unknown operation " + args.op);
  }
  process.stdout.write("\n__SKILLS_DESK_JSON__" + JSON.stringify(out) + "\n");
})().catch((err) => { console.error(err && err.message ? err.message : String(err)); process.exit(1); });
"#;

const API_MARKER: &str = "__SKILLS_DESK_JSON__";

fn run_api<T: serde::de::DeserializeOwned>(
    args: &serde_json::Value,
    cwd: &Path,
    label: &str,
) -> CliResult<T> {
    let env = shell_env();
    let npx = env.npx.clone().ok_or_else(npx_missing)?;
    let mut command = Command::new(&npx);
    command
        .args([
            "-y",
            "-p",
            "skills",
            "-c",
            "node -e \"$SKILLS_DESK_HELPER\"",
        ])
        .env("SKILLS_DESK_HELPER", API_HELPER)
        .env("SKILLS_DESK_ARGS", args.to_string());
    let run = execute(command, cwd, format!("skills API: {label}"), &npx)?;
    if !run.success {
        return Err(run.into());
    }
    let parsed = run
        .stdout
        .rsplit_once(API_MARKER)
        .map(|(_, json)| json.trim())
        .ok_or_else(|| "the skills package returned no result".to_string())
        .and_then(|json| serde_json::from_str::<T>(json).map_err(|err| err.to_string()));
    match parsed {
        Ok(value) => Ok((value, run)),
        Err(err) => Err(CliError {
            message: format!("Couldn’t read the result of {label}: {err}"),
            run: Some(Box::new(run)),
        }),
    }
}

/// `skills find <query>`, parsed from its plain-text output.
pub fn find(query: &str) -> CliResult<Vec<SearchHit>> {
    let run = run_skills(&["find", query], &home_dir())?;
    if !run.success {
        return Err(run.into());
    }
    Ok((parse_find(&run.stdout), run))
}

fn simple(scope: &Scope, args: &[String]) -> CliResult<()> {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let run = run_skills(&refs, &scope.cwd())?;
    if run.success {
        Ok(((), run))
    } else {
        Err(run.into())
    }
}

/// The exact command line shown to people, e.g. `npx skills ls -g --json`.
pub fn display_command<S: AsRef<str>>(args: &[S]) -> String {
    let mut parts = vec!["npx".to_string(), "skills".to_string()];
    parts.extend(args.iter().map(|arg| {
        let arg = arg.as_ref();
        if arg.contains([' ', '*', '\'']) {
            format!("'{arg}'")
        } else {
            arg.to_string()
        }
    }));
    parts.join(" ")
}

fn run_skills(args: &[&str], cwd: &Path) -> Result<Run, CliError> {
    let env = shell_env();
    let npx = env.npx.clone().ok_or_else(npx_missing)?;
    let mut command = Command::new(&npx);
    command.arg("-y").arg("skills").args(args);
    execute(command, cwd, display_command(args), &npx)
}

fn npx_missing() -> CliError {
    CliError {
        message: "Couldn’t find npx. Install Node.js, or set SKILLS_DESK_NPX to the npx path."
            .into(),
        run: None,
    }
}

fn execute(mut command: Command, cwd: &Path, label: String, npx: &Path) -> Result<Run, CliError> {
    command
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("NO_COLOR", "1")
        .env("FORCE_COLOR", "0")
        // Behave as in a plain terminal even when started from a coding
        // agent, which the CLI would otherwise treat as the only target.
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .env_remove("AI_AGENT");
    if let Some(path) = &shell_env().path {
        command.env("PATH", path);
    }

    let started = Instant::now();
    let output = command.output().map_err(|err| CliError {
        message: format!("Couldn’t run {}: {err}", npx.display()),
        run: None,
    })?;

    Ok(Run {
        command: label,
        cwd: cwd.to_path_buf(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        success: output.status.success(),
        duration: started.elapsed(),
    })
}

struct ShellEnv {
    npx: Option<PathBuf>,
    path: Option<OsString>,
}

/// Apps launched from Finder do not inherit the login shell's `PATH`, so
/// `npx` from nvm, fnm, volta or Homebrew would be missing. Ask the user's
/// login shell once, the way a terminal would see it.
fn shell_env() -> &'static ShellEnv {
    static ENV: OnceLock<ShellEnv> = OnceLock::new();
    ENV.get_or_init(|| {
        if let Some(npx) = std::env::var_os("SKILLS_DESK_NPX") {
            return ShellEnv {
                npx: Some(PathBuf::from(npx)),
                path: std::env::var_os("PATH"),
            };
        }

        let path = login_shell_path().or_else(|| std::env::var_os("PATH"));
        let npx = path.as_ref().and_then(|path| {
            std::env::split_paths(path)
                .map(|dir| dir.join(if cfg!(windows) { "npx.cmd" } else { "npx" }))
                .find(|candidate| candidate.is_file())
        });
        ShellEnv { npx, path }
    })
}

#[cfg(unix)]
fn login_shell_path() -> Option<OsString> {
    const MARKER: &str = "__SKILLS_DESK_PATH__";
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let output = Command::new(shell)
        .args([
            "-l",
            "-i",
            "-c",
            &format!("printf '{MARKER}%s{MARKER}' \"$PATH\""),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let start = stdout.find(MARKER)? + MARKER.len();
    let end = start + stdout[start..].find(MARKER)?;
    Some(OsString::from(&stdout[start..end]))
}

#[cfg(not(unix))]
fn login_shell_path() -> Option<OsString> {
    None
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// The JSON array in the CLI's stdout, skipping any banner printed before it.
fn extract_json(stdout: &str) -> Option<&str> {
    let start = stdout.find('[')?;
    let end = stdout.rfind(']')?;
    (end >= start).then(|| &stdout[start..=end])
}

fn parse_find(stdout: &str) -> Vec<SearchHit> {
    let mut hits: Vec<SearchHit> = Vec::new();
    for raw in strip_ansi(stdout).lines() {
        let line = raw.trim();
        if let Some(url) = line.strip_prefix('└') {
            if let Some(last) = hits.last_mut() {
                last.url = Some(url.trim().to_string());
            }
            continue;
        }
        // `owner/repo@skill 12.3K installs`
        let mut parts = line.split_whitespace();
        let (Some(package), Some(count), Some(unit)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if package.contains('/') && package.contains('@') && unit.starts_with("install") {
            hits.push(SearchHit {
                package: package.to_string(),
                installs: count.to_string(),
                url: None,
            });
        }
    }
    hits
}

pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if next.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// Front matter `description` and the Markdown body of a SKILL.md.
pub struct SkillDoc {
    pub description: Option<String>,
    pub body: String,
}

pub fn read_skill_doc(skill_dir: &Path) -> Option<SkillDoc> {
    let text = std::fs::read_to_string(skill_dir.join("SKILL.md")).ok()?;
    Some(parse_skill_doc(&text))
}

fn parse_skill_doc(text: &str) -> SkillDoc {
    let text = text.trim_start_matches('\u{feff}');
    let Some(rest) = text.strip_prefix("---") else {
        return SkillDoc {
            description: None,
            body: text.to_string(),
        };
    };
    let Some(end) = rest.find("\n---") else {
        return SkillDoc {
            description: None,
            body: text.to_string(),
        };
    };
    let front = &rest[..end];
    let body = rest[end + 4..]
        .trim_start_matches(['-', '\r', '\n'])
        .to_string();

    let mut description = None;
    let mut lines = front.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(value) = line.strip_prefix("description:") else {
            continue;
        };
        let value = value.trim();
        let mut text = if value.is_empty() || matches!(value, ">" | "|" | ">-" | "|-") {
            // Folded or literal block: gather the indented lines that follow.
            let mut block = Vec::new();
            while let Some(next) = lines.peek() {
                if next.starts_with(' ') || next.starts_with('\t') {
                    block.push(next.trim());
                    lines.next();
                } else {
                    break;
                }
            }
            block.join(" ")
        } else {
            value.to_string()
        };
        if (text.starts_with('"') && text.ends_with('"') && text.len() > 1)
            || (text.starts_with('\'') && text.ends_with('\'') && text.len() > 1)
        {
            text = text[1..text.len() - 1]
                .replace("''", "'")
                .replace("\\\"", "\"");
        }
        description = Some(text);
        break;
    }
    SkillDoc { description, body }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_find_output() {
        let out = "\nInstall with npx skills add <owner/repo@skill>\n\n\
            vercel-labs/agent-skills@vercel-react-best-practices 974.8K installs\n\
            └ https://skills.sh/vercel-labs/agent-skills/vercel-react-best-practices\n\n\
            google-labs-code/stitch-skills@react:components 50.4K installs\n\
            └ https://skills.sh/google-labs-code/stitch-skills/reactcomponents\n";
        let hits = parse_find(out);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].skill_name(), "vercel-react-best-practices");
        assert_eq!(hits[0].source(), "vercel-labs/agent-skills");
        assert_eq!(hits[0].installs, "974.8K");
        assert_eq!(
            hits[1].url.as_deref(),
            Some("https://skills.sh/google-labs-code/stitch-skills/reactcomponents")
        );
    }

    #[test]
    fn parses_list_json() {
        let json = r#"[{"name":"a","path":"/x/a","scope":"global","agents":["Claude Code"],
            "source":"o/r","sourceUrl":null,"sourceType":"github","renamedFrom":null,"status":"tracked"}]"#;
        let skills: Vec<InstalledSkill> = serde_json::from_str(json).unwrap();
        assert_eq!(
            skills[0].skills_sh_url().as_deref(),
            Some("https://skills.sh/o/r/a")
        );
    }

    #[test]
    fn parses_front_matter() {
        let doc = parse_skill_doc("---\nname: x\ndescription: 'It''s good'\n---\n\n# Body\n");
        assert_eq!(doc.description.as_deref(), Some("It's good"));
        assert_eq!(doc.body, "# Body\n");

        let folded = parse_skill_doc("---\ndescription: >\n  one\n  two\nname: y\n---\nhi");
        assert_eq!(folded.description.as_deref(), Some("one two"));
    }

    #[test]
    fn parses_check_output() {
        let out = "Checking for skill updates…\n\nFetching 3 sources…\n\
            Checking skills from source: raphaelsalaja/skills\n\
            \x20 14 new skills available from raphaelsalaja/skills: animate, bots, forms, icons, iconset, and 9 more\n\
            \x20   Tip: To install new skills, run npx skills update -g --discover\n\
            Checking skills from source: vuejs-ai/skills\n\
            \x20 1 new skill available from vuejs-ai/skills: vue-router-best-practices\n\
            Checking skills from source: acme/skills\n\
            \x20 ✗ Failed to check skills from acme/skills\n\
            ↑ copy has an update\n\
            \x20 Repository changes: https://github.com/x/y/compare/a...b\n\
            ✎ local-one has local changes\n\
            1 skill(s) can be updated; run npx skills update to install\n";
        let report = parse_check(out);
        assert_eq!(report.checked_sources, 3);
        assert_eq!(report.updates, ["copy"]);
        assert_eq!(report.modified, ["local-one"]);
        assert_eq!(report.failed_sources, ["acme/skills"]);
        assert_eq!(
            report.new_skills,
            [
                NewSkills {
                    source: "raphaelsalaja/skills".into(),
                    count: 14,
                    preview: vec![
                        "animate".into(),
                        "bots".into(),
                        "forms".into(),
                        "icons".into(),
                        "iconset".into()
                    ],
                },
                NewSkills {
                    source: "vuejs-ai/skills".into(),
                    count: 1,
                    preview: vec!["vue-router-best-practices".into()],
                },
            ]
        );
    }

    #[test]
    fn reads_use_output() {
        let out = "You are being given a Skill.\n\n<SKILL.md>\n---\nname: x\ndescription: Does x.\n---\n\n# X\n</SKILL.md>\n\nSupporting files are in /tmp/x.\n";
        let (_, md) = out.split_once("<SKILL.md>").unwrap();
        let (md, _) = md.rsplit_once("</SKILL.md>").unwrap();
        let doc = parse_skill_doc(md.trim());
        assert_eq!(doc.description.as_deref(), Some("Does x."));
        assert_eq!(doc.body.trim(), "# X");
    }

    #[test]
    fn strips_ansi() {
        assert_eq!(strip_ansi("\u{1b}[32mok\u{1b}[0m\r\n"), "ok\n");
    }
}
