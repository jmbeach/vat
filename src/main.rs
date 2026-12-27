mod agent_instructions;
mod backlog_file;
mod base32;
mod bullet;
mod cmd_block;
mod cmd_completions;
mod cmd_config;
mod cmd_done;
mod cmd_init;
mod cmd_start;
mod cmd_unblock;
mod errors;
mod file_io;
mod id_assignment;
mod item_file;
mod prefix;
mod project_config;
mod readme_template;
mod sync;
#[cfg(test)]
mod test_support;
mod title_length;
mod tombstone;
mod user_config;

use std::io::{self, IsTerminal as _, Write as _};

use clap::{Parser, Subcommand};

use crate::cmd_completions::SupportedShell;
use crate::cmd_init::{Existing, InitError, Repair};
use crate::project_config::ProjectConfig;

/// Backlog subdirectory, relative to the current working directory.
const BACKLOG_DIR: &str = "backlog";

// @spec CLI-ARG-001, CLI-ARG-002, CLI-ARG-003, CLI-HELP-001, CLI-VER-001, CLI-OUT-002
#[derive(Parser)]
#[command(
    name = "vat",
    version,
    about = "Versioned Addressable Tasks — backlog in plain markdown"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Create backlog/ or repair its vat.toml, and offer to add agent instructions
    Init {
        /// 3-char alphanumeric project prefix (prompted if omitted)
        prefix: Option<String>,
        /// Accept the default answer to every question instead of asking
        #[arg(short, long)]
        yes: bool,
        /// Add VAT instructions to AGENTS.md / CLAUDE.md without asking
        #[arg(long, conflicts_with = "no_agent_instructions")]
        agent_instructions: bool,
        /// Skip the VAT instructions without asking
        #[arg(long)]
        no_agent_instructions: bool,
    },
    /// Assign IDs, extract notes, normalize markers
    Sync,
    /// Mark a task in-progress and claim it
    Start {
        /// Task ID (e.g. foo-7k2)
        id: String,
    },
    /// Add a blocked-by marker to a task
    Block {
        /// Task to block
        id: String,
        /// Task that is blocking it
        blocker_id: String,
    },
    /// Remove the blocked-by marker from a task
    Unblock {
        /// Task ID
        id: String,
    },
    /// Complete a task and remove it from the backlog
    Done {
        /// Task ID
        id: String,
    },
    /// Read or write config values
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Generate shell completions and write them to stdout
    // @spec CMD-COMP-003
    #[command(hide = true)]
    Completions {
        /// Shell to generate completions for
        shell: SupportedShell,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Print a config value
    Get {
        #[arg(help = "Config key (user.name, project.id, or sync.max_title_length)")]
        key: String,
    },
    /// Set a config value
    Set {
        #[arg(help = "Config key (user.name, project.id, or sync.max_title_length)")]
        key: String,
        /// Value to store
        value: String,
    },
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        // @spec CMD-INIT-013, CMD-INIT-014, CMD-INIT-015, CMD-INIT-035
        Commands::Init {
            prefix,
            yes,
            agent_instructions,
            no_agent_instructions,
        } => {
            let choice = if agent_instructions {
                AgentInstructions::Add
            } else if no_agent_instructions {
                AgentInstructions::Skip
            } else {
                AgentInstructions::Ask
            };
            cmd_init(prefix, choice, yes);
        }
        Commands::Sync => cmd_sync(),
        Commands::Start { id } => cmd_start(&id),
        Commands::Block { id, blocker_id } => cmd_block(&id, &blocker_id),
        Commands::Unblock { id } => cmd_unblock(&id),
        Commands::Done { id } => cmd_done(&id),
        Commands::Config { action } => match action {
            ConfigAction::Get { key } => cmd_config_get(&key),
            ConfigAction::Set { key, value } => cmd_config_set(&key, &value),
        },
        // @spec CMD-COMP-001, CMD-COMP-002
        Commands::Completions { shell } => cmd_completions(shell),
    }
}

// @spec CMD-COMP-001, CMD-COMP-005
fn cmd_completions(shell: SupportedShell) {
    if let Err(e) = cmd_completions::run(shell) {
        // A consumer closing the pipe early (`vat completions bash | head`)
        // is normal, not an error.
        if e.kind() == io::ErrorKind::BrokenPipe {
            return;
        }
        eprintln!("error: failed to write completions: {e}");
        std::process::exit(2);
    }
}

// @spec CLI-ERR-001, CLI-ERR-002, CLI-ERR-003, CMD-EXIT-002, CMD-EXIT-003
fn fail(e: &anyhow::Error) -> ! {
    eprintln!("error: {}", render_error(e));
    std::process::exit(classify_exit_code(e));
}

fn render_error(e: &anyhow::Error) -> String {
    let mut msg = String::new();
    for cause in e.chain() {
        let text = cause.to_string();
        if msg.contains(&text) {
            continue;
        }
        if !msg.is_empty() {
            msg.push_str(": ");
        }
        msg.push_str(&text);
    }
    msg
}

fn cmd_init(prefix: Option<String>, choice: AgentInstructions, yes: bool) {
    if let Err(e) = init_project(prefix, choice, yes) {
        fail(&e);
    }
}

/// How `vat init` decides whether to add the agent-instructions section.
#[derive(Clone, Copy)]
enum AgentInstructions {
    Add,
    Skip,
    Ask,
}

// @spec CMD-INIT-001, CMD-INIT-002, CMD-INIT-003, CMD-INIT-010, CMD-INIT-013, CMD-INIT-014
// @spec CMD-INIT-017, CMD-INIT-018, CMD-INIT-021, CMD-INIT-022, CMD-INIT-033, CMD-INIT-034
// @spec CMD-INIT-035, CMD-INIT-036, CMD-INIT-037
fn init_project(
    prefix: Option<String>,
    choice: AgentInstructions,
    yes: bool,
) -> anyhow::Result<()> {
    let root = std::path::Path::new(".");
    let interactive = io::stdin().is_terminal() && io::stdout().is_terminal();
    let existing = cmd_init::find_existing(root, prefix.as_deref())?;
    let is_new = matches!(existing, Existing::Absent);
    let (config, repair) = match existing {
        Existing::Ready(config) => (config, None),
        Existing::Absent => {
            let prefix = match prefix {
                Some(prefix) => prefix,
                None if yes => return Err(InitError::NoPrefix.into()),
                None => prompt_for_prefix(),
            };
            (cmd_init::new_config(&prefix)?, None)
        }
        Existing::Repairable(repair) => {
            let (config, repair) = agree_repair(repair, yes, interactive)?;
            (config, Some(repair))
        }
    };

    // Settle every question before the first write.
    let targets = agent_instructions::targets(root)?;
    let add = !targets.is_empty()
        && match choice {
            AgentInstructions::Add => true,
            AgentInstructions::Skip => false,
            AgentInstructions::Ask => interactive && !yes && confirm_agent_instructions(&targets),
        };

    if is_new {
        cmd_init::create(root, &config)?;
    }
    if let Some(repair) = &repair {
        repair.write(&config)?;
    }
    if add {
        let section = agent_instructions::render(config.project_id(), config.max_title_length());
        for file in &targets {
            agent_instructions::append(root, file, &section)?;
        }
    }

    // Report only once everything has succeeded (CLI-ERR-002).
    if repair.is_some() {
        println!("repaired backlog/vat.toml");
    }
    let state = if is_new {
        "initialized backlog/"
    } else {
        "backlog/ already initialized"
    };
    println!("{state} with prefix {}", config.project_id());
    if add {
        for file in &targets {
            println!("added agent instructions to {file}");
        }
    } else if !targets.is_empty()
        && !interactive
        && !yes
        && matches!(choice, AgentInstructions::Ask)
    {
        eprintln!(
            "note: agent instructions not added; run vat init --agent-instructions to add them"
        );
    }
    Ok(())
}

/// Settle a repair's prefix and get the user's consent, writing nothing.
// @spec CMD-INIT-008, CMD-INIT-028, CMD-INIT-029, CMD-INIT-030, CMD-INIT-031, CMD-INIT-037
fn agree_repair(
    repair: Repair,
    yes: bool,
    interactive: bool,
) -> Result<(ProjectConfig, Repair), InitError> {
    if yes {
        let prefix = repair.prefix.as_deref().ok_or(InitError::NoPrefix)?;
        return Ok((repair.config(prefix)?, repair));
    }
    if !interactive {
        return Err(repair.needs_consent());
    }
    println!("{}", repair.problem_text());
    let prefix = repair.prefix.clone().unwrap_or_else(prompt_for_prefix);
    let config = repair.config(&prefix)?;
    // Enter accepts; end of input does not.
    let agreed = ask(&repair.prompt_text(config.project_id()))
        .is_some_and(|answer| answer.trim().is_empty() || agent_instructions::is_yes(&answer));
    if agreed {
        Ok((config, repair))
    } else {
        Err(repair.declined())
    }
}

// @spec CMD-INIT-016
fn confirm_agent_instructions(targets: &[&str]) -> bool {
    ask(&agent_instructions::prompt_text(targets))
        .is_some_and(|answer| agent_instructions::is_yes(&answer))
}

/// Print `prompt` and read one line, or `None` on end of input or a read error.
fn ask(prompt: &str) -> Option<String> {
    print!("{prompt}");
    io::stdout().flush().ok();
    let mut answer = String::new();
    match io::stdin().read_line(&mut answer) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(answer),
    }
}

fn prompt_for_prefix() -> String {
    print!("Project prefix (3 alphanumeric chars): ");
    io::stdout().flush().ok();
    let mut input = String::new();
    // A closed stdin (non-interactive: CI pipeline, `vat init < /dev/null`)
    // yields Ok(0); surface that explicitly instead of silently falling
    // through to a confusing "invalid prefix" error on the empty string.
    match io::stdin().read_line(&mut input) {
        Ok(0) | Err(_) => {
            eprintln!("error: could not read prefix from stdin; try `vat init <prefix>`");
            std::process::exit(1);
        }
        Ok(_) => {}
    }
    input.trim().to_string()
}

fn cmd_sync() {
    let backlog_dir = std::path::Path::new(BACKLOG_DIR);
    if let Err(e) = sync::run(backlog_dir) {
        fail(&e.into());
    }
}

// @spec CMD-START-001, CMD-START-002, CMD-START-003
fn cmd_start(id: &str) {
    let backlog_dir = std::path::Path::new(BACKLOG_DIR);
    match cmd_start::run(id, backlog_dir) {
        Ok(msg) => println!("{msg}"),
        Err(e) => fail(&e),
    }
}

// @spec CMD-BLOCK-001, CMD-BLOCK-002, CMD-BLOCK-003, CMD-BLOCK-004, CMD-BLOCK-005, CMD-BLOCK-006
fn cmd_block(id: &str, blocker_id: &str) {
    let backlog_dir = std::path::Path::new(BACKLOG_DIR);
    match cmd_block::run(id, blocker_id, backlog_dir) {
        Ok(msg) => println!("{msg}"),
        Err(e) => fail(&e),
    }
}

// @spec CMD-UNBLOCK-001, CMD-UNBLOCK-002
fn cmd_unblock(id: &str) {
    let backlog_dir = std::path::Path::new(BACKLOG_DIR);
    match cmd_unblock::run(id, backlog_dir) {
        Ok(msg) => println!("{msg}"),
        Err(e) => fail(&e),
    }
}

// @spec CMD-DONE-001, CMD-DONE-002, CMD-DONE-003, CMD-DONE-004, CMD-DONE-005
fn cmd_done(id: &str) {
    let backlog_dir = std::path::Path::new(BACKLOG_DIR);
    match cmd_done::run(id, backlog_dir) {
        Ok(msg) => println!("{msg}"),
        Err(e) => fail(&e),
    }
}

// @spec CMD-CFG-001, CMD-CFG-002
fn cmd_config_get(key: &str) {
    let backlog_dir = std::path::Path::new(BACKLOG_DIR);
    match cmd_config::get(key, backlog_dir) {
        Ok(Some(value)) => println!("{value}"),
        Ok(None) => {}
        Err(e) => fail(&e),
    }
}

// @spec CMD-CFG-003, CMD-CFG-004, CMD-CFG-005, CMD-CFG-006
fn cmd_config_set(key: &str, value: &str) {
    let backlog_dir = std::path::Path::new(BACKLOG_DIR);
    if let Err(e) = cmd_config::set(key, value, backlog_dir) {
        fail(&e);
    }
}

// @spec CMD-EXIT-001, CMD-EXIT-002, CMD-EXIT-003
//
// Maps an anyhow error to an exit code by searching the cause chain for known
// typed error variants. IO failures and unexpected parse failures are internal
// (exit 2); everything else that reaches the top level is user-facing (exit 1).
fn classify_exit_code(e: &anyhow::Error) -> i32 {
    e.chain().find_map(classify_cause).unwrap_or(2)
}

/// Exit code for one link of an error chain, or `None` to keep walking.
fn classify_cause(cause: &(dyn std::error::Error + 'static)) -> Option<i32> {
    use backlog_file::UnsupportedVersion;
    use errors::UserError;
    use id_assignment::IdAssignmentError;
    use item_file::ItemFileError;
    use project_config::ConfigError;
    use sync::SyncError;
    use tombstone::TombstoneError;
    use user_config::UserConfigError;

    // Matches are exhaustive on purpose: a new error variant must make an
    // explicit exit-code choice here rather than silently inheriting one.
    if let Some(ce) = cause.downcast_ref::<ConfigError>() {
        return Some(match ce {
            ConfigError::Io(_) | ConfigError::Parse(_) => 2,
            ConfigError::MissingProject
            | ConfigError::MissingProjectId
            | ConfigError::ProjectIdNotString
            | ConfigError::InvalidProjectId(_)
            | ConfigError::InvalidMaxTitleLength
            | ConfigError::NotFound(_) => 1,
        });
    }
    if let Some(ue) = cause.downcast_ref::<UserConfigError>() {
        return Some(match ue {
            UserConfigError::Io(_) | UserConfigError::Parse(_) => 2,
            UserConfigError::UserNotATable
            | UserConfigError::UserNameNotString
            | UserConfigError::UserNameEmpty
            | UserConfigError::NotFound(_)
            | UserConfigError::NoHome => 1,
        });
    }
    if let Some(te) = cause.downcast_ref::<TombstoneError>() {
        return Some(match te {
            // A genuine OS error is internal; the structural variants are all
            // user-addressable (corrupt tombstone line, or backlog/ missing or
            // shadowed by a regular file — "run `vat init`").
            TombstoneError::Io(_) => 2,
            TombstoneError::MalformedLine { .. }
            | TombstoneError::NoBacklogDir { .. }
            | TombstoneError::BacklogNotDirectory { .. } => 1,
        });
    }
    if cause.downcast_ref::<UnsupportedVersion>().is_some() {
        return Some(1);
    }
    if cause.downcast_ref::<UserError>().is_some() {
        return Some(1);
    }
    if let Some(ie) = cause.downcast_ref::<InitError>() {
        return match ie {
            InitError::UnusableBacklog { .. }
            | InitError::RepairNeedsConsent { .. }
            | InitError::PrefixMismatch(_)
            | InitError::SeveralPrefixes(_)
            | InitError::NoPrefix => Some(1),
            // `#[from]` sources: the wrapped error is the next chain link.
            InitError::InvalidPrefix(_)
            | InitError::Version(_)
            | InitError::UsedIds(_)
            | InitError::Io(_) => None,
        };
    }
    if let Some(se) = cause.downcast_ref::<SyncError>() {
        // `#[error(transparent)]` forwards `source()` past the wrapped error,
        // so the chain never yields it — classify it directly instead.
        return match se {
            SyncError::Version(v) => classify_cause(v),
            SyncError::Config(c) => classify_cause(c),
            SyncError::Tombstone(t) => classify_cause(t),
            // On-disk data the user can fix by editing backlog files.
            // @spec SYNC-LEN-007
            SyncError::NoBacklog
            | SyncError::TitleTooLong { .. }
            | SyncError::IdAssignment(IdAssignmentError::DuplicateId(_))
            | SyncError::ItemFile(ItemFileError::MissingFrontmatter | ItemFileError::Utf8(_)) => {
                Some(1)
            }
            SyncError::IdAssignment(IdAssignmentError::RetryExhausted(_))
            | SyncError::Io(_)
            | SyncError::ItemFile(ItemFileError::Io { .. } | ItemFileError::AlreadyExists(_)) => {
                Some(2)
            }
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::PathBuf;

    use super::classify_exit_code;
    use crate::backlog_file::{SUPPORTED_MAJOR, UnsupportedVersion};
    use crate::cmd_init::InitError;
    use crate::errors::UserError;
    use crate::id_assignment::IdAssignmentError;
    use crate::item_file::ItemFileError;
    use crate::prefix::PrefixError;
    use crate::project_config::ConfigError;
    use crate::sync::SyncError;
    use crate::tombstone::TombstoneError;
    use crate::user_config::UserConfigError;

    fn anyhow(e: impl std::error::Error + Send + Sync + 'static) -> anyhow::Error {
        anyhow::Error::from(e)
    }

    fn io_err() -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, "denied")
    }

    // @spec CMD-EXIT-003
    #[test]
    fn config_io_error_is_internal() {
        let e = anyhow(ConfigError::Io(io_err()));
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn config_parse_error_is_internal() {
        let e = anyhow(ConfigError::Parse("bad toml".to_owned()));
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn config_project_id_not_string_is_user() {
        let e = anyhow(ConfigError::ProjectIdNotString);
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn config_not_found_is_user() {
        let e = anyhow(ConfigError::NotFound(PathBuf::from("backlog/vat.toml")));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn config_missing_project_is_user() {
        let e = anyhow(ConfigError::MissingProject);
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn config_invalid_project_id_is_user() {
        let e = anyhow(ConfigError::InvalidProjectId(PrefixError::WrongLength {
            expected: 3,
            got: 2,
        }));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn user_config_io_error_is_internal() {
        let e = anyhow(UserConfigError::Io(io_err()));
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn user_config_parse_error_is_internal() {
        let e = anyhow(UserConfigError::Parse("bad toml".to_owned()));
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn user_config_user_not_a_table_is_user() {
        let e = anyhow(UserConfigError::UserNotATable);
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn user_config_name_not_string_is_user() {
        let e = anyhow(UserConfigError::UserNameNotString);
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn user_config_no_home_is_user() {
        let e = anyhow(UserConfigError::NoHome);
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn user_config_name_empty_is_user() {
        let e = anyhow(UserConfigError::UserNameEmpty);
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn unsupported_version_is_user() {
        let e = anyhow(UnsupportedVersion {
            found: SUPPORTED_MAJOR + 1,
            supported: SUPPORTED_MAJOR,
        });
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn user_error_is_user() {
        let e = anyhow(UserError("unknown config key: foo".to_owned()));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn unrecognized_error_defaults_to_internal() {
        let e = anyhow::anyhow!("something unexpected happened");
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-002, CMD-EXIT-003
    // context() wrapping must not hide the underlying typed variant.
    #[test]
    fn context_wrapped_io_error_is_internal() {
        let e = anyhow::Error::from(ConfigError::Io(io_err())).context("reading vat.toml");
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn context_wrapped_user_error_is_user() {
        let e = anyhow::Error::from(UserError("cannot change project.id".to_owned()))
            .context("validating");
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn tombstone_io_error_is_internal() {
        let e = anyhow(TombstoneError::Io(io_err()));
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn tombstone_malformed_line_is_user() {
        let e = anyhow(TombstoneError::MalformedLine {
            line_no: 3,
            content: "not-an-id".to_owned(),
        });
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn tombstone_no_backlog_dir_is_user() {
        let e = anyhow(TombstoneError::NoBacklogDir {
            path: PathBuf::from("backlog"),
        });
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn tombstone_backlog_not_directory_is_user() {
        let e = anyhow(TombstoneError::BacklogNotDirectory {
            path: PathBuf::from("backlog"),
        });
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn init_prefix_mismatch_is_user() {
        let e = anyhow(InitError::PrefixMismatch("abc".to_owned()));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn init_invalid_prefix_is_user() {
        let e = anyhow(InitError::InvalidPrefix(ConfigError::InvalidProjectId(
            PrefixError::WrongLength {
                expected: 3,
                got: 2,
            },
        )));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn init_io_error_is_internal() {
        let e = anyhow(InitError::Io(io_err()));
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn sync_no_backlog_is_user() {
        let e = anyhow(SyncError::NoBacklog);
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn sync_unsupported_version_is_user() {
        let e = anyhow(SyncError::Version(UnsupportedVersion {
            found: SUPPORTED_MAJOR + 1,
            supported: SUPPORTED_MAJOR,
        }));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn sync_io_error_is_internal() {
        let e = anyhow(SyncError::Io(io_err()));
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn sync_config_not_found_is_user() {
        let e = anyhow(SyncError::Config(ConfigError::NotFound(PathBuf::from(
            "backlog/vat.toml",
        ))));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn sync_tombstone_io_error_is_internal() {
        let e = anyhow(SyncError::Tombstone(TombstoneError::Io(io_err())));
        assert_eq!(classify_exit_code(&e), 2);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn sync_duplicate_id_is_user() {
        let e = anyhow(SyncError::IdAssignment(IdAssignmentError::DuplicateId(
            "foo-7k2".to_owned(),
        )));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn sync_item_file_missing_frontmatter_is_user() {
        let e = anyhow(SyncError::ItemFile(ItemFileError::MissingFrontmatter));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-002
    #[test]
    fn sync_item_file_utf8_is_user() {
        let utf8 = String::from_utf8(vec![0xff]).unwrap_err().utf8_error();
        let e = anyhow(SyncError::ItemFile(ItemFileError::Utf8(utf8)));
        assert_eq!(classify_exit_code(&e), 1);
    }

    // @spec CMD-EXIT-003
    #[test]
    fn sync_item_file_io_error_is_internal() {
        let e = anyhow(SyncError::ItemFile(ItemFileError::Io {
            path: PathBuf::from("backlog/items/foo-7k2.md"),
            source: io_err(),
        }));
        assert_eq!(classify_exit_code(&e), 2);
    }
}
