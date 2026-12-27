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
    pub help_topic: Vec<String>,
    pub command: Option<Command>,
    pub value: Option<String>,
    pub expires_at: Option<i64>,
    pub ttl_ms: Option<u64>,
    pub depends_on: Vec<String>,
    pub kinds: Vec<String>,
    pub exclude_kinds: Vec<String>,
    pub limit: Option<usize>,
    pub tail: Option<usize>,
    pub ids_only: bool,
    pub strict: bool,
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
    EdgeHistory { edge: u64 },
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
    ttl_ms: Option<u64>,
    depends_on: Vec<String>,
    kinds: Vec<String>,
    exclude_kinds: Vec<String>,
    limit: Option<usize>,
    tail: Option<usize>,
    ids_only: bool,
    strict: bool,
    positionals: Vec<String>,
}

pub fn parse(args: &[String]) -> CliResult<Invocation> {
    let parsed = scan(args)?;
    let help_topic = help_topic(&parsed)?;
    let help = parsed.help || help_topic.is_some();
    let command = if help || parsed.version {
        None
    } else {
        Some(parse_command(&parsed)?)
    };
    let dir = if help || parsed.version {
        parsed.dir.unwrap_or_default()
    } else {
        resolve_dir(parsed.dir)?
    };
    Ok(Invocation {
        dir,
        format: parsed.format,
        now: parsed.now,
        as_of: parsed.as_of,
        help,
        version: parsed.version,
        help_topic: help_topic.unwrap_or_default(),
        command,
        value: parsed.value,
        expires_at: parsed.expires_at,
        ttl_ms: parsed.ttl_ms,
        depends_on: parsed.depends_on,
        kinds: parsed.kinds,
        exclude_kinds: parsed.exclude_kinds,
        limit: parsed.limit,
        tail: parsed.tail,
        ids_only: parsed.ids_only,
        strict: parsed.strict,
    })
}

fn help_topic(parsed: &Parsed) -> CliResult<Option<Vec<String>>> {
    if parsed.positionals.first().map(String::as_str) == Some("help") {
        let topic: Vec<String> = parsed.positionals.iter().skip(1).cloned().collect();
        check_help_topic(&topic)?;
        return Ok(Some(topic));
    }
    if parsed.help {
        return Ok(Some(recognized_help_topic(&parsed.positionals)));
    }
    Ok(None)
}

fn recognized_help_topic(positionals: &[String]) -> Vec<String> {
    match positionals {
        [] => Vec::new(),
        [group] if known_group(group) || known_leaf(group) => vec![group.clone()],
        [group, sub] if known_subcommand(group, sub) => vec![group.clone(), sub.clone()],
        [group, ..] if known_group(group) || known_leaf(group) => vec![group.clone()],
        _ => Vec::new(),
    }
}

fn check_help_topic(topic: &[String]) -> CliResult<()> {
    match topic {
        [] => Ok(()),
        [group] if known_group(group) || known_leaf(group) => Ok(()),
        [group, sub] if known_subcommand(group, sub) => Ok(()),
        [group, sub, ..] if known_group(group) => Err(Fail::usage_hint(
            "unknownCommand",
            sub,
            hint_for_topic(topic),
        )),
        [other, ..] => Err(Fail::usage_hint(
            "unknownCommand",
            other,
            hint_for_topic(topic),
        )),
    }
}

fn known_leaf(name: &str) -> bool {
    matches!(name, "init" | "status" | "store" | "clock")
}

fn known_group(name: &str) -> bool {
    matches!(name, "vocab" | "node" | "edge" | "claim" | "event")
}

fn known_subcommand(group: &str, sub: &str) -> bool {
    match group {
        "vocab" => matches!(sub, "add" | "retire" | "list"),
        "node" => matches!(
            sub,
            "record" | "label" | "retire" | "get" | "list" | "ready" | "unclaimed" | "history"
        ),
        "edge" => matches!(
            sub,
            "record" | "label" | "retire" | "get" | "list" | "history"
        ),
        "claim" => matches!(
            sub,
            "acquire" | "transfer" | "retire" | "get" | "list" | "history"
        ),
        "event" => sub == "list",
        _ => false,
    }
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
        ttl_ms: None,
        depends_on: Vec::new(),
        kinds: Vec::new(),
        exclude_kinds: Vec::new(),
        limit: None,
        tail: None,
        ids_only: false,
        strict: false,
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
    let (name, inline) = split_flag(token);
    match name {
        "-h" | "--help" => take_bool(index, inline, token, parsed, true),
        "-V" | "--version" => take_bool(index, inline, token, parsed, false),
        "--dir" => take_dir(args, index, parsed, inline),
        "--format" => take_format(args, index, parsed, inline),
        "--now" => take_now(args, index, parsed, inline),
        "--as-of" => take_as_of(args, index, parsed, inline),
        "--value" => take_value(args, index, parsed, inline),
        "--expires-at" => take_expires(args, index, parsed, inline),
        "--ttl-ms" => take_ttl_ms(args, index, parsed, inline),
        "--depends-on" => take_depends_on(args, index, parsed, inline),
        "--kind" => take_kind(args, index, parsed, inline),
        "--exclude-kind" => take_exclude_kind(args, index, parsed, inline),
        "--limit" => take_limit(args, index, parsed, inline),
        "--tail" => take_tail(args, index, parsed, inline),
        "--ids-only" => take_ids_only(index, inline, token, parsed),
        "--strict" => take_strict(index, inline, token, parsed),
        _ => Err(unknown_flag(token, parsed)),
    }
}

fn split_flag(token: &str) -> (&str, Option<&str>) {
    if let Some(rest) = token.strip_prefix("--")
        && let Some((name, value)) = rest.split_once('=')
    {
        return (&token[..name.len() + 2], Some(value));
    }
    (token, None)
}

fn take_bool(
    index: usize,
    inline: Option<&str>,
    token: &str,
    parsed: &mut Parsed,
    help: bool,
) -> CliResult<usize> {
    if inline.is_some() {
        return Err(unknown_flag(token, parsed));
    }
    if help {
        parsed.help = true;
    } else {
        parsed.version = true;
    }
    Ok(index + 1)
}

fn unknown_flag(token: &str, parsed: &Parsed) -> Box<Fail> {
    Fail::usage_flags("unknownFlag", token, &valid_flags(&parsed.positionals))
}

fn take_dir(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    if parsed.dir.is_some() {
        return Err(Fail::usage("repeatedFlag", "--dir"));
    }
    let value = need_value(args, index, "--dir", inline)?;
    if value.is_empty() {
        return Err(Fail::usage("emptyDir", "--dir"));
    }
    parsed.dir = Some(PathBuf::from(value));
    Ok(next_index(index, inline))
}

fn take_format(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    if parsed.format_set {
        return Err(Fail::usage("repeatedFlag", "--format"));
    }
    parsed.format = parse_format(need_value(args, index, "--format", inline)?)?;
    parsed.format_set = true;
    Ok(next_index(index, inline))
}

fn take_now(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.now = Some(parse_i64(need_value(args, index, "--now", inline)?, "now")?);
    Ok(next_index(index, inline))
}

fn take_as_of(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    let value = parse_u64(need_value(args, index, "--as-of", inline)?, "asOf")?;
    if value == 0 {
        return Err(Fail::usage("asOf", "--as-of"));
    }
    parsed.as_of = Some(value);
    Ok(next_index(index, inline))
}

fn take_value(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.value = Some(need_value(args, index, "--value", inline)?.to_string());
    Ok(next_index(index, inline))
}

fn take_expires(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.expires_at = Some(parse_i64(
        need_value(args, index, "--expires-at", inline)?,
        "expiresAt",
    )?);
    Ok(next_index(index, inline))
}

fn take_ttl_ms(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.ttl_ms = Some(parse_ttl_ms(need_value(args, index, "--ttl-ms", inline)?)?);
    Ok(next_index(index, inline))
}

fn take_limit(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.limit = Some(parse_window(
        need_value(args, index, "--limit", inline)?,
        "limit",
    )?);
    Ok(next_index(index, inline))
}

fn take_tail(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.tail = Some(parse_window(
        need_value(args, index, "--tail", inline)?,
        "tail",
    )?);
    Ok(next_index(index, inline))
}

fn take_ids_only(
    index: usize,
    inline: Option<&str>,
    token: &str,
    parsed: &mut Parsed,
) -> CliResult<usize> {
    if inline.is_some() {
        return Err(unknown_flag(token, parsed));
    }
    parsed.ids_only = true;
    Ok(index + 1)
}

fn take_strict(
    index: usize,
    inline: Option<&str>,
    token: &str,
    parsed: &mut Parsed,
) -> CliResult<usize> {
    if inline.is_some() {
        return Err(unknown_flag(token, parsed));
    }
    parsed.strict = true;
    Ok(index + 1)
}

fn take_repeat(
    args: &[String],
    index: usize,
    flag: &str,
    empty_code: &'static str,
    dest: &mut Vec<String>,
    inline: Option<&str>,
) -> CliResult<usize> {
    let value = need_value(args, index, flag, inline)?;
    if value.is_empty() {
        return Err(Fail::usage(empty_code, flag));
    }
    dest.push(value.to_string());
    Ok(next_index(index, inline))
}

fn take_depends_on(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    take_repeat(
        args,
        index,
        "--depends-on",
        "emptyDependsOn",
        &mut parsed.depends_on,
        inline,
    )
}

fn take_kind(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    take_repeat(
        args,
        index,
        "--kind",
        "emptyKind",
        &mut parsed.kinds,
        inline,
    )
}

fn take_exclude_kind(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    take_repeat(
        args,
        index,
        "--exclude-kind",
        "emptyExcludeKind",
        &mut parsed.exclude_kinds,
        inline,
    )
}

fn next_index(index: usize, inline: Option<&str>) -> usize {
    if inline.is_some() {
        index + 1
    } else {
        index + 2
    }
}

fn need_value<'a>(
    args: &'a [String],
    index: usize,
    flag: &str,
    inline: Option<&'a str>,
) -> CliResult<&'a str> {
    if let Some(value) = inline {
        return Ok(value);
    }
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

fn parse_ttl_ms(text: &str) -> CliResult<u64> {
    match text.parse::<u64>() {
        Ok(value) if value > 0 => Ok(value),
        _ => Err(Fail::usage("ttlMs", text)),
    }
}

fn parse_window(text: &str, code: &'static str) -> CliResult<usize> {
    match text.parse::<usize>() {
        Ok(value) if value >= 1 => Ok(value),
        _ => Err(Fail::usage(code, text)),
    }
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
        other => Err(unknown_command(other, GROUPS)),
    }
}

const GROUPS: &str = "init status store clock vocab node edge claim event help";

fn unknown_command(name: &str, hint: &str) -> Box<Fail> {
    Fail::usage_hint("unknownCommand", name, hint)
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
        Some(other) => Err(unknown_command(other, "add retire list")),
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
        Some(other) => Err(unknown_command(
            other,
            "record label retire get list ready unclaimed history",
        )),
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
        Some("history") => one_id(positionals, |edge| Command::EdgeHistory { edge }),
        Some(other) => Err(unknown_command(
            other,
            "record label retire get list history",
        )),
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
        Some(other) => Err(unknown_command(
            other,
            "acquire transfer retire get list history",
        )),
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
        Some(other) => Err(unknown_command(other, "list")),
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

pub fn allows_ttl_ms(command: &Command) -> bool {
    needs_expires(command)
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
        Command::NodeReady | Command::NodeList | Command::NodeUnclaimed | Command::EdgeList
    )
}

pub fn allows_depends_on(command: &Command) -> bool {
    matches!(command, Command::NodeReady)
}

pub fn allows_exclude_kind(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeReady | Command::NodeList | Command::NodeUnclaimed
    )
}

pub fn allows_window(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeList | Command::NodeReady | Command::NodeUnclaimed
    )
}

pub fn allows_strict(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeList | Command::NodeReady | Command::NodeUnclaimed | Command::EdgeList
    )
}

pub fn help_for(topic: &[String]) -> String {
    let mut text = match topic {
        [] => global_help(),
        [group] => group_help(group),
        [group, sub] => command_help(group, sub),
        _ => global_help(),
    };
    text.push_str(exit_help());
    text
}

fn global_help() -> String {
    let mut text = String::from(
        "flygraph [--dir PATH] [--format json|text] [--now MS] [--as-of ID] <command>\ninit\nstatus\nstore\nclock\nvocab add <kind>\nvocab retire <kind>\nvocab list\nnode record <kind> [--value TEXT]\nnode label <node> <kind> [--value TEXT]\nnode retire <node>\nnode get <node>\nnode list [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]\nnode ready [--depends-on KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]\nnode unclaimed [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]\nnode history <node>\nedge record <src> <dst> <kind>\nedge label <edge> <kind>\nedge retire <edge>\nedge get <edge>\nedge list [--kind KIND]... [--strict]\nedge history <edge>\nclaim acquire <node> <holder> --expires-at MS|--ttl-ms MS\nclaim transfer <claim> <holder> --expires-at MS|--ttl-ms MS\nclaim retire <claim>\nclaim get <claim>\nclaim list\nclaim history <claim>\nevent list\nhelp [<group> [<subcommand>]]\n",
    );
    text.push_str(alias_help());
    text.push_str(flag_repeat_help());
    text.push_str(depends_on_help());
    text
}

fn group_help(group: &str) -> String {
    match group {
        "init" => String::from("flygraph init\n"),
        "status" => status_store_help("flygraph status [--as-of ID]\n"),
        "store" => status_store_help("flygraph store [--as-of ID]\n"),
        "clock" => String::from("flygraph clock [--as-of ID]\n"),
        "vocab" => String::from("vocab add <kind>\nvocab retire <kind>\nvocab list [--as-of ID]\n"),
        "node" => node_group_help(),
        "edge" => edge_group_help(),
        "claim" => String::from(
            "claim acquire <node> <holder> --expires-at MS|--ttl-ms MS\nclaim transfer <claim> <holder> --expires-at MS|--ttl-ms MS\nclaim retire <claim>\nclaim get <claim> [--as-of ID]\nclaim list [--as-of ID]\nclaim history <claim> [--as-of ID]\nrequired flags: --expires-at MS or --ttl-ms MS\n",
        ),
        "event" => String::from("event list [--as-of ID]\n"),
        _ => global_help(),
    }
}

fn command_help(group: &str, sub: &str) -> String {
    match (group, sub) {
        ("vocab", "add") => String::from("vocab add <kind>\n"),
        ("vocab", "retire") => String::from("vocab retire <kind>\n"),
        ("vocab", "list") => String::from("vocab list [--as-of ID]\n"),
        ("node", "record") => String::from("node record <kind> [--value TEXT]\n"),
        ("node", "label") => String::from("node label <node> <kind> [--value TEXT]\n"),
        ("node", "retire") => String::from("node retire <node>\n"),
        ("node", "get") => String::from("node get <node> [--as-of ID]\n"),
        ("node", "list") => node_window_help(
            "node list [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\n",
        ),
        ("node", "ready") => ready_help(),
        ("node", "unclaimed") => node_window_help(
            "node unclaimed [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\n",
        ),
        ("node", "history") => String::from("node history <node> [--as-of ID]\n"),
        ("edge", "record") => String::from("edge record <src> <dst> <kind>\n"),
        ("edge", "label") => String::from("edge label <edge> <kind>\n"),
        ("edge", "retire") => String::from("edge retire <edge>\n"),
        ("edge", "get") => String::from("edge get <edge> [--as-of ID]\n"),
        ("edge", "list") => kind_list_help("edge list [--kind KIND]... [--strict] [--as-of ID]\n"),
        ("edge", "history") => String::from("edge history <edge> [--as-of ID]\n"),
        ("claim", "acquire") => String::from(
            "claim acquire <node> <holder> --expires-at MS|--ttl-ms MS\nrequired flags: --expires-at MS or --ttl-ms MS\n",
        ),
        ("claim", "transfer") => String::from(
            "claim transfer <claim> <holder> --expires-at MS|--ttl-ms MS\nrequired flags: --expires-at MS or --ttl-ms MS\n",
        ),
        ("claim", "retire") => String::from("claim retire <claim>\n"),
        ("claim", "get") => String::from("claim get <claim> [--as-of ID]\n"),
        ("claim", "list") => String::from("claim list [--as-of ID]\n"),
        ("claim", "history") => String::from("claim history <claim> [--as-of ID]\n"),
        ("event", "list") => String::from("event list [--as-of ID]\n"),
        _ => group_help(group),
    }
}

fn status_store_help(line: &str) -> String {
    let mut text = String::from(line);
    text.push_str(alias_help());
    text
}

fn node_group_help() -> String {
    let mut text = String::from(
        "node record <kind> [--value TEXT]\nnode label <node> <kind> [--value TEXT]\nnode retire <node>\nnode get <node> [--as-of ID]\nnode list [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\nnode ready [--depends-on KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\nnode unclaimed [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\nnode history <node> [--as-of ID]\n",
    );
    text.push_str(flag_repeat_help());
    text.push_str(depends_on_help());
    text
}

fn edge_group_help() -> String {
    let mut text = String::from(
        "edge record <src> <dst> <kind>\nedge label <edge> <kind>\nedge retire <edge>\nedge get <edge> [--as-of ID]\nedge list [--kind KIND]... [--strict] [--as-of ID]\nedge history <edge> [--as-of ID]\n",
    );
    text.push_str("repeatable flags: --kind\n");
    text.push_str(repeated_flag_help());
    text
}

fn kind_list_help(line: &str) -> String {
    let mut text = String::from(line);
    text.push_str("repeatable flags: --kind\n");
    text.push_str(repeated_flag_help());
    text
}

fn node_window_help(line: &str) -> String {
    let mut text = String::from(line);
    text.push_str("repeatable flags: --kind --exclude-kind\n");
    text.push_str(repeated_flag_help());
    text
}

fn ready_help() -> String {
    let mut text = String::from(
        "node ready [--depends-on KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\n",
    );
    text.push_str(flag_repeat_help());
    text.push_str(depends_on_help());
    text
}

fn alias_help() -> &'static str {
    "status and store are aliases\n"
}

fn flag_repeat_help() -> &'static str {
    "repeatable flags: --depends-on --kind --exclude-kind\nrepeatedFlag: --dir --format\n"
}

fn repeated_flag_help() -> &'static str {
    "repeatedFlag: --dir --format\n"
}

fn depends_on_help() -> &'static str {
    "--depends-on KIND: src depends on dst\nedge record SRC DST KIND blocks SRC while DST is active\n"
}

fn exit_help() -> &'static str {
    "exit 0 ok\nexit 2 invalidInput\nexit 3 notFound\nexit 4 conflict\nexit 5 invariant\nexit 6 storage\n"
}

fn hint_for_topic(topic: &[String]) -> &'static str {
    match topic.first().map(String::as_str) {
        Some("vocab") => "add retire list",
        Some("node") => "record label retire get list ready unclaimed history",
        Some("edge") => "record label retire get list history",
        Some("claim") => "acquire transfer retire get list history",
        Some("event") => "list",
        _ => GROUPS,
    }
}

fn valid_flags(positionals: &[String]) -> Vec<&'static str> {
    let mut flags = vec![
        "--dir",
        "--format",
        "--now",
        "--as-of",
        "--help",
        "-h",
        "--version",
        "-V",
    ];
    match (
        positionals.first().map(String::as_str),
        positionals.get(1).map(String::as_str),
    ) {
        (Some("node"), Some("record" | "label")) => flags.push("--value"),
        (Some("node"), Some("list" | "unclaimed")) => {
            flags.push("--kind");
            flags.push("--exclude-kind");
            flags.push("--limit");
            flags.push("--tail");
            flags.push("--ids-only");
            flags.push("--strict");
        }
        (Some("edge"), Some("list")) => {
            flags.push("--kind");
            flags.push("--strict");
        }
        (Some("node"), Some("ready")) => {
            flags.push("--depends-on");
            flags.push("--kind");
            flags.push("--exclude-kind");
            flags.push("--limit");
            flags.push("--tail");
            flags.push("--ids-only");
            flags.push("--strict");
        }
        (Some("claim"), Some("acquire" | "transfer")) => {
            flags.push("--expires-at");
            flags.push("--ttl-ms");
        }
        _ => {}
    }
    flags
}
