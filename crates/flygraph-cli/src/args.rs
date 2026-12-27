use crate::fail::{CliResult, Fail};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Text,
}

pub struct Invocation {
    pub dir: PathBuf,
    pub format: Format,
    pub now: Option<i64>,
    pub as_of: Option<u64>,
    pub help: bool,
    pub version: bool,
    pub command: Option<Command>,
    pub value: Option<String>,
    pub expires_at: Option<i64>,
    pub depends_on: Vec<String>,
    pub kinds: Vec<String>,
    pub exclude_kinds: Vec<String>,
}

pub enum Command {
    Init,
    Status,
    Store,
    Clock,
    VocabAdd { kind: String },
    VocabRetire { kind: String },
    VocabList,
    NodeRecord { kind: String },
    NodeLabel { node: u64, kind: String },
    NodeRetire { node: u64 },
    NodeGet { node: u64 },
    NodeList,
    NodeReady,
    NodeUnclaimed,
    NodeHistory { node: u64 },
    EdgeRecord { src: u64, dst: u64, kind: String },
    EdgeLabel { edge: u64, kind: String },
    EdgeRetire { edge: u64 },
    EdgeGet { edge: u64 },
    EdgeList,
    ClaimAcquire { node: u64, holder: String },
    ClaimTransfer { claim: u64, holder: String },
    ClaimRetire { claim: u64 },
    ClaimGet { claim: u64 },
    ClaimList,
    ClaimHistory { claim: u64 },
    EventList,
}

struct Parsed {
    dir: Option<PathBuf>,
    format: Format,
    format_set: bool,
    now: Option<i64>,
    as_of: Option<u64>,
    help: bool,
    version: bool,
    value: Option<String>,
    expires_at: Option<i64>,
    depends_on: Vec<String>,
    kinds: Vec<String>,
    exclude_kinds: Vec<String>,
    positionals: Vec<String>,
}

pub fn parse(args: &[String]) -> CliResult<Invocation> {
    let parsed = scan(args)?;
    let command = if parsed.help || parsed.version {
        None
    } else {
        Some(parse_command(&parsed)?)
    };
    Ok(Invocation {
        dir: resolve_dir(parsed.dir)?,
        format: parsed.format,
        now: parsed.now,
        as_of: parsed.as_of,
        help: parsed.help,
        version: parsed.version,
        command,
        value: parsed.value,
        expires_at: parsed.expires_at,
        depends_on: parsed.depends_on,
        kinds: parsed.kinds,
        exclude_kinds: parsed.exclude_kinds,
    })
}

fn resolve_dir(dir: Option<PathBuf>) -> CliResult<PathBuf> {
    match dir {
        Some(path) => Ok(path),
        None => match std::env::current_dir() {
            Ok(cwd) => Ok(cwd.join(".flygraph")),
            Err(_) => Err(Fail::from_core(flygraph_core::CoreError::Io { op: "cwd" })),
        },
    }
}

fn scan(args: &[String]) -> CliResult<Parsed> {
    let mut parsed = Parsed {
        dir: None,
        format: Format::Json,
        format_set: false,
        now: None,
        as_of: None,
        help: false,
        version: false,
        value: None,
        expires_at: None,
        depends_on: Vec::new(),
        kinds: Vec::new(),
        exclude_kinds: Vec::new(),
        positionals: Vec::new(),
    };
    let mut index = 0;
    let mut rest = false;
    while index < args.len() {
        index = scan_one(args, index, rest, &mut parsed)?;
        if args.get(index.saturating_sub(1)).map(String::as_str) == Some("--") {
            rest = true;
        }
    }
    Ok(parsed)
}

fn scan_one(args: &[String], index: usize, rest: bool, parsed: &mut Parsed) -> CliResult<usize> {
    let token = match args.get(index) {
        Some(token) => token.as_str(),
        None => return Ok(index + 1),
    };
    if rest || !token.starts_with('-') || token == "-" {
        parsed.positionals.push(token.to_string());
        return Ok(index + 1);
    }
    if token == "--" {
        return Ok(index + 1);
    }
    take_flag(args, index, token, parsed)
}

fn take_flag(args: &[String], index: usize, token: &str, parsed: &mut Parsed) -> CliResult<usize> {
    match token {
        "-h" | "--help" => {
            parsed.help = true;
            Ok(index + 1)
        }
        "-V" | "--version" => {
            parsed.version = true;
            Ok(index + 1)
        }
        "--dir" => take_dir(args, index, parsed),
        "--format" => take_format(args, index, parsed),
        "--now" => take_now(args, index, parsed),
        "--as-of" => take_as_of(args, index, parsed),
        "--value" => take_value(args, index, parsed),
        "--expires-at" => take_expires(args, index, parsed),
        "--depends-on" => take_depends_on(args, index, parsed),
        "--kind" => take_kind(args, index, parsed),
        "--exclude-kind" => take_exclude_kind(args, index, parsed),
        other => Err(Fail::usage("unknownFlag", other)),
    }
}

fn take_dir(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    if parsed.dir.is_some() {
        return Err(Fail::usage("repeatedFlag", "--dir"));
    }
    let value = need_value(args, index, "--dir")?;
    if value.is_empty() {
        return Err(Fail::usage("emptyDir", "--dir"));
    }
    parsed.dir = Some(PathBuf::from(value));
    Ok(index + 2)
}

fn take_format(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    if parsed.format_set {
        return Err(Fail::usage("repeatedFlag", "--format"));
    }
    parsed.format = parse_format(need_value(args, index, "--format")?)?;
    parsed.format_set = true;
    Ok(index + 2)
}

fn take_now(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    parsed.now = Some(parse_i64(need_value(args, index, "--now")?, "now")?);
    Ok(index + 2)
}

fn take_as_of(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    let value = parse_u64(need_value(args, index, "--as-of")?, "asOf")?;
    if value == 0 {
        return Err(Fail::usage("asOf", "--as-of"));
    }
    parsed.as_of = Some(value);
    Ok(index + 2)
}

fn take_value(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    parsed.value = Some(need_value(args, index, "--value")?.to_string());
    Ok(index + 2)
}

fn take_expires(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    parsed.expires_at = Some(parse_i64(
        need_value(args, index, "--expires-at")?,
        "expiresAt",
    )?);
    Ok(index + 2)
}

fn take_repeat(
    args: &[String],
    index: usize,
    flag: &str,
    empty_code: &'static str,
    dest: &mut Vec<String>,
) -> CliResult<usize> {
    let value = need_value(args, index, flag)?;
    if value.is_empty() {
        return Err(Fail::usage(empty_code, flag));
    }
    dest.push(value.to_string());
    Ok(index + 2)
}

fn take_depends_on(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    take_repeat(
        args,
        index,
        "--depends-on",
        "emptyDependsOn",
        &mut parsed.depends_on,
    )
}

fn take_kind(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    take_repeat(args, index, "--kind", "emptyKind", &mut parsed.kinds)
}

fn take_exclude_kind(args: &[String], index: usize, parsed: &mut Parsed) -> CliResult<usize> {
    take_repeat(
        args,
        index,
        "--exclude-kind",
        "emptyExcludeKind",
        &mut parsed.exclude_kinds,
    )
}

fn need_value<'a>(args: &'a [String], index: usize, flag: &str) -> CliResult<&'a str> {
    match args.get(index + 1) {
        Some(value) if is_flag_token(value) => Err(Fail::usage("missingValue", flag)),
        Some(value) => Ok(value.as_str()),
        None => Err(Fail::usage("missingValue", flag)),
    }
}

fn is_flag_token(value: &str) -> bool {
    value == "--" || value == "-h" || value == "-V" || value.starts_with("--")
}

fn parse_format(text: &str) -> CliResult<Format> {
    match text {
        "json" => Ok(Format::Json),
        "text" => Ok(Format::Text),
        _ => Err(Fail::usage("badFormat", text)),
    }
}

fn parse_u64(text: &str, code: &'static str) -> CliResult<u64> {
    text.parse::<u64>().map_err(|_| Fail::usage(code, text))
}

fn parse_i64(text: &str, code: &'static str) -> CliResult<i64> {
    text.parse::<i64>().map_err(|_| Fail::usage(code, text))
}

fn parse_command(parsed: &Parsed) -> CliResult<Command> {
    let head = match parsed.positionals.first() {
        Some(head) => head.as_str(),
        None => return Err(Fail::usage("missingCommand", "command")),
    };
    match head {
        "init" => leaf(&parsed.positionals, 1, Command::Init),
        "status" => leaf(&parsed.positionals, 1, Command::Status),
        "store" => leaf(&parsed.positionals, 1, Command::Store),
        "clock" => leaf(&parsed.positionals, 1, Command::Clock),
        "vocab" => parse_vocab(&parsed.positionals),
        "node" => parse_node(&parsed.positionals),
        "edge" => parse_edge(&parsed.positionals),
        "claim" => parse_claim(&parsed.positionals),
        "event" => parse_event(&parsed.positionals),
        other => Err(Fail::usage("unknownCommand", other)),
    }
}

fn leaf(positionals: &[String], expect: usize, command: Command) -> CliResult<Command> {
    if positionals.len() == expect {
        Ok(command)
    } else {
        Err(Fail::usage("extraArg", "command"))
    }
}

fn parse_vocab(positionals: &[String]) -> CliResult<Command> {
    match positionals.get(1).map(String::as_str) {
        Some("add") => one_text(positionals, |kind| Command::VocabAdd { kind }),
        Some("retire") => one_text(positionals, |kind| Command::VocabRetire { kind }),
        Some("list") => leaf(positionals, 2, Command::VocabList),
        Some(other) => Err(Fail::usage("unknownCommand", other)),
        None => Err(Fail::usage("missingCommand", "vocab")),
    }
}

fn parse_node(positionals: &[String]) -> CliResult<Command> {
    match positionals.get(1).map(String::as_str) {
        Some("record") => one_text(positionals, |kind| Command::NodeRecord { kind }),
        Some("label") => parse_node_label(positionals),
        Some("retire") => one_id(positionals, |node| Command::NodeRetire { node }),
        Some("get") => one_id(positionals, |node| Command::NodeGet { node }),
        Some("list") => leaf(positionals, 2, Command::NodeList),
        Some("ready") => leaf(positionals, 2, Command::NodeReady),
        Some("unclaimed") => leaf(positionals, 2, Command::NodeUnclaimed),
        Some("history") => one_id(positionals, |node| Command::NodeHistory { node }),
        Some(other) => Err(Fail::usage("unknownCommand", other)),
        None => Err(Fail::usage("missingCommand", "node")),
    }
}

fn parse_node_label(positionals: &[String]) -> CliResult<Command> {
    if positionals.len() != 4 {
        return Err(Fail::usage("missingArg", "node label"));
    }
    Ok(Command::NodeLabel {
        node: parse_u64(&positionals[2], "node")?,
        kind: positionals[3].clone(),
    })
}

fn parse_edge(positionals: &[String]) -> CliResult<Command> {
    match positionals.get(1).map(String::as_str) {
        Some("record") => parse_edge_record(positionals),
        Some("label") => parse_edge_label(positionals),
        Some("retire") => one_id(positionals, |edge| Command::EdgeRetire { edge }),
        Some("get") => one_id(positionals, |edge| Command::EdgeGet { edge }),
        Some("list") => leaf(positionals, 2, Command::EdgeList),
        Some(other) => Err(Fail::usage("unknownCommand", other)),
        None => Err(Fail::usage("missingCommand", "edge")),
    }
}

fn parse_edge_record(positionals: &[String]) -> CliResult<Command> {
    if positionals.len() != 5 {
        return Err(Fail::usage("missingArg", "edge record"));
    }
    Ok(Command::EdgeRecord {
        src: parse_u64(&positionals[2], "src")?,
        dst: parse_u64(&positionals[3], "dst")?,
        kind: positionals[4].clone(),
    })
}

fn parse_edge_label(positionals: &[String]) -> CliResult<Command> {
    if positionals.len() != 4 {
        return Err(Fail::usage("missingArg", "edge label"));
    }
    Ok(Command::EdgeLabel {
        edge: parse_u64(&positionals[2], "edge")?,
        kind: positionals[3].clone(),
    })
}

fn parse_claim(positionals: &[String]) -> CliResult<Command> {
    match positionals.get(1).map(String::as_str) {
        Some("acquire") => parse_claim_acquire(positionals),
        Some("transfer") => parse_claim_transfer(positionals),
        Some("retire") => one_id(positionals, |claim| Command::ClaimRetire { claim }),
        Some("get") => one_id(positionals, |claim| Command::ClaimGet { claim }),
        Some("list") => leaf(positionals, 2, Command::ClaimList),
        Some("history") => one_id(positionals, |claim| Command::ClaimHistory { claim }),
        Some(other) => Err(Fail::usage("unknownCommand", other)),
        None => Err(Fail::usage("missingCommand", "claim")),
    }
}

fn parse_claim_acquire(positionals: &[String]) -> CliResult<Command> {
    if positionals.len() != 4 {
        return Err(Fail::usage("missingArg", "claim acquire"));
    }
    Ok(Command::ClaimAcquire {
        node: parse_u64(&positionals[2], "node")?,
        holder: positionals[3].clone(),
    })
}

fn parse_claim_transfer(positionals: &[String]) -> CliResult<Command> {
    if positionals.len() != 4 {
        return Err(Fail::usage("missingArg", "claim transfer"));
    }
    Ok(Command::ClaimTransfer {
        claim: parse_u64(&positionals[2], "claim")?,
        holder: positionals[3].clone(),
    })
}

fn parse_event(positionals: &[String]) -> CliResult<Command> {
    match positionals.get(1).map(String::as_str) {
        Some("list") => leaf(positionals, 2, Command::EventList),
        Some(other) => Err(Fail::usage("unknownCommand", other)),
        None => Err(Fail::usage("missingCommand", "event")),
    }
}

fn one_text(positionals: &[String], make: fn(String) -> Command) -> CliResult<Command> {
    if positionals.len() != 3 {
        return Err(Fail::usage("missingArg", "text"));
    }
    Ok(make(positionals[2].clone()))
}

fn one_id(positionals: &[String], make: fn(u64) -> Command) -> CliResult<Command> {
    if positionals.len() != 3 {
        return Err(Fail::usage("missingArg", "id"));
    }
    Ok(make(parse_u64(&positionals[2], "id")?))
}

pub fn is_write(command: &Command) -> bool {
    matches!(
        command,
        Command::Init
            | Command::VocabAdd { .. }
            | Command::VocabRetire { .. }
            | Command::NodeRecord { .. }
            | Command::NodeLabel { .. }
            | Command::NodeRetire { .. }
            | Command::EdgeRecord { .. }
            | Command::EdgeLabel { .. }
            | Command::EdgeRetire { .. }
            | Command::ClaimAcquire { .. }
            | Command::ClaimTransfer { .. }
            | Command::ClaimRetire { .. }
    )
}

pub fn needs_expires(command: &Command) -> bool {
    matches!(
        command,
        Command::ClaimAcquire { .. } | Command::ClaimTransfer { .. }
    )
}

pub fn allows_value(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeRecord { .. } | Command::NodeLabel { .. }
    )
}

pub fn allows_kind(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeReady | Command::NodeList | Command::EdgeList
    )
}

pub fn allows_depends_on(command: &Command) -> bool {
    matches!(command, Command::NodeReady)
}

pub fn allows_exclude_kind(command: &Command) -> bool {
    matches!(command, Command::NodeReady)
}

pub fn help_text() -> &'static str {
    "flygraph [--dir PATH] [--format json|text] [--now MS] [--as-of ID] <command>\ninit\nstatus\nstore\nclock\nvocab add <kind>\nvocab retire <kind>\nvocab list [--as-of ID]\nnode record <kind> [--value TEXT]\nnode label <node> <kind> [--value TEXT]\nnode retire <node>\nnode get <node> [--as-of ID]\nnode list [--kind KIND] [--as-of ID]\nnode ready [--depends-on KIND] [--kind KIND] [--exclude-kind KIND] [--as-of ID]\nnode unclaimed [--as-of ID]\nnode history <node> [--as-of ID]\nedge record <src> <dst> <kind>\nedge label <edge> <kind>\nedge retire <edge>\nedge get <edge> [--as-of ID]\nedge list [--kind KIND] [--as-of ID]\nclaim acquire <node> <holder> --expires-at MS\nclaim transfer <claim> <holder> --expires-at MS\nclaim retire <claim>\nclaim get <claim> [--as-of ID]\nclaim list [--as-of ID]\nclaim history <claim> [--as-of ID]\nevent list [--as-of ID]\n"
}
