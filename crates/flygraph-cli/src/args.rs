use crate::fail::{CliResult, Fail};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Text,
}

pub struct Invocation {
    pub dir: PathBuf,
    pub dir_set: bool,
    pub format: Format,
    pub now: Option<i64>,
    pub as_of: Option<u64>,
    pub help: bool,
    pub version: bool,
    pub help_topic: Vec<String>,
    pub command: Option<Command>,
    pub value: Option<String>,
    pub value_file: Option<String>,
    pub expires_at: Option<i64>,
    pub ttl_ms: Option<u64>,
    pub depends_on: Vec<String>,
    pub done_kinds: Vec<String>,
    pub kinds: Vec<String>,
    pub all_of: Vec<String>,
    pub exclude_kinds: Vec<String>,
    pub key: Option<String>,
    pub value_kind: Option<String>,
    pub src: Option<u64>,
    pub dst: Option<u64>,
    pub node: Option<u64>,
    pub src_key: Option<String>,
    pub dst_key: Option<String>,
    pub node_key: Option<String>,
    pub expect_last_id: Option<u64>,
    pub wait_ms: Option<u64>,
    pub after: Option<u64>,
    pub limit: Option<usize>,
    pub tail: Option<usize>,
    pub ids_only: bool,
    pub strict: bool,
    pub replay: bool,
}

pub enum Command {
    Init,
    Status,
    Store,
    Clock,
    VocabAdd {
        kind: String,
    },
    VocabRetire {
        kind: String,
    },
    VocabList,
    NodeCreate,
    NodeSetKind {
        node: Option<u64>,
    },
    NodeUnsetKind {
        node: Option<u64>,
    },
    NodeRetire {
        node: Option<u64>,
    },
    NodeGet {
        node: Option<u64>,
    },
    NodeList,
    NodeReady,
    NodeUnclaimed,
    NodeHistory {
        node: Option<u64>,
    },
    EdgeRecord {
        src: Option<u64>,
        dst: Option<u64>,
        kind: Option<String>,
    },
    EdgeLabel {
        edge: Option<u64>,
        kind: Option<String>,
    },
    EdgeRetire {
        edge: Option<u64>,
    },
    EdgeGet {
        edge: Option<u64>,
    },
    EdgeList,
    EdgeHistory {
        edge: Option<u64>,
    },
    ClaimAcquire {
        node: Option<u64>,
        holder: Option<String>,
    },
    ClaimTransfer {
        claim: Option<u64>,
        holder: Option<String>,
    },
    ClaimRetire {
        claim: Option<u64>,
    },
    ClaimGet {
        claim: Option<u64>,
    },
    ClaimList,
    ClaimHistory {
        claim: Option<u64>,
    },
    EventList,
    Batch,
    ExportV1 {
        dir: Option<PathBuf>,
    },
    Entity {
        id: Option<u64>,
    },
    UnknownKinds,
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
    value_file: Option<String>,
    expires_at: Option<i64>,
    ttl_ms: Option<u64>,
    depends_on: Vec<String>,
    done_kinds: Vec<String>,
    kinds: Vec<String>,
    all_of: Vec<String>,
    exclude_kinds: Vec<String>,
    key: Option<String>,
    value_kind: Option<String>,
    src: Option<u64>,
    dst: Option<u64>,
    node: Option<u64>,
    src_key: Option<String>,
    dst_key: Option<String>,
    node_key: Option<String>,
    expect_last_id: Option<u64>,
    wait_ms: Option<u64>,
    after: Option<u64>,
    limit: Option<usize>,
    tail: Option<usize>,
    ids_only: bool,
    strict: bool,
    replay: bool,
    positionals: Vec<String>,
}

pub fn parse(args: &[String]) -> CliResult<Invocation> {
    let parsed = scan(args)?;
    let help_topic = help_topic(&parsed)?;
    let help = parsed.help || help_topic.is_some();
    let command = if help || parsed.version {
        None
    } else {
        if scanned_command_known(&parsed.positionals) {
            reject_unexpected_scanned_flags(&parsed)?;
        }
        Some(parse_command(&parsed)?)
    };
    let dir_set = parsed.dir.is_some();
    let dir = if help || parsed.version {
        parsed.dir.unwrap_or_default()
    } else {
        resolve_dir(parsed.dir)?
    };
    Ok(Invocation {
        dir,
        dir_set,
        format: parsed.format,
        now: parsed.now,
        as_of: parsed.as_of,
        help,
        version: parsed.version,
        help_topic: help_topic.unwrap_or_default(),
        command,
        value: parsed.value,
        value_file: parsed.value_file,
        expires_at: parsed.expires_at,
        ttl_ms: parsed.ttl_ms,
        depends_on: parsed.depends_on,
        done_kinds: parsed.done_kinds,
        kinds: parsed.kinds,
        all_of: parsed.all_of,
        exclude_kinds: parsed.exclude_kinds,
        key: parsed.key,
        value_kind: parsed.value_kind,
        src: parsed.src,
        dst: parsed.dst,
        node: parsed.node,
        src_key: parsed.src_key,
        dst_key: parsed.dst_key,
        node_key: parsed.node_key,
        expect_last_id: parsed.expect_last_id,
        wait_ms: parsed.wait_ms,
        after: parsed.after,
        limit: parsed.limit,
        tail: parsed.tail,
        ids_only: parsed.ids_only,
        strict: parsed.strict,
        replay: parsed.replay,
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
    matches!(
        name,
        "init" | "status" | "store" | "clock" | "batch" | "export-v1" | "entity" | "unknown-kinds"
    )
}

fn known_group(name: &str) -> bool {
    matches!(name, "vocab" | "node" | "edge" | "claim" | "event")
}

fn known_subcommand(group: &str, sub: &str) -> bool {
    match group {
        "vocab" => matches!(sub, "add" | "retire" | "list"),
        "node" => matches!(
            sub,
            "create"
                | "set-kind"
                | "unset-kind"
                | "retire"
                | "get"
                | "list"
                | "ready"
                | "unclaimed"
                | "history"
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
    let mut parsed = empty_parsed();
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

fn empty_parsed() -> Parsed {
    Parsed {
        dir: None,
        format: Format::Json,
        format_set: false,
        now: None,
        as_of: None,
        help: false,
        version: false,
        value: None,
        value_file: None,
        expires_at: None,
        ttl_ms: None,
        depends_on: Vec::new(),
        done_kinds: Vec::new(),
        kinds: Vec::new(),
        all_of: Vec::new(),
        exclude_kinds: Vec::new(),
        key: None,
        value_kind: None,
        src: None,
        dst: None,
        node: None,
        src_key: None,
        dst_key: None,
        node_key: None,
        expect_last_id: None,
        wait_ms: None,
        after: None,
        limit: None,
        tail: None,
        ids_only: false,
        strict: false,
        replay: false,
        positionals: Vec::new(),
    }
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
    if let Some(next) = take_global_flag(args, index, name, inline, token, parsed)? {
        return Ok(next);
    }
    if let Some(next) = take_write_flag(args, index, name, inline, parsed)? {
        return Ok(next);
    }
    if let Some(next) = take_filter_flag(args, index, name, inline, token, parsed)? {
        return Ok(next);
    }
    Err(unknown_flag(token, parsed))
}

fn take_global_flag(
    args: &[String],
    index: usize,
    name: &str,
    inline: Option<&str>,
    token: &str,
    parsed: &mut Parsed,
) -> CliResult<Option<usize>> {
    match name {
        "-h" | "--help" => Ok(Some(take_bool(index, inline, token, parsed, true)?)),
        "-V" | "--version" => Ok(Some(take_bool(index, inline, token, parsed, false)?)),
        "--dir" => Ok(Some(take_dir(args, index, parsed, inline)?)),
        "--format" => Ok(Some(take_format(args, index, parsed, inline)?)),
        "--now" => Ok(Some(take_now(args, index, parsed, inline)?)),
        "--as-of" => Ok(Some(take_as_of(args, index, parsed, inline)?)),
        "--wait" => Ok(Some(take_wait(args, index, parsed, inline)?)),
        _ => Ok(None),
    }
}

fn take_write_flag(
    args: &[String],
    index: usize,
    name: &str,
    inline: Option<&str>,
    parsed: &mut Parsed,
) -> CliResult<Option<usize>> {
    match name {
        "--value" => Ok(Some(take_value(args, index, parsed, inline)?)),
        "--value-file" => Ok(Some(take_value_file(args, index, parsed, inline)?)),
        "--expires-at" => Ok(Some(take_expires(args, index, parsed, inline)?)),
        "--ttl-ms" => Ok(Some(take_ttl_ms(args, index, parsed, inline)?)),
        "--key" => Ok(Some(take_key(args, index, parsed, inline)?)),
        _ => Ok(None),
    }
}

fn take_filter_flag(
    args: &[String],
    index: usize,
    name: &str,
    inline: Option<&str>,
    token: &str,
    parsed: &mut Parsed,
) -> CliResult<Option<usize>> {
    match name {
        "--depends-on" => Ok(Some(take_depends_on(args, index, parsed, inline)?)),
        "--done-kind" => Ok(Some(take_done_kind(args, index, parsed, inline)?)),
        "--kind" => Ok(Some(take_kind(args, index, parsed, inline)?)),
        "--all-of" => Ok(Some(take_all_of(args, index, parsed, inline)?)),
        "--exclude-kind" => Ok(Some(take_exclude_kind(args, index, parsed, inline)?)),
        "--value-kind" => Ok(Some(take_value_kind(args, index, parsed, inline)?)),
        "--src" => Ok(Some(take_src(args, index, parsed, inline)?)),
        "--dst" => Ok(Some(take_dst(args, index, parsed, inline)?)),
        "--node" => Ok(Some(take_node_flag(args, index, parsed, inline)?)),
        "--src-key" => Ok(Some(take_src_key(args, index, parsed, inline)?)),
        "--dst-key" => Ok(Some(take_dst_key(args, index, parsed, inline)?)),
        "--node-key" => Ok(Some(take_node_key(args, index, parsed, inline)?)),
        "--expect-last-id" => Ok(Some(take_expect_last_id(args, index, parsed, inline)?)),
        "--after" => Ok(Some(take_after(args, index, parsed, inline)?)),
        "--limit" => Ok(Some(take_limit(args, index, parsed, inline)?)),
        "--tail" => Ok(Some(take_tail(args, index, parsed, inline)?)),
        "--ids-only" => Ok(Some(take_ids_only(index, inline, token, parsed)?)),
        "--strict" => Ok(Some(take_strict(index, inline, token, parsed)?)),
        "--replay" => Ok(Some(take_replay(index, inline, token, parsed)?)),
        _ => Ok(None),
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

fn take_wait(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.wait_ms = Some(parse_u64(
        need_value(args, index, "--wait", inline)?,
        "wait",
    )?);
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

fn take_value_file(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.value_file = Some(need_value(args, index, "--value-file", inline)?.to_string());
    Ok(next_index(index, inline))
}

fn take_key(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.key = Some(need_value(args, index, "--key", inline)?.to_string());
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

fn take_after(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.after = Some(parse_u64(
        need_value(args, index, "--after", inline)?,
        "after",
    )?);
    Ok(next_index(index, inline))
}

fn take_src(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.src = Some(parse_u64(need_value(args, index, "--src", inline)?, "src")?);
    Ok(next_index(index, inline))
}

fn take_dst(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.dst = Some(parse_u64(need_value(args, index, "--dst", inline)?, "dst")?);
    Ok(next_index(index, inline))
}

fn take_node_flag(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.node = Some(parse_u64(
        need_value(args, index, "--node", inline)?,
        "node",
    )?);
    Ok(next_index(index, inline))
}

fn take_src_key(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.src_key = Some(need_value(args, index, "--src-key", inline)?.to_string());
    Ok(next_index(index, inline))
}

fn take_dst_key(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.dst_key = Some(need_value(args, index, "--dst-key", inline)?.to_string());
    Ok(next_index(index, inline))
}

fn take_node_key(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.node_key = Some(need_value(args, index, "--node-key", inline)?.to_string());
    Ok(next_index(index, inline))
}

fn take_expect_last_id(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    parsed.expect_last_id = Some(parse_u64(
        need_value(args, index, "--expect-last-id", inline)?,
        "expectLastId",
    )?);
    Ok(next_index(index, inline))
}

fn take_value_kind(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    let value = need_value(args, index, "--value-kind", inline)?;
    if value.is_empty() {
        return Err(Fail::usage("emptyKind", "--value-kind"));
    }
    parsed.value_kind = Some(value.to_string());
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

fn take_replay(
    index: usize,
    inline: Option<&str>,
    token: &str,
    parsed: &mut Parsed,
) -> CliResult<usize> {
    if inline.is_some() {
        return Err(unknown_flag(token, parsed));
    }
    parsed.replay = true;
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

fn take_done_kind(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    take_repeat(
        args,
        index,
        "--done-kind",
        "emptyKind",
        &mut parsed.done_kinds,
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

fn take_all_of(
    args: &[String],
    index: usize,
    parsed: &mut Parsed,
    inline: Option<&str>,
) -> CliResult<usize> {
    take_repeat(
        args,
        index,
        "--all-of",
        "emptyKind",
        &mut parsed.all_of,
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

fn scanned_command_known(positionals: &[String]) -> bool {
    match (
        positionals.first().map(String::as_str),
        positionals.get(1).map(String::as_str),
    ) {
        (Some("export-v1"), None) => true,
        (Some("export-v1"), Some(_)) => positionals.len() == 2,
        (Some(head), None) => known_leaf(head),
        (Some(head), Some(sub)) => known_subcommand(head, sub),
        _ => false,
    }
}

fn reject_unexpected_scanned_flags(parsed: &Parsed) -> CliResult<()> {
    let flags = valid_flags(&parsed.positionals);
    reject_scanned_flag(parsed.value.is_some(), "--value", &flags)?;
    reject_scanned_flag(parsed.value_file.is_some(), "--value-file", &flags)?;
    reject_scanned_flag(parsed.key.is_some(), "--key", &flags)?;
    reject_scanned_flag(parsed.src_key.is_some(), "--src-key", &flags)?;
    reject_scanned_flag(parsed.dst_key.is_some(), "--dst-key", &flags)?;
    reject_scanned_flag(parsed.node_key.is_some(), "--node-key", &flags)?;
    reject_scanned_flag(parsed.expect_last_id.is_some(), "--expect-last-id", &flags)?;
    reject_scanned_flag(parsed.expires_at.is_some(), "--expires-at", &flags)?;
    reject_scanned_flag(parsed.ttl_ms.is_some(), "--ttl-ms", &flags)?;
    reject_scanned_flag(!parsed.depends_on.is_empty(), "--depends-on", &flags)?;
    reject_scanned_flag(!parsed.done_kinds.is_empty(), "--done-kind", &flags)?;
    reject_scanned_flag(!parsed.kinds.is_empty(), "--kind", &flags)?;
    reject_scanned_flag(!parsed.all_of.is_empty(), "--all-of", &flags)?;
    reject_scanned_flag(!parsed.exclude_kinds.is_empty(), "--exclude-kind", &flags)?;
    reject_scanned_flag(parsed.value_kind.is_some(), "--value-kind", &flags)?;
    reject_scanned_flag(parsed.src.is_some(), "--src", &flags)?;
    reject_scanned_flag(parsed.dst.is_some(), "--dst", &flags)?;
    reject_scanned_flag(parsed.node.is_some(), "--node", &flags)?;
    reject_scanned_flag(parsed.after.is_some(), "--after", &flags)?;
    reject_scanned_flag(parsed.limit.is_some(), "--limit", &flags)?;
    reject_scanned_flag(parsed.tail.is_some(), "--tail", &flags)?;
    reject_scanned_flag(parsed.ids_only, "--ids-only", &flags)?;
    reject_scanned_flag(parsed.strict, "--strict", &flags)?;
    reject_scanned_flag(parsed.replay, "--replay", &flags)
}

fn reject_scanned_flag(present: bool, flag: &str, flags: &[&'static str]) -> CliResult<()> {
    if present && !flags.contains(&flag) {
        return Err(Fail::usage_flags("unexpectedFlag", flag, flags));
    }
    Ok(())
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
        "batch" => leaf(&parsed.positionals, 1, Command::Batch),
        "export-v1" => parse_export_v1(&parsed.positionals),
        "unknown-kinds" => leaf(&parsed.positionals, 1, Command::UnknownKinds),
        "entity" => parse_entity(&parsed.positionals),
        "vocab" => parse_vocab(&parsed.positionals),
        "node" => parse_node(parsed),
        "edge" => parse_edge(parsed),
        "claim" => parse_claim(parsed),
        "event" => parse_event(&parsed.positionals),
        other => Err(unknown_command(other, GROUPS)),
    }
}

const GROUPS: &str =
    "init status store clock vocab node edge claim event batch export-v1 entity unknown-kinds help";

fn unknown_command(name: &str, hint: &str) -> Box<Fail> {
    Fail::usage_hint("unknownCommand", name, hint)
}

fn parse_export_v1(positionals: &[String]) -> CliResult<Command> {
    match positionals.len() {
        1 => Ok(Command::ExportV1 { dir: None }),
        2 => Ok(Command::ExportV1 {
            dir: Some(PathBuf::from(&positionals[1])),
        }),
        n if n > 2 => Err(Fail::usage("unexpectedArg", &positionals[2])),
        _ => Err(Fail::usage("missingArg", "command")),
    }
}

fn leaf(positionals: &[String], expect: usize, command: Command) -> CliResult<Command> {
    match positionals.len().cmp(&expect) {
        std::cmp::Ordering::Equal => Ok(command),
        std::cmp::Ordering::Greater => Err(Fail::usage("unexpectedArg", &positionals[expect])),
        std::cmp::Ordering::Less => Err(Fail::usage("missingArg", "command")),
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

fn parse_node(parsed: &Parsed) -> CliResult<Command> {
    let positionals = &parsed.positionals;
    match positionals.get(1).map(String::as_str) {
        Some("create") => leaf(positionals, 2, Command::NodeCreate),
        Some("set-kind") => optional_id(positionals, |node| Command::NodeSetKind { node }),
        Some("unset-kind") => optional_id(positionals, |node| Command::NodeUnsetKind { node }),
        Some("retire") => optional_id(positionals, |node| Command::NodeRetire { node }),
        Some("get") => parse_node_get(positionals),
        Some("list") => leaf(positionals, 2, Command::NodeList),
        Some("ready") => leaf(positionals, 2, Command::NodeReady),
        Some("unclaimed") => leaf(positionals, 2, Command::NodeUnclaimed),
        Some("history") => optional_id(positionals, |node| Command::NodeHistory { node }),
        Some(other) => Err(unknown_command(
            other,
            "create set-kind unset-kind retire get list ready unclaimed history",
        )),
        None => Err(Fail::usage("missingCommand", "node")),
    }
}

fn parse_node_get(positionals: &[String]) -> CliResult<Command> {
    match positionals.len() {
        2 => Ok(Command::NodeGet { node: None }),
        3 => Ok(Command::NodeGet {
            node: Some(parse_u64(&positionals[2], "id")?),
        }),
        n if n > 3 => Err(Fail::usage("unexpectedArg", &positionals[3])),
        _ => Ok(Command::NodeGet { node: None }),
    }
}

fn parse_edge(parsed: &Parsed) -> CliResult<Command> {
    let positionals = &parsed.positionals;
    match positionals.get(1).map(String::as_str) {
        Some("record") => parse_edge_record(parsed),
        Some("label") => parse_edge_label(positionals),
        Some("retire") => optional_id(positionals, |edge| Command::EdgeRetire { edge }),
        Some("get") => optional_id(positionals, |edge| Command::EdgeGet { edge }),
        Some("list") => leaf(positionals, 2, Command::EdgeList),
        Some("history") => optional_id(positionals, |edge| Command::EdgeHistory { edge }),
        Some(other) => Err(unknown_command(
            other,
            "record label retire get list history",
        )),
        None => Err(Fail::usage("missingCommand", "edge")),
    }
}

fn parse_edge_record(parsed: &Parsed) -> CliResult<Command> {
    let rest = match parsed.positionals.get(2..) {
        Some(rest) => rest,
        None => &[],
    };
    let src_key = parsed.src_key.is_some();
    let dst_key = parsed.dst_key.is_some();
    match (src_key, dst_key, rest) {
        (false, false, [src, dst, kind]) => Ok(Command::EdgeRecord {
            src: Some(parse_u64(src, "src")?),
            dst: Some(parse_u64(dst, "dst")?),
            kind: Some(kind.clone()),
        }),
        (true, false, [dst, kind]) => Ok(Command::EdgeRecord {
            src: None,
            dst: Some(parse_u64(dst, "dst")?),
            kind: Some(kind.clone()),
        }),
        (false, true, [src, kind]) => Ok(Command::EdgeRecord {
            src: Some(parse_u64(src, "src")?),
            dst: None,
            kind: Some(kind.clone()),
        }),
        (true, true, [kind]) => Ok(Command::EdgeRecord {
            src: None,
            dst: None,
            kind: Some(kind.clone()),
        }),
        (_, _, extra) if extra.len() > edge_record_arity(src_key, dst_key) => Err(Fail::usage(
            "unexpectedArg",
            &extra[edge_record_arity(src_key, dst_key)],
        )),
        _ => Ok(Command::EdgeRecord {
            src: None,
            dst: None,
            kind: rest.last().cloned(),
        }),
    }
}

fn edge_record_arity(src_key: bool, dst_key: bool) -> usize {
    match (src_key, dst_key) {
        (false, false) => 3,
        (true, true) => 1,
        _ => 2,
    }
}

fn parse_edge_label(positionals: &[String]) -> CliResult<Command> {
    match positionals.len() {
        2 => Ok(Command::EdgeLabel {
            edge: None,
            kind: None,
        }),
        3 => Ok(Command::EdgeLabel {
            edge: Some(parse_u64(&positionals[2], "edge")?),
            kind: None,
        }),
        4 => Ok(Command::EdgeLabel {
            edge: Some(parse_u64(&positionals[2], "edge")?),
            kind: Some(positionals[3].clone()),
        }),
        n if n > 4 => Err(Fail::usage("unexpectedArg", &positionals[4])),
        _ => Ok(Command::EdgeLabel {
            edge: None,
            kind: None,
        }),
    }
}

fn parse_claim(parsed: &Parsed) -> CliResult<Command> {
    let positionals = &parsed.positionals;
    match positionals.get(1).map(String::as_str) {
        Some("acquire") => parse_claim_acquire(parsed),
        Some("transfer") => parse_claim_transfer(positionals),
        Some("retire") => optional_id(positionals, |claim| Command::ClaimRetire { claim }),
        Some("get") => optional_id(positionals, |claim| Command::ClaimGet { claim }),
        Some("list") => leaf(positionals, 2, Command::ClaimList),
        Some("history") => optional_id(positionals, |claim| Command::ClaimHistory { claim }),
        Some(other) => Err(unknown_command(
            other,
            "acquire transfer retire get list history",
        )),
        None => Err(Fail::usage("missingCommand", "claim")),
    }
}

fn parse_claim_acquire(parsed: &Parsed) -> CliResult<Command> {
    let positionals = &parsed.positionals;
    if parsed.node_key.is_some() {
        return match positionals.len() {
            2 => Ok(Command::ClaimAcquire {
                node: None,
                holder: None,
            }),
            3 => Ok(Command::ClaimAcquire {
                node: None,
                holder: Some(positionals[2].clone()),
            }),
            n if n > 3 => Err(Fail::usage("unexpectedArg", &positionals[3])),
            _ => Ok(Command::ClaimAcquire {
                node: None,
                holder: None,
            }),
        };
    }
    match positionals.len() {
        2 => Ok(Command::ClaimAcquire {
            node: None,
            holder: None,
        }),
        3 => Ok(Command::ClaimAcquire {
            node: Some(parse_u64(&positionals[2], "node")?),
            holder: None,
        }),
        4 => Ok(Command::ClaimAcquire {
            node: Some(parse_u64(&positionals[2], "node")?),
            holder: Some(positionals[3].clone()),
        }),
        n if n > 4 => Err(Fail::usage("unexpectedArg", &positionals[4])),
        _ => Ok(Command::ClaimAcquire {
            node: None,
            holder: None,
        }),
    }
}

fn parse_claim_transfer(positionals: &[String]) -> CliResult<Command> {
    match positionals.len() {
        2 => Ok(Command::ClaimTransfer {
            claim: None,
            holder: None,
        }),
        3 => Ok(Command::ClaimTransfer {
            claim: Some(parse_u64(&positionals[2], "claim")?),
            holder: None,
        }),
        4 => Ok(Command::ClaimTransfer {
            claim: Some(parse_u64(&positionals[2], "claim")?),
            holder: Some(positionals[3].clone()),
        }),
        n if n > 4 => Err(Fail::usage("unexpectedArg", &positionals[4])),
        _ => Ok(Command::ClaimTransfer {
            claim: None,
            holder: None,
        }),
    }
}

fn parse_entity(positionals: &[String]) -> CliResult<Command> {
    match positionals.len() {
        1 => Ok(Command::Entity { id: None }),
        2 => Ok(Command::Entity {
            id: Some(parse_u64(&positionals[1], "id")?),
        }),
        n if n > 2 => Err(Fail::usage("unexpectedArg", &positionals[2])),
        _ => Ok(Command::Entity { id: None }),
    }
}

fn parse_event(positionals: &[String]) -> CliResult<Command> {
    match positionals.get(1).map(String::as_str) {
        Some("list") => leaf(positionals, 2, Command::EventList),
        Some(other) => Err(unknown_command(other, "list")),
        None => Err(Fail::usage("missingCommand", "event")),
    }
}

fn one_text(positionals: &[String], make: fn(String) -> Command) -> CliResult<Command> {
    match positionals.len() {
        3 => Ok(make(positionals[2].clone())),
        n if n > 3 => Err(Fail::usage("unexpectedArg", &positionals[3])),
        _ => Err(Fail::usage("missingArg", "text")),
    }
}

fn optional_id(positionals: &[String], make: fn(Option<u64>) -> Command) -> CliResult<Command> {
    match positionals.len() {
        2 => Ok(make(None)),
        3 => Ok(make(Some(parse_u64(&positionals[2], "id")?))),
        n if n > 3 => Err(Fail::usage("unexpectedArg", &positionals[3])),
        _ => Ok(make(None)),
    }
}

pub fn is_write(command: &Command) -> bool {
    matches!(
        command,
        Command::Init
            | Command::VocabAdd { .. }
            | Command::VocabRetire { .. }
            | Command::NodeCreate
            | Command::NodeSetKind { .. }
            | Command::NodeUnsetKind { .. }
            | Command::NodeRetire { .. }
            | Command::EdgeRecord { .. }
            | Command::EdgeLabel { .. }
            | Command::EdgeRetire { .. }
            | Command::ClaimAcquire { .. }
            | Command::ClaimTransfer { .. }
            | Command::ClaimRetire { .. }
            | Command::Batch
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
        Command::NodeCreate | Command::NodeSetKind { .. } | Command::NodeList
    )
}

pub fn allows_value_file(command: &Command) -> bool {
    matches!(command, Command::NodeCreate | Command::NodeSetKind { .. })
}

pub fn allows_key(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeCreate
            | Command::NodeGet { .. }
            | Command::NodeList
            | Command::NodeSetKind { .. }
            | Command::NodeUnsetKind { .. }
            | Command::NodeRetire { .. }
            | Command::NodeHistory { .. }
    )
}

pub fn allows_src_key(command: &Command) -> bool {
    matches!(command, Command::EdgeRecord { .. } | Command::EdgeList)
}

pub fn allows_dst_key(command: &Command) -> bool {
    matches!(command, Command::EdgeRecord { .. } | Command::EdgeList)
}

pub fn allows_node_key(command: &Command) -> bool {
    matches!(command, Command::ClaimAcquire { .. } | Command::ClaimList)
}

pub fn allows_expect_last_id(command: &Command) -> bool {
    matches!(command, Command::Batch)
}

pub fn allows_replay(command: &Command) -> bool {
    matches!(command, Command::Batch)
}

pub fn allows_kind(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeCreate
            | Command::NodeSetKind { .. }
            | Command::NodeUnsetKind { .. }
            | Command::NodeReady
            | Command::NodeList
            | Command::NodeUnclaimed
            | Command::EdgeList
            | Command::ClaimList
            | Command::UnknownKinds
    )
}

pub fn allows_all_of(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeReady | Command::NodeList | Command::NodeUnclaimed
    )
}

pub fn allows_depends_on(command: &Command) -> bool {
    matches!(command, Command::NodeReady)
}

pub fn allows_done_kind(command: &Command) -> bool {
    matches!(command, Command::NodeReady)
}

pub fn allows_exclude_kind(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeReady | Command::NodeList | Command::NodeUnclaimed
    )
}

pub fn allows_value_kind(command: &Command) -> bool {
    matches!(command, Command::NodeList)
}

pub fn allows_src_dst(command: &Command) -> bool {
    matches!(command, Command::EdgeList)
}

pub fn allows_claim_node(command: &Command) -> bool {
    matches!(command, Command::ClaimList)
}

pub fn allows_after(command: &Command) -> bool {
    matches!(command, Command::EventList)
}

pub fn allows_window(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeList
            | Command::NodeReady
            | Command::NodeUnclaimed
            | Command::EdgeList
            | Command::EventList
    )
}

pub fn allows_strict(command: &Command) -> bool {
    matches!(
        command,
        Command::NodeList
            | Command::NodeReady
            | Command::NodeUnclaimed
            | Command::EdgeList
            | Command::ClaimList
            | Command::UnknownKinds
    )
}

pub fn command_flags(command: &Command) -> Vec<&'static str> {
    let mut flags = global_flags();
    flags.push("--wait");
    push_command_flags(command, &mut flags);
    flags
}

fn global_flags() -> Vec<&'static str> {
    vec![
        "--dir",
        "--format",
        "--now",
        "--as-of",
        "--help",
        "-h",
        "--version",
        "-V",
    ]
}

fn push_command_flags(command: &Command, flags: &mut Vec<&'static str>) {
    if allows_value(command) {
        flags.push("--value");
    }
    if allows_value_file(command) {
        flags.push("--value-file");
    }
    if allows_key(command) {
        flags.push("--key");
    }
    if allows_src_key(command) {
        flags.push("--src-key");
    }
    if allows_dst_key(command) {
        flags.push("--dst-key");
    }
    if allows_node_key(command) {
        flags.push("--node-key");
    }
    push_batch_flags(command, flags);
    if allows_kind(command) {
        flags.push("--kind");
    }
    push_filter_flags(command, flags);
    if needs_expires(command) {
        flags.push("--expires-at");
        flags.push("--ttl-ms");
    }
}

fn push_batch_flags(command: &Command, flags: &mut Vec<&'static str>) {
    if allows_expect_last_id(command) {
        flags.push("--expect-last-id");
    }
    if allows_replay(command) {
        flags.push("--replay");
    }
}

fn push_filter_flags(command: &Command, flags: &mut Vec<&'static str>) {
    push_kind_filter_flags(command, flags);
    push_lookup_filter_flags(command, flags);
    push_window_filter_flags(command, flags);
}

fn push_kind_filter_flags(command: &Command, flags: &mut Vec<&'static str>) {
    if allows_all_of(command) {
        flags.push("--all-of");
    }
    if allows_exclude_kind(command) {
        flags.push("--exclude-kind");
    }
    if allows_depends_on(command) {
        flags.push("--depends-on");
        flags.push("--done-kind");
    }
    if allows_value_kind(command) {
        flags.push("--value-kind");
    }
}

fn push_lookup_filter_flags(command: &Command, flags: &mut Vec<&'static str>) {
    if allows_src_dst(command) {
        flags.push("--src");
        flags.push("--dst");
    }
    if allows_claim_node(command) {
        flags.push("--node");
    }
    if allows_after(command) {
        flags.push("--after");
    }
}

fn push_window_filter_flags(command: &Command, flags: &mut Vec<&'static str>) {
    if allows_window(command) {
        flags.push("--limit");
        flags.push("--tail");
        if !matches!(command, Command::EventList) {
            flags.push("--ids-only");
        }
    }
    if allows_strict(command) {
        flags.push("--strict");
    }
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
        "flygraph [--dir PATH] [--format json|text] [--now MS] [--as-of ID] [--wait MS] <command>\ninit\nstatus\nstore\nclock\nvocab add <kind>\nvocab retire <kind>\nvocab list\nnode create [--key KEY] --kind KIND[=VALUE]... [--value TEXT] [--value-file PATH]\nnode set-kind <node>|--key KEY --kind KIND[=VALUE] [--value TEXT] [--value-file PATH]\nnode unset-kind <node>|--key KEY --kind KIND\nnode retire <node>|--key KEY\nnode get <node>|--key KEY\nnode list [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--value TEXT] [--value-kind KIND] [--key KEY] [--limit N] [--tail N] [--ids-only] [--strict]\nnode ready [--depends-on KIND]... [--done-kind KIND]... [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]\nnode unclaimed [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict]\nnode history <node>|--key KEY\nedge record <src>|--src-key KEY <dst>|--dst-key KEY <kind>\nedge label <edge> <kind>\nedge retire <edge>\nedge get <edge>\nedge list [--kind KIND]... [--src ID] [--src-key KEY] [--dst ID] [--dst-key KEY] [--limit N] [--tail N] [--ids-only] [--strict]\nedge history <edge>\nclaim acquire <node>|--node-key KEY <holder> --expires-at MS|--ttl-ms MS\nclaim transfer <claim> <holder> --expires-at MS|--ttl-ms MS\nclaim retire <claim>\nclaim get <claim>\nclaim list [--node ID] [--node-key KEY] [--kind KIND]... [--strict]\nclaim history <claim>\nevent list [--after ID] [--limit N] [--tail N]\nbatch [--expect-last-id N] [--replay]\nexport-v1 [DIR]\nentity <id>\nunknown-kinds [--kind KIND]... [--strict]\nhelp [<group> [<subcommand>]]\n",
    );
    text.push_str(alias_help());
    text.push_str(flag_repeat_help());
    text.push_str(depends_on_help());
    text.push_str(value_help());
    text.push_str(skill_help());
    text
}

fn group_help(group: &str) -> String {
    match group {
        "init" => String::from("flygraph init [--wait MS]\n"),
        "status" => status_store_help("flygraph status [--as-of ID] [--wait MS]\n"),
        "store" => status_store_help("flygraph store [--as-of ID] [--wait MS]\n"),
        "clock" => String::from("flygraph clock [--as-of ID] [--wait MS]\n"),
        "batch" => {
            let mut text = String::from(
                "flygraph batch [--expect-last-id N] [--replay] [--wait MS]\nbatch reads a JSON array or JSON lines from stdin\nbatch --replay reads each op time and writes that time\n",
            );
            text.push_str(vocab_help());
            text
        }
        "export-v1" => String::from(
            "flygraph export-v1 [DIR]\nexport-v1 reads a version 1 log and writes batch --replay ops\n",
        ),
        "entity" => String::from("entity <id> [--as-of ID]\n"),
        "unknown-kinds" => String::from("unknown-kinds [--kind KIND]... [--strict] [--as-of ID]\n"),
        "vocab" => String::from("vocab add <kind>\nvocab retire <kind>\nvocab list [--as-of ID]\n"),
        "node" => node_group_help(),
        "edge" => edge_group_help(),
        "claim" => String::from(
            "claim acquire <node>|--node-key KEY <holder> --expires-at MS|--ttl-ms MS\nclaim transfer <claim> <holder> --expires-at MS|--ttl-ms MS\nclaim retire <claim>\nclaim get <claim> [--as-of ID]\nclaim list [--node ID] [--node-key KEY] [--kind KIND]... [--strict] [--as-of ID]\nclaim history <claim> [--as-of ID]\nrequired flags: --expires-at MS or --ttl-ms MS\n",
        ),
        "event" => String::from("event list [--after ID] [--limit N] [--tail N] [--as-of ID]\n"),
        _ => global_help(),
    }
}

fn command_help(group: &str, sub: &str) -> String {
    match (group, sub) {
        ("vocab", "add") => String::from("vocab add <kind>\nempty kind is emptyKind\n"),
        ("vocab", "retire") => String::from("vocab retire <kind>\n"),
        ("vocab", "list") => String::from("vocab list [--as-of ID]\n"),
        ("node", "create") => node_create_help(),
        ("node", "set-kind") => {
            let mut text = String::from(
                "node set-kind <node>|--key KEY --kind KIND[=VALUE] [--value TEXT] [--value-file PATH]\nset-kind writes one kind and does not remove other kinds\n--kind KIND=VALUE sets that kind value\n",
            );
            text.push_str(vocab_help());
            text
        }
        ("node", "unset-kind") => String::from(
            "node unset-kind <node>|--key KEY --kind KIND\na live node may keep zero kinds\n",
        ),
        ("node", "retire") => String::from("node retire <node>|--key KEY\n"),
        ("node", "get") => String::from("node get <node>|--key KEY [--as-of ID]\n"),
        ("node", "list") => node_window_help(
            "node list [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--value TEXT] [--value-kind KIND] [--key KEY] [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\n",
        ),
        ("node", "ready") => ready_help(),
        ("node", "unclaimed") => node_window_help(
            "node unclaimed [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\n",
        ),
        ("node", "history") => String::from("node history <node>|--key KEY [--as-of ID]\n"),
        ("edge", "record") => {
            let mut text =
                String::from("edge record <src>|--src-key KEY <dst>|--dst-key KEY <kind>\n");
            text.push_str(vocab_help());
            text
        }
        ("edge", "label") => {
            let mut text = String::from("edge label <edge> <kind>\n");
            text.push_str(vocab_help());
            text
        }
        ("edge", "retire") => String::from("edge retire <edge>\n"),
        ("edge", "get") => String::from("edge get <edge> [--as-of ID]\n"),
        ("edge", "list") => kind_list_help(
            "edge list [--kind KIND]... [--src ID] [--src-key KEY] [--dst ID] [--dst-key KEY] [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\n",
        ),
        ("edge", "history") => String::from("edge history <edge> [--as-of ID]\n"),
        ("claim", "acquire") => String::from(
            "claim acquire <node>|--node-key KEY <holder> --expires-at MS|--ttl-ms MS\nrequired flags: --expires-at MS or --ttl-ms MS\n",
        ),
        ("claim", "transfer") => String::from(
            "claim transfer <claim> <holder> --expires-at MS|--ttl-ms MS\nrequired flags: --expires-at MS or --ttl-ms MS\n",
        ),
        ("claim", "retire") => String::from("claim retire <claim>\n"),
        ("claim", "get") => String::from("claim get <claim> [--as-of ID]\n"),
        ("claim", "list") => String::from(
            "claim list [--node ID] [--node-key KEY] [--kind KIND]... [--strict] [--as-of ID]\n",
        ),
        ("claim", "history") => String::from("claim history <claim> [--as-of ID]\n"),
        ("event", "list") => {
            String::from("event list [--after ID] [--limit N] [--tail N] [--as-of ID]\n")
        }
        _ => group_help(group),
    }
}

fn node_create_help() -> String {
    let mut text = String::from(
        "node create [--key KEY] --kind KIND[=VALUE]... [--value TEXT] [--value-file PATH]\n",
    );
    text.push_str(value_help());
    text.push_str(vocab_help());
    text
}

fn status_store_help(line: &str) -> String {
    let mut text = String::from(line);
    text.push_str(alias_help());
    text
}

fn node_group_help() -> String {
    let mut text = String::from(
        "node create [--key KEY] --kind KIND[=VALUE]... [--value TEXT] [--value-file PATH]\nnode set-kind <node>|--key KEY --kind KIND[=VALUE] [--value TEXT] [--value-file PATH]\nnode unset-kind <node>|--key KEY --kind KIND\nnode retire <node>|--key KEY\nnode get <node>|--key KEY [--as-of ID]\nnode list [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--value TEXT] [--value-kind KIND] [--key KEY] [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\nnode ready [--depends-on KIND]... [--done-kind KIND]... [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\nnode unclaimed [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\nnode history <node>|--key KEY [--as-of ID]\n",
    );
    text.push_str(flag_repeat_help());
    text.push_str(depends_on_help());
    text.push_str(value_help());
    text.push_str(vocab_help());
    text
}

fn edge_group_help() -> String {
    let mut text = String::from(
        "edge record <src>|--src-key KEY <dst>|--dst-key KEY <kind>\nedge label <edge> <kind>\nedge retire <edge>\nedge get <edge> [--as-of ID]\nedge list [--kind KIND]... [--src ID] [--src-key KEY] [--dst ID] [--dst-key KEY] [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\nedge history <edge> [--as-of ID]\n",
    );
    text.push_str("repeatable flags: --kind\n");
    text.push_str(repeated_flag_help());
    text.push_str(vocab_help());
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
    text.push_str("repeatable flags: --all-of --kind --exclude-kind\n");
    text.push_str(repeated_flag_help());
    text
}

fn ready_help() -> String {
    let mut text = String::from(
        "node ready [--depends-on KIND]... [--done-kind KIND]... [--all-of KIND]... [--kind KIND]... [--exclude-kind KIND]... [--limit N] [--tail N] [--ids-only] [--strict] [--as-of ID]\n",
    );
    text.push_str(flag_repeat_help());
    text.push_str(depends_on_help());
    text
}

fn vocab_help() -> &'static str {
    "register each kind with vocab add before use\n"
}

fn alias_help() -> &'static str {
    "status and store are aliases\n"
}

fn flag_repeat_help() -> &'static str {
    "repeatable flags: --depends-on --done-kind --all-of --kind --exclude-kind\nrepeatedFlag: --dir --format\n"
}

fn repeated_flag_help() -> &'static str {
    "repeatedFlag: --dir --format\n"
}

fn depends_on_help() -> &'static str {
    "--depends-on KIND: src depends on dst\nempty --depends-on uses every active edge kind\nedge record SRC DST KIND blocks SRC while DST is live and DST has no --done-kind\n--done-kind KIND: a live dst with that kind does not block\n--done-kind KIND: a node with that kind is not ready\n"
}

fn value_help() -> &'static str {
    "a value that starts with -- needs --value=--TEXT\n--value-file PATH reads the value from a file\n--value-file - reads the value from stdin\n--format text is not line-parseable when a value contains a newline\nJSON is the parseable form\n"
}

fn skill_help() -> &'static str {
    "agent skills: https://github.com/flygraph-ai/skills\n"
}

fn exit_help() -> &'static str {
    "exit 0 ok\nexit 2 invalidInput\nexit 3 notFound\nexit 4 conflict\nexit 5 invariant\nexit 6 storage\nunexpectedArg names a surplus positional argument\n"
}

fn hint_for_topic(topic: &[String]) -> &'static str {
    match topic.first().map(String::as_str) {
        Some("vocab") => "add retire list",
        Some("node") => "create set-kind unset-kind retire get list ready unclaimed history",
        Some("edge") => "record label retire get list history",
        Some("claim") => "acquire transfer retire get list history",
        Some("event") => "list",
        _ => GROUPS,
    }
}

pub fn valid_flags(positionals: &[String]) -> Vec<&'static str> {
    let mut flags = global_flags();
    flags.push("--wait");
    match (
        positionals.first().map(String::as_str),
        positionals.get(1).map(String::as_str),
    ) {
        (Some("node"), Some("create" | "set-kind")) => {
            flags.push("--kind");
            flags.push("--value");
            flags.push("--value-file");
            flags.push("--key");
        }
        (Some("node"), Some("unset-kind" | "retire" | "history")) => {
            flags.push("--key");
            if positionals.get(1).map(String::as_str) == Some("unset-kind") {
                flags.push("--kind");
            }
        }
        (Some("node"), Some("get" | "list")) => {
            flags.push("--key");
            if positionals.get(1).map(String::as_str) == Some("list") {
                push_list_flags(&mut flags);
                flags.push("--value");
                flags.push("--value-kind");
            }
        }
        (Some("node"), Some("unclaimed")) => push_list_flags(&mut flags),
        (Some("node"), Some("ready")) => {
            flags.push("--depends-on");
            flags.push("--done-kind");
            push_list_flags(&mut flags);
        }
        (Some("edge"), Some("record")) => {
            flags.push("--src-key");
            flags.push("--dst-key");
        }
        (Some("edge"), Some("list")) => {
            flags.push("--kind");
            flags.push("--src");
            flags.push("--dst");
            flags.push("--src-key");
            flags.push("--dst-key");
            flags.push("--limit");
            flags.push("--tail");
            flags.push("--ids-only");
            flags.push("--strict");
        }
        (Some("claim"), Some("acquire")) => {
            flags.push("--node-key");
            flags.push("--expires-at");
            flags.push("--ttl-ms");
        }
        (Some("claim"), Some("transfer")) => {
            flags.push("--expires-at");
            flags.push("--ttl-ms");
        }
        (Some("claim"), Some("list")) => {
            flags.push("--node");
            flags.push("--node-key");
            flags.push("--kind");
            flags.push("--strict");
        }
        (Some("batch"), _) => {
            flags.push("--expect-last-id");
            flags.push("--replay");
        }
        (Some("event"), Some("list")) => {
            flags.push("--after");
            flags.push("--limit");
            flags.push("--tail");
        }
        (Some("unknown-kinds"), _) => {
            flags.push("--kind");
            flags.push("--strict");
        }
        _ => {}
    }
    flags
}

fn push_list_flags(flags: &mut Vec<&'static str>) {
    flags.push("--all-of");
    flags.push("--kind");
    flags.push("--exclude-kind");
    flags.push("--limit");
    flags.push("--tail");
    flags.push("--ids-only");
    flags.push("--strict");
}

pub fn require_command_args(invocation: &Invocation, command: &Command) -> CliResult<()> {
    match command {
        Command::NodeSetKind { node }
        | Command::NodeUnsetKind { node }
        | Command::NodeRetire { node }
        | Command::NodeHistory { node } => require_node_or_key(*node, invocation.key.as_deref()),
        Command::NodeGet { node } => require_node_or_key(*node, invocation.key.as_deref()),
        Command::EdgeRecord { src, dst, kind } => {
            require_edge_record(*src, *dst, kind.as_deref(), invocation)
        }
        Command::EdgeLabel { edge, kind } => {
            require_id(*edge, "edge")?;
            require_text(kind.as_deref(), "edge label")
        }
        Command::EdgeRetire { edge }
        | Command::EdgeGet { edge }
        | Command::EdgeHistory { edge } => require_id(*edge, "id"),
        Command::ClaimAcquire { node, holder } => {
            require_claim_node(*node, invocation.node_key.as_deref())?;
            require_text(holder.as_deref(), "claim acquire")
        }
        Command::ClaimTransfer { claim, holder } => {
            require_id(*claim, "id")?;
            require_text(holder.as_deref(), "claim transfer")
        }
        Command::ClaimRetire { claim }
        | Command::ClaimGet { claim }
        | Command::ClaimHistory { claim } => require_id(*claim, "id"),
        Command::Entity { id } => require_id(*id, "id"),
        _ => Ok(()),
    }
}

fn require_node_or_key(node: Option<u64>, key: Option<&str>) -> CliResult<()> {
    match (node, key) {
        (Some(_), Some(_)) => Err(Fail::usage("exclusiveFlag", "id --key")),
        (Some(_), None) | (None, Some(_)) => Ok(()),
        (None, None) => Err(Fail::usage("missingArg", "id")),
    }
}

fn require_claim_node(node: Option<u64>, key: Option<&str>) -> CliResult<()> {
    match (node, key) {
        (Some(_), Some(_)) => Err(Fail::usage("exclusiveFlag", "node --node-key")),
        (Some(_), None) | (None, Some(_)) => Ok(()),
        (None, None) => Err(Fail::usage("missingArg", "claim acquire")),
    }
}

fn require_edge_record(
    src: Option<u64>,
    dst: Option<u64>,
    kind: Option<&str>,
    invocation: &Invocation,
) -> CliResult<()> {
    require_endpoint(src, invocation.src_key.as_deref(), "src", "--src-key")?;
    require_endpoint(dst, invocation.dst_key.as_deref(), "dst", "--dst-key")?;
    require_text(kind, "edge record")
}

fn require_endpoint(
    id: Option<u64>,
    key: Option<&str>,
    missing: &'static str,
    flag: &'static str,
) -> CliResult<()> {
    match (id, key) {
        (Some(_), Some(_)) => Err(Fail::usage("exclusiveFlag", &format!("{missing} {flag}"))),
        (Some(_), None) | (None, Some(_)) => Ok(()),
        (None, None) => Err(Fail::usage("missingArg", missing)),
    }
}

fn require_id(id: Option<u64>, missing: &'static str) -> CliResult<()> {
    match id {
        Some(_) => Ok(()),
        None => Err(Fail::usage("missingArg", missing)),
    }
}

fn require_text(value: Option<&str>, missing: &'static str) -> CliResult<()> {
    match value {
        Some(_) => Ok(()),
        None => Err(Fail::usage("missingArg", missing)),
    }
}
