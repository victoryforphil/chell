use anyhow::{Context, Result, anyhow};
use chrono::Utc;
use clap::{Args, Parser, Subcommand, ValueEnum};
use dialoguer::{Input, theme::ColorfulTheme};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

mod picker;
mod tui_arg_select;
mod ui;

use tui_arg_select::{ArgSelectOption, RequiredArgSelectConfig, select_required_arg};
use ui::{
    ActionLine, Panel, RenderMode, SummaryFooter, Tone, default_stdout_context, render_table,
};

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut state = AppState::load()?;

    match cli.command {
        Commands::Spawn(args) => handle_spawn(args, &mut state, cli.format),
        Commands::List(args) => handle_list(args, &state, cli.format),
        Commands::Kill(args) => handle_kill(args, &mut state, cli.format),
        Commands::Hosts { command } => handle_hosts(command, &mut state, cli.format),
        Commands::Templates { command } => handle_templates(command, &mut state, cli.format),
        Commands::Config { command } => handle_config(command, &mut state, cli.format),
    }
}

#[derive(Parser)]
#[command(
    name = "chell",
    version,
    about = "SSH port-forward manager backed by tmux"
)]
struct Cli {
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Auto)]
    format: OutputFormat,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum OutputFormat {
    Auto,
    Pretty,
    Table,
}

#[derive(Subcommand)]
enum Commands {
    Spawn(SpawnArgs),
    List(ListArgs),
    Kill(KillArgs),
    Hosts {
        #[command(subcommand)]
        command: HostCommands,
    },
    Templates {
        #[command(subcommand)]
        command: TemplateCommands,
    },
    Config {
        #[command(subcommand)]
        command: ConfigCommands,
    },
}

#[derive(Args)]
struct SpawnArgs {
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    ports: Option<String>,
    #[arg(long)]
    template: Option<String>,
    #[arg(long)]
    name: Option<String>,
}

#[derive(Args)]
struct ListArgs {
    #[arg(long, help = "Include stopped historical sessions")]
    all: bool,
}

#[derive(Args)]
struct KillArgs {
    #[arg(long, help = "Kill every running chell-managed session")]
    all: bool,
    #[arg(help = "Session id, partial id, or tmux session name")]
    targets: Vec<String>,
}

#[derive(Subcommand)]
enum HostCommands {
    List,
    Add {
        #[arg(long)]
        name: String,
        #[arg(long)]
        host: String,
    },
    Remove {
        value: String,
    },
}

#[derive(Subcommand)]
enum TemplateCommands {
    List,
    Add {
        #[arg(long)]
        name: String,
        #[arg(
            long,
            help = "Comma-separated ports; accepts 5432 or 15432:5432 or 15432:5432:127.0.0.1"
        )]
        ports: String,
    },
    Remove {
        name: String,
    },
}

#[derive(Subcommand)]
enum ConfigCommands {
    Init,
    Show,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ConfigFile {
    #[serde(default = "default_prefix")]
    session_prefix: String,
    #[serde(default)]
    known_hosts: Vec<HostEntry>,
    #[serde(default)]
    port_templates: Vec<PortTemplate>,
    #[serde(default)]
    default_ssh_args: Vec<String>,
}

impl Default for ConfigFile {
    fn default() -> Self {
        Self {
            session_prefix: default_prefix(),
            known_hosts: Vec::new(),
            port_templates: Vec::new(),
            default_ssh_args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HostEntry {
    name: String,
    host: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PortTemplate {
    name: String,
    ports: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct HistoryFile {
    last_host: Option<String>,
    #[serde(default)]
    last_ports: Vec<String>,
    #[serde(default)]
    host_stats: Vec<HostStat>,
    #[serde(default)]
    runs: Vec<RunRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HostStat {
    host: String,
    last_used: String,
    count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RunRecord {
    id: String,
    session_name: String,
    host: String,
    ports: Vec<String>,
    started_at: String,
    stopped_at: Option<String>,
}

#[derive(Debug, Clone)]
struct PortForward {
    local: u16,
    remote: u16,
    remote_host: String,
}

#[derive(Debug)]
struct AppState {
    config_dir: PathBuf,
    config_path: PathBuf,
    history_path: PathBuf,
    config: ConfigFile,
    history: HistoryFile,
}

impl AppState {
    fn load() -> Result<Self> {
        let home = dirs::home_dir().ok_or_else(|| anyhow!("Could not resolve home directory"))?;
        let config_dir = home.join(".chell");
        let config_path = config_dir.join("config.toml");
        let history_path = config_dir.join("history.toml");

        fs::create_dir_all(&config_dir)
            .with_context(|| format!("Failed creating {}", config_dir.display()))?;

        let config = read_toml_or_default::<ConfigFile>(&config_path)?;
        let history = read_toml_or_default::<HistoryFile>(&history_path)?;

        Ok(Self {
            config_dir,
            config_path,
            history_path,
            config,
            history,
        })
    }

    fn save_config(&self) -> Result<()> {
        write_toml(&self.config_path, &self.config)
    }

    fn save_history(&self) -> Result<()> {
        write_toml(&self.history_path, &self.history)
    }

    fn save_all(&self) -> Result<()> {
        self.save_config()?;
        self.save_history()
    }
}

fn read_toml_or_default<T>(path: &PathBuf) -> Result<T>
where
    T: for<'de> Deserialize<'de> + Default,
{
    if !path.exists() {
        return Ok(T::default());
    }
    let raw =
        fs::read_to_string(path).with_context(|| format!("Failed reading {}", path.display()))?;
    let parsed = toml::from_str::<T>(&raw)
        .with_context(|| format!("Failed parsing TOML from {}", path.display()))?;
    Ok(parsed)
}

fn write_toml<T>(path: &PathBuf, value: &T) -> Result<()>
where
    T: Serialize,
{
    let rendered = toml::to_string_pretty(value)?;
    fs::write(path, rendered).with_context(|| format!("Failed writing {}", path.display()))
}

fn default_prefix() -> String {
    "chell-fwd".to_string()
}

fn handle_spawn(args: SpawnArgs, state: &mut AppState, format: OutputFormat) -> Result<()> {
    ensure_tmux_available()?;

    let host = resolve_host(&args, state)?;
    let forwards = resolve_ports(&args, state)?;
    if forwards.is_empty() {
        return Err(anyhow!("No ports selected"));
    }

    let started_at = timestamp();
    let id = Utc::now().format("%Y%m%d%H%M%S").to_string();
    let session_name = build_session_name(
        &state.config.session_prefix,
        args.name.as_deref(),
        &host,
        &id,
    );

    let mut ssh_args: Vec<String> = vec![
        "-N".to_string(),
        "-o".to_string(),
        "ExitOnForwardFailure=yes".to_string(),
    ];
    ssh_args.extend(state.config.default_ssh_args.iter().cloned());
    for forward in &forwards {
        ssh_args.push("-L".to_string());
        ssh_args.push(forward.to_ssh_spec());
    }
    ssh_args.push(host.clone());

    let ssh_command = shell_join(std::iter::once("ssh").chain(ssh_args.iter().map(|s| s.as_str())));

    let output = Command::new("tmux")
        .arg("new-session")
        .arg("-d")
        .arg("-s")
        .arg(&session_name)
        .arg(&ssh_command)
        .output()
        .context("Failed to start tmux session")?;

    if !output.status.success() {
        return Err(anyhow!(
            "tmux failed to spawn session: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    let ports_as_tokens = forwards
        .iter()
        .map(PortForward::to_token)
        .collect::<Vec<_>>();
    state.history.last_host = Some(host.clone());
    state.history.last_ports = ports_as_tokens.clone();
    upsert_host_stat(&mut state.history, &host, &started_at);
    state.history.runs.push(RunRecord {
        id: id.clone(),
        session_name: session_name.clone(),
        host: host.clone(),
        ports: ports_as_tokens,
        started_at,
        stopped_at: None,
    });
    state.save_history()?;

    let rows = vec![
        vec!["session".to_string(), session_name],
        vec!["host".to_string(), host],
        vec![
            "ports".to_string(),
            forwards
                .iter()
                .map(PortForward::to_token)
                .collect::<Vec<_>>()
                .join(","),
        ],
        vec![
            "status".to_string(),
            "running in tmux background".to_string(),
        ],
    ];
    print_table_or_card(
        "SPAWN",
        "SSH forwarding started",
        Tone::Success,
        "Forward Session",
        &["Field", "Value"],
        &rows,
        format,
        Some("Use `chell list` to inspect active sessions"),
    );
    Ok(())
}

fn handle_list(args: ListArgs, state: &AppState, format: OutputFormat) -> Result<()> {
    ensure_tmux_available()?;
    let running = tmux_sessions_by_prefix(&state.config.session_prefix)?;

    let mut runs = state.history.runs.clone();
    runs.sort_by(|a, b| b.started_at.cmp(&a.started_at));

    let mut rows: Vec<Vec<String>> = Vec::new();
    for run in runs {
        let is_running = running.contains(&run.session_name);
        if !args.all && !is_running {
            continue;
        }
        let status = if is_running {
            "running"
        } else if run.stopped_at.is_some() {
            "stopped"
        } else {
            "unknown"
        };
        rows.push(vec![
            run.id,
            run.session_name,
            status.to_string(),
            run.host,
            run.ports.join(","),
        ]);
    }

    for live in running {
        let known = state.history.runs.iter().any(|r| r.session_name == live);
        if !known {
            rows.push(vec![
                "(external)".to_string(),
                live,
                "running".to_string(),
                "-".to_string(),
                "-".to_string(),
            ]);
        }
    }

    if rows.is_empty() {
        let msg = if args.all {
            "No historical sessions found."
        } else {
            "No running sessions. Use `chell list --all` for history."
        };
        print_notice("LIST", "Session inventory", Tone::Info, msg, format);
    } else {
        print_table_or_card(
            "LIST",
            "Session inventory",
            Tone::Info,
            "Forward Sessions",
            &["Run ID", "Session", "Status", "Host", "Ports"],
            &rows,
            format,
            Some("Columns: run-id | tmux-session | status | host | ports"),
        );
    }

    Ok(())
}

fn handle_kill(args: KillArgs, state: &mut AppState, format: OutputFormat) -> Result<()> {
    ensure_tmux_available()?;
    let running = tmux_sessions_by_prefix(&state.config.session_prefix)?;

    let targets = if args.all {
        running
    } else {
        if args.targets.is_empty() {
            return Err(anyhow!("Provide one or more targets, or use --all"));
        }
        resolve_kill_targets(&args.targets, &running, &state.history)
    };

    if targets.is_empty() {
        print_notice(
            "KILL",
            "No matching sessions",
            Tone::Warning,
            "Nothing to kill.",
            format,
        );
        return Ok(());
    }

    let now = timestamp();
    let mut killed = Vec::new();
    let mut failed: Vec<(String, String)> = Vec::new();
    for session in &targets {
        let output = Command::new("tmux")
            .arg("kill-session")
            .arg("-t")
            .arg(session)
            .output()
            .with_context(|| format!("Failed killing tmux session {}", session))?;

        if output.status.success() {
            killed.push(session.clone());
            if let Some(run) = state
                .history
                .runs
                .iter_mut()
                .rev()
                .find(|r| r.session_name == *session && r.stopped_at.is_none())
            {
                run.stopped_at = Some(now.clone());
            }
        } else {
            failed.push((
                session.clone(),
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            ));
        }
    }

    state.save_history()?;
    let mut rows: Vec<Vec<String>> = Vec::new();
    for session in &killed {
        rows.push(vec!["killed".to_string(), session.clone(), String::new()]);
    }
    for (session, detail) in &failed {
        rows.push(vec!["failed".to_string(), session.clone(), detail.clone()]);
    }
    print_table_or_card(
        "KILL",
        "Kill operation completed",
        if failed.is_empty() {
            Tone::Success
        } else if killed.is_empty() {
            Tone::Error
        } else {
            Tone::Warning
        },
        "Kill Result",
        &["Status", "Session", "Details"],
        &rows,
        format,
        Some("Use `chell list` to verify running sessions"),
    );
    Ok(())
}

fn handle_hosts(command: HostCommands, state: &mut AppState, format: OutputFormat) -> Result<()> {
    match command {
        HostCommands::List => {
            let mut hosts = ranked_hosts(state);
            if hosts.is_empty() {
                print_notice(
                    "HOSTS",
                    "Host inventory",
                    Tone::Info,
                    "No hosts configured or used yet.",
                    format,
                );
                return Ok(());
            }
            hosts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let rows = hosts
                .into_iter()
                .map(|(host, score, label)| vec![host, score.to_string(), label])
                .collect::<Vec<_>>();
            print_table_or_card(
                "HOSTS",
                "Host inventory",
                Tone::Info,
                "Known Hosts",
                &["Host", "Score", "Source"],
                &rows,
                format,
                Some("Ordered by recency, then usage count"),
            );
        }
        HostCommands::Add { name, host } => {
            if let Some(entry) = state.config.known_hosts.iter_mut().find(|h| h.name == name) {
                entry.host = host.clone();
            } else {
                state.config.known_hosts.push(HostEntry {
                    name: name.clone(),
                    host: host.clone(),
                });
            }
            state.save_config()?;
            let rows = vec![
                vec!["name".to_string(), name],
                vec!["host".to_string(), host],
            ];
            print_table_or_card(
                "HOSTS",
                "Host saved",
                Tone::Success,
                "Host Entry",
                &["Field", "Value"],
                &rows,
                format,
                None,
            );
        }
        HostCommands::Remove { value } => {
            let before = state.config.known_hosts.len();
            state
                .config
                .known_hosts
                .retain(|h| h.name != value && h.host != value);
            if before == state.config.known_hosts.len() {
                print_notice(
                    "HOSTS",
                    "No matching host",
                    Tone::Warning,
                    &format!("No host matched {value}"),
                    format,
                );
            } else {
                state.save_config()?;
                let rows = vec![vec!["removed".to_string(), value]];
                print_table_or_card(
                    "HOSTS",
                    "Host removed",
                    Tone::Success,
                    "Host Entry",
                    &["Status", "Value"],
                    &rows,
                    format,
                    None,
                );
            }
        }
    }

    Ok(())
}

fn handle_templates(
    command: TemplateCommands,
    state: &mut AppState,
    format: OutputFormat,
) -> Result<()> {
    match command {
        TemplateCommands::List => {
            if state.config.port_templates.is_empty() {
                print_notice(
                    "TEMPL",
                    "Template inventory",
                    Tone::Info,
                    "No templates configured.",
                    format,
                );
                return Ok(());
            }
            let rows = state
                .config
                .port_templates
                .iter()
                .map(|template| vec![template.name.clone(), template.ports.join(",")])
                .collect::<Vec<_>>();
            print_table_or_card(
                "TEMPL",
                "Template inventory",
                Tone::Info,
                "Port Templates",
                &["Template", "Ports"],
                &rows,
                format,
                None,
            );
        }
        TemplateCommands::Add { name, ports } => {
            let parsed = parse_ports_csv(&ports)?;
            let canon = parsed.iter().map(PortForward::to_token).collect::<Vec<_>>();

            if let Some(existing) = state
                .config
                .port_templates
                .iter_mut()
                .find(|template| template.name == name)
            {
                existing.ports = canon.clone();
            } else {
                state.config.port_templates.push(PortTemplate {
                    name: name.clone(),
                    ports: canon.clone(),
                });
            }

            state.save_config()?;
            let rows = vec![
                vec!["name".to_string(), name],
                vec!["ports".to_string(), canon.join(",")],
            ];
            print_table_or_card(
                "TEMPL",
                "Template saved",
                Tone::Success,
                "Port Template",
                &["Field", "Value"],
                &rows,
                format,
                None,
            );
        }
        TemplateCommands::Remove { name } => {
            let before = state.config.port_templates.len();
            state.config.port_templates.retain(|t| t.name != name);
            if before == state.config.port_templates.len() {
                print_notice(
                    "TEMPL",
                    "No matching template",
                    Tone::Warning,
                    &format!("No template named {name}"),
                    format,
                );
            } else {
                state.save_config()?;
                let rows = vec![vec!["removed".to_string(), name]];
                print_table_or_card(
                    "TEMPL",
                    "Template removed",
                    Tone::Success,
                    "Port Template",
                    &["Status", "Value"],
                    &rows,
                    format,
                    None,
                );
            }
        }
    }

    Ok(())
}

fn handle_config(
    command: ConfigCommands,
    state: &mut AppState,
    format: OutputFormat,
) -> Result<()> {
    match command {
        ConfigCommands::Init => {
            state.save_all()?;
            let rows = vec![vec![
                "initialized".to_string(),
                state.config_dir.display().to_string(),
            ]];
            print_table_or_card(
                "CONFIG",
                "Configuration initialized",
                Tone::Success,
                "Config",
                &["Status", "Path"],
                &rows,
                format,
                None,
            );
        }
        ConfigCommands::Show => {
            let rows = vec![
                vec![
                    "config_dir".to_string(),
                    state.config_dir.display().to_string(),
                ],
                vec![
                    "config_file".to_string(),
                    state.config_path.display().to_string(),
                ],
                vec![
                    "history_file".to_string(),
                    state.history_path.display().to_string(),
                ],
                vec![
                    "session_prefix".to_string(),
                    state.config.session_prefix.clone(),
                ],
                vec![
                    "known_hosts".to_string(),
                    state.config.known_hosts.len().to_string(),
                ],
                vec![
                    "port_templates".to_string(),
                    state.config.port_templates.len().to_string(),
                ],
                vec![
                    "historical_runs".to_string(),
                    state.history.runs.len().to_string(),
                ],
            ];
            print_table_or_card(
                "CONFIG",
                "Configuration snapshot",
                Tone::Info,
                "Config",
                &["Field", "Value"],
                &rows,
                format,
                None,
            );
        }
    }
    Ok(())
}

fn resolve_host(args: &SpawnArgs, state: &AppState) -> Result<String> {
    if let Some(host) = &args.host {
        return Ok(host.clone());
    }

    let ranked = ranked_hosts(state);
    let mut options = Vec::new();

    for (host, score, label) in ranked {
        options.push(ArgSelectOption::new(format!("{} [{}]", label, score), host));
    }
    options.push(ArgSelectOption::new("Custom host...", "__custom__"));

    let selected = select_required_arg(
        RequiredArgSelectConfig::new("host", "Select SSH host", "chell spawn --host user@server")
            .with_cancelled_message("host selection cancelled"),
        options,
    )?;

    if selected == "__custom__" {
        let theme = ColorfulTheme::default();
        let input = Input::<String>::with_theme(&theme)
            .with_prompt("SSH host (example: user@server)")
            .interact_text()
            .context("Host input cancelled")?;
        return Ok(input);
    }

    Ok(selected)
}

fn resolve_ports(args: &SpawnArgs, state: &AppState) -> Result<Vec<PortForward>> {
    if let Some(raw) = &args.ports {
        return parse_ports_csv(raw);
    }

    if let Some(template_name) = &args.template {
        let template = state
            .config
            .port_templates
            .iter()
            .find(|template| template.name == *template_name)
            .ok_or_else(|| anyhow!("Template not found: {}", template_name))?;
        return parse_port_tokens(&template.ports);
    }

    let mut values: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut options = Vec::new();

    if !state.history.last_ports.is_empty() {
        let key = "__last__".to_string();
        options.push(ArgSelectOption::new(
            format!("Last used ({})", state.history.last_ports.join(",")),
            key.clone(),
        ));
        values.insert(key, state.history.last_ports.clone());
    }

    for (idx, template) in state.config.port_templates.iter().enumerate() {
        let key = format!("__template_{idx}__");
        options.push(ArgSelectOption::new(
            format!("Template {} ({})", template.name, template.ports.join(",")),
            key.clone(),
        ));
        values.insert(key, template.ports.clone());
    }

    options.push(ArgSelectOption::new("Custom ports...", "__custom__"));

    let selected = select_required_arg(
        RequiredArgSelectConfig::new(
            "ports",
            "Select port set",
            "chell spawn --ports 5432,15432:5432",
        )
        .with_cancelled_message("port selection cancelled"),
        options,
    )?;

    if let Some(tokens) = values.get(&selected) {
        return parse_port_tokens(tokens);
    }

    let theme = ColorfulTheme::default();
    let default_value = if state.history.last_ports.is_empty() {
        String::new()
    } else {
        state.history.last_ports.join(",")
    };
    let raw = Input::<String>::with_theme(&theme)
        .with_prompt("Ports")
        .with_initial_text(default_value)
        .interact_text()
        .context("Ports input cancelled")?;
    parse_ports_csv(&raw)
}

fn parse_ports_csv(raw: &str) -> Result<Vec<PortForward>> {
    let mut forwards = Vec::new();
    for token in raw.split(',') {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        forwards.push(parse_port_token(trimmed)?);
    }
    if forwards.is_empty() {
        return Err(anyhow!("No ports found in input"));
    }
    Ok(forwards)
}

fn parse_port_tokens(tokens: &[String]) -> Result<Vec<PortForward>> {
    let mut forwards = Vec::new();
    for token in tokens {
        forwards.push(parse_port_token(token)?);
    }
    if forwards.is_empty() {
        return Err(anyhow!("No ports found"));
    }
    Ok(forwards)
}

fn parse_port_token(token: &str) -> Result<PortForward> {
    let parts = token.split(':').collect::<Vec<_>>();
    match parts.len() {
        1 => {
            let port = parse_u16(parts[0], token)?;
            Ok(PortForward {
                local: port,
                remote: port,
                remote_host: "127.0.0.1".to_string(),
            })
        }
        2 => {
            let local = parse_u16(parts[0], token)?;
            let remote = parse_u16(parts[1], token)?;
            Ok(PortForward {
                local,
                remote,
                remote_host: "127.0.0.1".to_string(),
            })
        }
        3 => {
            let local = parse_u16(parts[0], token)?;
            let remote = parse_u16(parts[1], token)?;
            let remote_host = parts[2].trim();
            if remote_host.is_empty() {
                return Err(anyhow!("Invalid port mapping {}", token));
            }
            Ok(PortForward {
                local,
                remote,
                remote_host: remote_host.to_string(),
            })
        }
        _ => Err(anyhow!(
            "Invalid port mapping {} (expected PORT, LOCAL:REMOTE, or LOCAL:REMOTE:HOST)",
            token
        )),
    }
}

fn parse_u16(raw: &str, token: &str) -> Result<u16> {
    raw.trim()
        .parse::<u16>()
        .with_context(|| format!("Invalid port '{}' in mapping {}", raw, token))
}

impl PortForward {
    fn to_ssh_spec(&self) -> String {
        format!("{}:{}:{}", self.local, self.remote_host, self.remote)
    }

    fn to_token(&self) -> String {
        if (self.remote_host == "127.0.0.1" || self.remote_host == "localhost")
            && self.local == self.remote
        {
            self.local.to_string()
        } else if self.remote_host == "127.0.0.1" || self.remote_host == "localhost" {
            format!("{}:{}", self.local, self.remote)
        } else {
            format!("{}:{}:{}", self.local, self.remote, self.remote_host)
        }
    }
}

fn ranked_hosts(state: &AppState) -> Vec<(String, u64, String)> {
    let mut rows: Vec<(String, u64, String, String)> = Vec::new();

    for known in &state.config.known_hosts {
        let score = state
            .history
            .host_stats
            .iter()
            .find(|stat| stat.host == known.host)
            .map(|stat| stat.count)
            .unwrap_or(0);
        let last_used = state
            .history
            .host_stats
            .iter()
            .find(|stat| stat.host == known.host)
            .map(|stat| stat.last_used.clone())
            .unwrap_or_default();
        rows.push((
            known.host.clone(),
            score,
            format!("{} ({})", known.name, known.host),
            last_used,
        ));
    }

    for stat in &state.history.host_stats {
        if rows.iter().any(|existing| existing.0 == stat.host) {
            continue;
        }
        rows.push((
            stat.host.clone(),
            stat.count,
            format!("{} (history)", stat.host),
            stat.last_used.clone(),
        ));
    }

    for host in ssh_config_hosts() {
        if rows.iter().any(|existing| existing.0 == host) {
            continue;
        }
        rows.push((
            host.clone(),
            0,
            format!("{} (ssh config)", host),
            String::new(),
        ));
    }

    rows.sort_by(|a, b| {
        b.3.cmp(&a.3)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.0.cmp(&b.0))
    });
    rows.into_iter()
        .map(|(host, score, label, _)| (host, score, label))
        .collect()
}

fn ssh_config_hosts() -> Vec<String> {
    let home = match dirs::home_dir() {
        Some(path) => path,
        None => return Vec::new(),
    };

    let ssh_config = home.join(".ssh").join("config");
    let raw = match fs::read_to_string(&ssh_config) {
        Ok(value) => value,
        Err(_) => return Vec::new(),
    };

    parse_ssh_config_hosts(&raw)
}

fn parse_ssh_config_hosts(raw: &str) -> Vec<String> {
    let mut hosts = Vec::new();
    let mut seen = HashSet::new();

    for line in raw.lines() {
        let stripped = strip_inline_comment(line).trim();
        if stripped.is_empty() {
            continue;
        }

        let Some((key, value)) = split_once_whitespace(stripped) else {
            continue;
        };

        if !key.eq_ignore_ascii_case("host") {
            continue;
        }

        for token in value.split_whitespace() {
            let host = token.trim();
            if host.is_empty()
                || host == "*"
                || host.starts_with('!')
                || host.contains('*')
                || host.contains('?')
            {
                continue;
            }

            let owned = host.to_string();
            if seen.insert(owned.clone()) {
                hosts.push(owned);
            }
        }
    }

    hosts
}

fn strip_inline_comment(line: &str) -> &str {
    line.split('#').next().unwrap_or("")
}

fn split_once_whitespace(line: &str) -> Option<(&str, &str)> {
    let idx = line.find(char::is_whitespace)?;
    let key = &line[..idx];
    let value = line[idx..].trim();
    Some((key, value))
}

fn upsert_host_stat(history: &mut HistoryFile, host: &str, now: &str) {
    if let Some(stat) = history.host_stats.iter_mut().find(|stat| stat.host == host) {
        stat.count += 1;
        stat.last_used = now.to_string();
    } else {
        history.host_stats.push(HostStat {
            host: host.to_string(),
            last_used: now.to_string(),
            count: 1,
        });
    }
}

fn resolve_kill_targets(
    targets: &[String],
    running: &HashSet<String>,
    history: &HistoryFile,
) -> HashSet<String> {
    let mut resolved = HashSet::new();

    for raw in targets {
        if running.contains(raw) {
            resolved.insert(raw.clone());
            continue;
        }

        let match_by_id = history
            .runs
            .iter()
            .rev()
            .find(|run| run.id == *raw || run.id.starts_with(raw) || run.session_name == *raw)
            .map(|run| run.session_name.clone());

        if let Some(session_name) = match_by_id {
            if running.contains(&session_name) {
                resolved.insert(session_name);
            }
        }
    }

    resolved
}

fn ensure_tmux_available() -> Result<()> {
    let output = Command::new("tmux")
        .arg("-V")
        .output()
        .context("tmux not found in PATH")?;
    if output.status.success() {
        Ok(())
    } else {
        Err(anyhow!("tmux is installed but not functional"))
    }
}

fn tmux_sessions_by_prefix(prefix: &str) -> Result<HashSet<String>> {
    let output = Command::new("tmux")
        .arg("list-sessions")
        .arg("-F")
        .arg("#{session_name}")
        .output()
        .context("Failed listing tmux sessions")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if stderr.contains("no server running") {
            return Ok(HashSet::new());
        }
        return Err(anyhow!("tmux list-sessions failed: {}", stderr.trim()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let sessions = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && line.starts_with(prefix))
        .map(ToOwned::to_owned)
        .collect::<HashSet<_>>();

    Ok(sessions)
}

fn build_session_name(prefix: &str, requested_name: Option<&str>, host: &str, id: &str) -> String {
    let base = requested_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| host.to_string());

    let slug = slugify(&base);
    let suffix = id
        .chars()
        .rev()
        .take(6)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>();
    format!("{}-{}-{}", slugify(prefix), slug, suffix)
}

fn slugify(raw: &str) -> String {
    let mut output = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            output.push(ch.to_ascii_lowercase());
        } else {
            output.push('-');
        }
    }
    while output.contains("--") {
        output = output.replace("--", "-");
    }
    output.trim_matches('-').to_string()
}

fn shell_join<'a, I>(args: I) -> String
where
    I: IntoIterator<Item = &'a str>,
{
    args.into_iter()
        .map(shell_escape)
        .collect::<Vec<_>>()
        .join(" ")
}

fn shell_escape(value: &str) -> String {
    if value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "-._/:@".contains(ch))
    {
        return value.to_string();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn output_prefers_pretty(format: OutputFormat) -> bool {
    match format {
        OutputFormat::Pretty => true,
        OutputFormat::Table => false,
        OutputFormat::Auto => matches!(default_stdout_context().mode, RenderMode::Ansi),
    }
}

fn print_notice(
    action: &str,
    action_message: &str,
    tone: Tone,
    message: &str,
    format: OutputFormat,
) {
    if output_prefers_pretty(format) {
        print_card(
            action,
            action_message,
            tone,
            action_message,
            message.to_string(),
            None,
        );
    } else {
        println!("{message}");
    }
}

fn print_table_or_card(
    action: &str,
    action_message: &str,
    tone: Tone,
    title: &str,
    headers: &[&str],
    rows: &[Vec<String>],
    format: OutputFormat,
    summary: Option<&str>,
) {
    let context = default_stdout_context();
    let table = render_table(headers, rows, &context);

    if output_prefers_pretty(format) {
        print_card(action, action_message, tone, title, table, summary);
    } else {
        println!("{table}");
        if let Some(summary_text) = summary {
            println!("Summary: {summary_text}");
        }
    }
}

fn print_card(
    action: &str,
    action_message: &str,
    tone: Tone,
    title: &str,
    body: String,
    summary: Option<&str>,
) {
    let context = default_stdout_context();
    let action_line = ActionLine::new(action, action_message, tone).render(&context);
    let panel = Panel::new(body)
        .with_title(title)
        .with_tone(tone)
        .render(&context);
    if let Some(summary_text) = summary {
        let footer = SummaryFooter::new(summary_text).render(&context);
        println!("{action_line}\n\n{panel}\n\n{footer}");
    } else {
        println!("{action_line}\n\n{panel}");
    }
}

fn timestamp() -> String {
    Utc::now().to_rfc3339()
}
