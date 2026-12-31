use crate::args::{
    Command, Format, Invocation, allows_after, allows_all_of, allows_claim_node, allows_depends_on,
    allows_done_kind, allows_dst_key, allows_exclude_kind, allows_expect_last_id, allows_key,
    allows_kind, allows_node_key, allows_replay, allows_src_dst, allows_src_key, allows_strict,
    allows_ttl_ms, allows_value, allows_value_file, allows_value_kind, allows_window,
    command_flags, help_for, is_write, needs_expires, parse, require_command_args,
};
use crate::batch::{parse_batch, parse_batch_replay};
use crate::clock::CliClock;
use crate::emit::{self, ListMeta};
use crate::fail::{CliResult, Fail, io_fail};
use flygraph_core::{
    ClaimId, CoreError, EdgeId, EdgeView, EntityType, EventId, Graph, GraphFail, HEADER_LEN,
    HeaderError, KeyLookup, LogEvent, NodeId, NodeRef, NodeView, State, WriteOp, claims_filtered,
    decode_header, edges_filtered, entity_type, export_v1_store, key_lookup, kinds_of, node_view,
    nodes_filtered, observation_time, read_frame, ready_filtered, unclaimed_filtered,
    unknown_kinds,
};
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;

const HINT_LEGACY: &str =
    "legacy flygraph.db store; v2 uses log; read docs/guide.md for the 0.2.0 migration recipe";
const HINT_V1: &str = "format version 1 is not supported; use a v2 store; run flygraph export-v1 to write batch --replay ops";
const HINT_LOCK: &str = "the lock file is absent";
const HINT_TORN: &str = "the log ends with an incomplete frame";

pub fn main_exit() -> u8 {
    match utf8_args() {
        Ok(args) => finish(run(&args)),
        Err(fail) => finish(Err(fail)),
    }
}

fn utf8_args() -> CliResult<Vec<String>> {
    let mut args = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.into_string() {
            Ok(text) => args.push(text),
            Err(_) => return Err(Fail::usage("invalidUtf8", "invalid UTF-8 argument")),
        }
    }
    Ok(args)
}

fn finish(result: CliResult<()>) -> u8 {
    match result {
        Ok(()) => 0,
        Err(fail) => {
            let _ = write_err(&fail);
            fail.exit
        }
    }
}

fn run(args: &[String]) -> CliResult<()> {
    let invocation = match parse(args) {
        Ok(invocation) => invocation,
        Err(fail) => return Err(parse_fail(args, fail)),
    };
    if invocation.help {
        let text = help_for(&invocation.help_topic);
        return write_chosen(
            invocation.format,
            || emit::help_json(&text),
            || text.clone(),
        );
    }
    if invocation.version {
        return write_chosen(invocation.format, emit::version_json, || {
            String::from(env!("CARGO_PKG_VERSION"))
        });
    }
    execute(&invocation)
}

fn parse_fail(args: &[String], mut fail: Box<Fail>) -> Box<Fail> {
    if write_args(args) && fail.repairs.is_none() {
        fail.set_lifecycle(None, Vec::new());
    }
    fail
}

fn write_args(args: &[String]) -> bool {
    let mut prev = "";
    for arg in args {
        if write_pair(prev, arg) {
            return true;
        }
        if !arg.starts_with('-') {
            prev = arg;
        }
    }
    false
}

fn write_pair(prev: &str, arg: &str) -> bool {
    matches!(
        (prev, arg),
        (_, "init" | "batch")
            | ("vocab", "add" | "retire")
            | ("node", "create" | "set-kind" | "unset-kind" | "retire")
            | ("edge", "record" | "label" | "retire")
            | ("claim", "acquire" | "transfer" | "retire")
    )
}

fn execute(invocation: &Invocation) -> CliResult<()> {
    let command = match &invocation.command {
        Some(command) => command,
        None => return Err(Fail::usage("missingCommand", "command")),
    };
    let write = matches!(command, Command::Init) || is_write(command);
    attach_write_repairs(write, execute_command(invocation, command))
}

fn execute_command(invocation: &Invocation, command: &Command) -> CliResult<()> {
    check_flags(invocation, command)?;
    require_command_args(invocation, command)?;
    let clock =
        CliClock::from_flag(invocation.now).map_err(|_| Fail::usage("now", "FLYGRAPH_NOW"))?;
    if matches!(command, Command::Init) {
        return run_init(invocation, clock);
    }
    if let Command::ExportV1 { dir } = command {
        return run_export_v1(invocation, dir.as_deref());
    }
    if is_write(command) {
        run_write(invocation, command, clock)
    } else {
        run_read(invocation, command, clock)
    }
}

fn attach_write_repairs(write: bool, result: CliResult<()>) -> CliResult<()> {
    match result {
        Ok(()) => Ok(()),
        Err(mut fail) => {
            if write && fail.repairs.is_none() {
                fail.set_lifecycle(None, Vec::new());
            }
            Err(fail)
        }
    }
}

fn check_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if invocation.as_of.is_some() && is_write(command) {
        return Err(Fail::usage("asOfWrite", "--as-of"));
    }
    check_value_flags(invocation, command)?;
    check_lookup_flags(invocation, command)?;
    check_key_flags(invocation, command)?;
    check_expiry_flags(invocation, command)?;
    check_filter_flags(invocation, command)?;
    check_window_flags(invocation, command)
}

fn unexpected(command: &Command, flag: &str) -> Box<Fail> {
    let flags = command_flags(command);
    Fail::usage_flags("unexpectedFlag", flag, &flags)
}

fn check_value_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if invocation.value.is_some() && !allows_value(command) {
        return Err(unexpected(command, "--value"));
    }
    if invocation.value_file.is_some() && !allows_value_file(command) {
        return Err(unexpected(command, "--value-file"));
    }
    if invocation.value.is_some() && invocation.value_file.is_some() {
        return Err(Fail::usage("exclusiveFlag", "--value --value-file"));
    }
    if invocation.key.is_some() && !allows_key(command) {
        return Err(unexpected(command, "--key"));
    }
    Ok(())
}

fn check_lookup_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if invocation.src.is_some() && !allows_src_dst(command) {
        return Err(unexpected(command, "--src"));
    }
    if invocation.dst.is_some() && !allows_src_dst(command) {
        return Err(unexpected(command, "--dst"));
    }
    if invocation.node.is_some() && !allows_claim_node(command) {
        return Err(unexpected(command, "--node"));
    }
    if invocation.expect_last_id.is_some() && !allows_expect_last_id(command) {
        return Err(unexpected(command, "--expect-last-id"));
    }
    if invocation.replay && !allows_replay(command) {
        return Err(unexpected(command, "--replay"));
    }
    if invocation.after.is_some() && !allows_after(command) {
        return Err(unexpected(command, "--after"));
    }
    if invocation.value_kind.is_some() && !allows_value_kind(command) {
        return Err(unexpected(command, "--value-kind"));
    }
    if invocation.value_kind.is_some() && invocation.value.is_none() {
        return Err(Fail::usage_flags("missingFlag", "--value", &["--value"]));
    }
    Ok(())
}

fn check_key_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if invocation.src_key.is_some() && !allows_src_key(command) {
        return Err(unexpected(command, "--src-key"));
    }
    if invocation.dst_key.is_some() && !allows_dst_key(command) {
        return Err(unexpected(command, "--dst-key"));
    }
    if invocation.node_key.is_some() && !allows_node_key(command) {
        return Err(unexpected(command, "--node-key"));
    }
    if invocation.src.is_some() && invocation.src_key.is_some() {
        return Err(Fail::usage("exclusiveFlag", "--src --src-key"));
    }
    if invocation.dst.is_some() && invocation.dst_key.is_some() {
        return Err(Fail::usage("exclusiveFlag", "--dst --dst-key"));
    }
    if invocation.node.is_some() && invocation.node_key.is_some() {
        return Err(Fail::usage("exclusiveFlag", "--node --node-key"));
    }
    Ok(())
}

fn check_expiry_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if invocation.expires_at.is_some() && !needs_expires(command) {
        return Err(unexpected(command, "--expires-at"));
    }
    if invocation.ttl_ms.is_some() && !allows_ttl_ms(command) {
        return Err(unexpected(command, "--ttl-ms"));
    }
    if !needs_expires(command) {
        return Ok(());
    }
    match (invocation.expires_at, invocation.ttl_ms) {
        (Some(_), None) | (None, Some(_)) => Ok(()),
        (None, None) => Err(Fail::usage_flags(
            "missingFlag",
            "--expires-at",
            &["--expires-at", "--ttl-ms"],
        )),
        (Some(_), Some(_)) => Err(Fail::usage("exclusiveFlag", "--expires-at --ttl-ms")),
    }
}

fn check_filter_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if !invocation.depends_on.is_empty() && !allows_depends_on(command) {
        return Err(unexpected(command, "--depends-on"));
    }
    if !invocation.done_kinds.is_empty() && !allows_done_kind(command) {
        return Err(unexpected(command, "--done-kind"));
    }
    if !invocation.kinds.is_empty() && !allows_kind(command) {
        return Err(unexpected(command, "--kind"));
    }
    if !invocation.all_of.is_empty() && !allows_all_of(command) {
        return Err(unexpected(command, "--all-of"));
    }
    if !invocation.exclude_kinds.is_empty() && !allows_exclude_kind(command) {
        return Err(unexpected(command, "--exclude-kind"));
    }
    if invocation.strict && !allows_strict(command) {
        return Err(unexpected(command, "--strict"));
    }
    Ok(())
}

fn check_window_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if invocation.limit.is_some() && invocation.tail.is_some() {
        return Err(Fail::usage("exclusiveFlag", "--limit --tail"));
    }
    if invocation.limit.is_some() && !allows_window(command) {
        return Err(unexpected(command, "--limit"));
    }
    if invocation.tail.is_some() && !allows_window(command) {
        return Err(unexpected(command, "--tail"));
    }
    if invocation.ids_only && !allows_window(command) {
        return Err(unexpected(command, "--ids-only"));
    }
    if invocation.ids_only && matches!(command, Command::EventList) {
        return Err(unexpected(command, "--ids-only"));
    }
    Ok(())
}

fn run_init(invocation: &Invocation, clock: CliClock) -> CliResult<()> {
    let graph = open_create(invocation, clock)?;
    write_init(invocation, &graph)
}

fn open_create(invocation: &Invocation, clock: CliClock) -> CliResult<Graph> {
    let opened = match invocation.wait_ms {
        Some(wait_ms) => Graph::create_wait_report(&invocation.dir, wait_ms, clock),
        None => Graph::try_create_report(&invocation.dir, clock),
    };
    opened.map_err(|fail| graph_fail(invocation, fail, true))
}

fn open_write(invocation: &Invocation, clock: CliClock) -> CliResult<Graph> {
    let opened = match invocation.wait_ms {
        Some(wait_ms) => Graph::try_open_wait_report(&invocation.dir, wait_ms, clock),
        None => Graph::try_open_report(&invocation.dir, clock),
    };
    opened.map_err(|fail| graph_fail(invocation, fail, true))
}

fn open_read(invocation: &Invocation, clock: CliClock) -> CliResult<Graph> {
    let opened = match invocation.wait_ms {
        Some(wait_ms) => Graph::open_shared_wait_report(&invocation.dir, wait_ms, clock),
        None => Graph::open_shared_report(&invocation.dir, clock),
    };
    opened.map_err(|fail| graph_fail(invocation, fail, false))
}

fn graph_fail(invocation: &Invocation, report: GraphFail, write: bool) -> Box<Fail> {
    let mut fail = open_fail(invocation, report.error);
    if write {
        fail.set_lifecycle(None, report.repairs);
    }
    fail
}

fn open_fail(invocation: &Invocation, error: CoreError) -> Box<Fail> {
    let mut fail = Fail::from_core(error);
    if fail.code == "badVersion" {
        fail.set_hint(HINT_V1);
    }
    if fail.code == "legacyStore" {
        fail.set_hint(HINT_LEGACY);
    }
    if fail.code == "lockMissing" || fail.code == "torn" {
        fail.set_hint(&repair_hint(invocation, &fail.code));
    }
    fail
}

fn repair_hint(invocation: &Invocation, code: &str) -> String {
    if init_repairs(&invocation.dir) {
        init_hint(invocation)
    } else if code == "lockMissing" {
        String::from(HINT_LOCK)
    } else {
        String::from(HINT_TORN)
    }
}

fn init_hint(invocation: &Invocation) -> String {
    if invocation.dir_set {
        format!(
            "run flygraph --dir {} init to repair the store",
            shell_quote(&invocation.dir.to_string_lossy())
        )
    } else {
        String::from("run flygraph init to repair the store")
    }
}

fn shell_quote(text: &str) -> String {
    let mut out = String::from("'");
    for ch in text.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

fn init_repairs(dir: &Path) -> bool {
    let bytes = match fs::read(dir.join("log")) {
        Ok(bytes) => bytes,
        Err(_) => return false,
    };
    match decode_header(&bytes) {
        Ok(_) => repairable_log(&bytes),
        Err(HeaderError::CorruptHeader) | Err(HeaderError::BadVersion) => false,
    }
}

fn repairable_log(bytes: &[u8]) -> bool {
    if log_halted(bytes) {
        return false;
    }
    let events = kept_events(bytes);
    if events.is_empty() {
        return true;
    }
    flygraph_core::replay(&events).fault.is_none()
}

fn kept_events(bytes: &[u8]) -> Vec<LogEvent> {
    let mut events = Vec::new();
    if bytes.len() < HEADER_LEN {
        return events;
    }
    let mut offset = HEADER_LEN;
    while offset < bytes.len() {
        match read_frame(&bytes[offset..]) {
            flygraph_core::FrameRead::Got {
                events: frame,
                rest,
            } => {
                events.extend(frame);
                offset = bytes.len() - rest.len();
            }
            flygraph_core::FrameRead::Eof
            | flygraph_core::FrameRead::Torn
            | flygraph_core::FrameRead::Corrupt(_) => return events,
        }
    }
    events
}

fn log_halted(bytes: &[u8]) -> bool {
    if bytes.len() < HEADER_LEN {
        return false;
    }
    let mut offset = HEADER_LEN;
    while offset < bytes.len() {
        match read_frame(&bytes[offset..]) {
            flygraph_core::FrameRead::Got { rest, .. } => {
                offset = bytes.len() - rest.len();
            }
            flygraph_core::FrameRead::Eof | flygraph_core::FrameRead::Torn => return false,
            flygraph_core::FrameRead::Corrupt(_) => return true,
        }
    }
    false
}

fn run_write(invocation: &Invocation, command: &Command, clock: CliClock) -> CliResult<()> {
    shape_write(invocation, command)?;
    let preloaded = preload_write(invocation, command)?;
    let mut graph = open_write(invocation, clock)?;
    if let Preloaded::Batch(parsed) = preloaded {
        return run_batch(invocation, &mut graph, parsed);
    }
    let value = match preloaded {
        Preloaded::Value(value) => value,
        Preloaded::Batch(_) => None,
    };
    let ops = match write_ops(command, invocation, &graph, value) {
        Ok(ops) => ops,
        Err(fail) => return Err(attach_graph_repairs(fail, &graph)),
    };
    let ids = match graph.write_batch_ref(&ops) {
        Ok(ids) => ids,
        Err(error) => return Err(write_fail(&graph, command, single_write_error(error))),
    };
    let id = match ids.first() {
        Some(id) => id.get(),
        None => return Err(Fail::usage("write", "id")),
    };
    write_chosen_repairs(
        invocation.format,
        || emit::ok_id(id, graph.repairs()),
        || emit::text_ok_id(id, graph.repairs()),
        graph.repairs(),
    )
}

enum ParsedBatch {
    Live(Vec<WriteOp>),
    Replay(Vec<(i64, WriteOp)>),
}

fn read_batch(invocation: &Invocation) -> CliResult<ParsedBatch> {
    let text = read_stdin()?;
    if invocation.replay {
        Ok(ParsedBatch::Replay(parse_batch_replay(&text)?))
    } else {
        Ok(ParsedBatch::Live(parse_batch(&text)?))
    }
}

enum Preloaded {
    Batch(ParsedBatch),
    Value(Option<String>),
}

fn preload_write(invocation: &Invocation, command: &Command) -> CliResult<Preloaded> {
    if matches!(command, Command::Batch) {
        return Ok(Preloaded::Batch(read_batch(invocation)?));
    }
    if allows_value(command) || allows_value_file(command) {
        return Ok(Preloaded::Value(read_value(invocation)?));
    }
    Ok(Preloaded::Value(None))
}

fn run_batch(invocation: &Invocation, graph: &mut Graph, parsed: ParsedBatch) -> CliResult<()> {
    let ids = match parsed {
        ParsedBatch::Replay(ops) => {
            match graph.write_batch_timed(&ops, invocation.expect_last_id) {
                Ok(ids) => ids,
                Err(error) => return Err(write_fail(graph, &Command::Batch, error)),
            }
        }
        ParsedBatch::Live(ops) => {
            match graph.write_batch_ref_expect(&ops, invocation.expect_last_id) {
                Ok(ids) => ids,
                Err(error) => return Err(write_fail(graph, &Command::Batch, error)),
            }
        }
    };
    let raw: Vec<u64> = ids.iter().map(|id| id.get()).collect();
    write_batch_out(invocation.format, &raw, graph.repairs())
}

fn write_batch_out(
    format: Format,
    ids: &[u64],
    repairs: &[flygraph_core::Repair],
) -> CliResult<()> {
    match format {
        Format::Json => {
            write_stream_repairs(repairs, |out| emit::write_batch_json(out, ids, repairs))
        }
        Format::Text => {
            write_stream_repairs(repairs, |out| emit::write_text_ids_line(out, ids, repairs))
        }
    }
}

fn attach_graph_repairs(mut fail: Box<Fail>, graph: &Graph) -> Box<Fail> {
    fail.set_lifecycle(None, graph.repairs().to_vec());
    fail
}

fn shape_write(invocation: &Invocation, command: &Command) -> CliResult<()> {
    match command {
        Command::NodeCreate => shape_create(invocation),
        Command::NodeSetKind { .. } => shape_set_kind(invocation),
        Command::NodeUnsetKind { .. } => {
            let _ = one_kind(invocation)?;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn shape_set_kind(invocation: &Invocation) -> CliResult<()> {
    let (_, inline) = one_kind_pair(invocation)?;
    if inline.is_some() && (invocation.value.is_some() || invocation.value_file.is_some()) {
        return Err(Fail::usage("exclusiveFlag", "--value --kind KIND=VALUE"));
    }
    Ok(())
}

fn shape_create(invocation: &Invocation) -> CliResult<()> {
    if invocation.kinds.is_empty() {
        return Err(Fail::usage_flags("missingFlag", "--kind", &["--kind"]));
    }
    for raw in &invocation.kinds {
        let (kind, _) = split_kind(raw);
        if kind.is_empty() {
            return Err(Fail::usage("emptyKind", "--kind"));
        }
    }
    Ok(())
}

fn run_export_v1(invocation: &Invocation, dir: Option<&Path>) -> CliResult<()> {
    let path = export_dir(invocation, dir)?;
    let exported = export_v1_store(&path).map_err(|error| export_fail(&path, error))?;
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_export_v1_json(out, &exported)),
        Format::Text => write_stream(|out| emit::write_export_v1_text(out, &exported)),
    }
}

fn export_dir(invocation: &Invocation, dir: Option<&Path>) -> CliResult<std::path::PathBuf> {
    match dir {
        Some(path) if path.as_os_str().is_empty() => Err(Fail::usage("emptyDir", "DIR")),
        Some(path) => Ok(path.to_path_buf()),
        None => Ok(invocation.dir.clone()),
    }
}

fn export_fail(_dir: &Path, error: CoreError) -> Box<Fail> {
    let mut fail = Fail::from_core(error);
    if fail.code == "badVersion" {
        fail.set_hint("export-v1 needs a version 1 log");
    }
    if fail.code == "legacyStore" {
        fail.set_hint(HINT_LEGACY);
    }
    fail
}

fn single_write_error(error: CoreError) -> CoreError {
    match error {
        CoreError::BatchRejected { reject, detail, .. } => CoreError::Rejected { reject, detail },
        CoreError::KeyMissing { key, .. } => CoreError::KeyMissing { key, index: None },
        CoreError::KeyRetired { key, id, .. } => CoreError::KeyRetired {
            key,
            id,
            index: None,
        },
        other => other,
    }
}

fn write_fail(graph: &Graph, command: &Command, error: CoreError) -> Box<Fail> {
    let mut fail = Fail::from_core(error);
    if fail.kind_name.is_none()
        && fail.key.is_none()
        && let Some(index) = fail.op_index
        && matches!(command, Command::Batch)
    {
        fail.message = format!("batch {index} {}", fail.code);
    }
    if let Some(id) = write_lookup_id(graph.state(), command, &fail) {
        attach_actual(fail.as_mut(), graph.state(), id);
    }
    fail.set_lifecycle(None, graph.repairs().to_vec());
    fail
}

fn write_lookup_id(state: Option<&State>, command: &Command, fail: &Fail) -> Option<u64> {
    if !id_reject(&fail.code) {
        return None;
    }
    match command {
        Command::NodeSetKind { node }
        | Command::NodeUnsetKind { node }
        | Command::NodeRetire { node }
        | Command::ClaimAcquire { node, .. } => *node,
        Command::EdgeLabel { edge, .. } => edge.map(|edge| edge_label_id(state, edge, &fail.code)),
        Command::EdgeRetire { edge } => *edge,
        Command::ClaimTransfer { claim, .. } | Command::ClaimRetire { claim } => *claim,
        Command::EdgeRecord { src, dst, .. } => match (*src, *dst) {
            (Some(src), Some(dst)) => Some(bad_endpoint(state, &fail.code, src, dst)),
            (Some(src), None) => Some(src),
            (None, Some(dst)) => Some(dst),
            (None, None) => None,
        },
        _ => None,
    }
}

fn id_reject(code: &str) -> bool {
    matches!(
        code,
        "nodeUnknown"
            | "nodeRetired"
            | "nodeKindNotPresent"
            | "edgeUnknown"
            | "edgeRetired"
            | "endpointUnknown"
            | "endpointRetired"
            | "claimNodeUnknown"
            | "claimNodeRetired"
            | "claimUnknown"
            | "claimAlreadyRetired"
    )
}

fn known_node(state: Option<&State>, id: u64) -> bool {
    matches!(
        state.map(|state| entity_type(state, EventId::new(id))),
        Some(EntityType::Node | EntityType::RetiredNode)
    )
}

fn retired_node(state: Option<&State>, id: u64) -> bool {
    matches!(
        state.map(|state| entity_type(state, EventId::new(id))),
        Some(EntityType::RetiredNode)
    )
}

fn bad_endpoint(state: Option<&State>, code: &str, src: u64, dst: u64) -> u64 {
    if code == "endpointRetired" {
        if retired_node(state, src) { src } else { dst }
    } else if !known_node(state, src) {
        src
    } else {
        dst
    }
}

fn edge_label_id(state: Option<&State>, edge: u64, code: &str) -> u64 {
    if code != "endpointRetired" {
        return edge;
    }
    match state.and_then(|state| edge_ends(state, edge)) {
        Some((src, dst)) => bad_endpoint(state, code, src, dst),
        None => edge,
    }
}

fn edge_ends(state: &State, edge: u64) -> Option<(u64, u64)> {
    state
        .edges()
        .iter()
        .find(|row| row.edge.get() == edge)
        .map(|row| (row.src.get(), row.dst.get()))
}

fn attach_actual(fail: &mut Fail, state: Option<&State>, id: u64) {
    if let Some(state) = state {
        let actual = entity_type(state, EventId::new(id));
        if actual != EntityType::Unknown {
            fail.set_actual_type(actual.as_str());
        }
    }
}

fn read_fail(state: &State, kind: &'static str, id: u64) -> Box<Fail> {
    let mut fail = Fail::from_core(CoreError::NotFound { kind, id });
    attach_actual(fail.as_mut(), Some(state), id);
    fail
}

fn write_ops(
    command: &Command,
    invocation: &Invocation,
    graph: &Graph,
    value: Option<String>,
) -> CliResult<Vec<WriteOp>> {
    match command {
        Command::VocabAdd { kind } => Ok(vec![WriteOp::AddKind { kind: kind.clone() }]),
        Command::VocabRetire { kind } => Ok(vec![WriteOp::RetireKind { kind: kind.clone() }]),
        Command::NodeCreate => create_ops(invocation, value),
        Command::NodeSetKind { node } => {
            let (kind, inline) = one_kind_pair(invocation)?;
            Ok(vec![WriteOp::SetNodeKind {
                node: node_ref(*node, invocation.key.as_deref())?,
                kind,
                value: set_kind_value(value, inline)?,
            }])
        }
        Command::NodeUnsetKind { node } => Ok(vec![WriteOp::UnsetNodeKind {
            node: node_ref(*node, invocation.key.as_deref())?,
            kind: one_kind(invocation)?,
        }]),
        Command::NodeRetire { node } => Ok(vec![WriteOp::RetireNode {
            node: node_ref(*node, invocation.key.as_deref())?,
        }]),
        Command::EdgeRecord { src, dst, kind } => Ok(vec![WriteOp::CreateEdge {
            src: node_ref(*src, invocation.src_key.as_deref())?,
            dst: node_ref(*dst, invocation.dst_key.as_deref())?,
            kind: need_kind(kind)?,
        }]),
        Command::EdgeLabel { edge, kind } => Ok(vec![WriteOp::LabelEdge {
            edge: EdgeId::new(need_id(*edge)?),
            kind: need_kind(kind)?,
        }]),
        Command::EdgeRetire { edge } => Ok(vec![WriteOp::RetireEdge {
            edge: EdgeId::new(need_id(*edge)?),
        }]),
        Command::ClaimAcquire { node, holder } => Ok(vec![claim_acquire(
            node_ref(*node, invocation.node_key.as_deref())?,
            need_holder(holder)?,
            invocation,
            graph,
        )?]),
        Command::ClaimTransfer { claim, holder } => Ok(vec![claim_transfer(
            need_id(*claim)?,
            need_holder(holder)?,
            invocation,
            graph,
        )?]),
        Command::ClaimRetire { claim } => Ok(vec![WriteOp::RetireClaim {
            claim: ClaimId::new(need_id(*claim)?),
        }]),
        _ => Err(Fail::usage("unknownCommand", "write")),
    }
}

fn node_ref(id: Option<u64>, key: Option<&str>) -> CliResult<NodeRef> {
    match (id, key) {
        (Some(id), None) => Ok(NodeRef::Id(NodeId::new(id))),
        (None, Some(key)) => Ok(NodeRef::Key(key.to_string())),
        (Some(_), Some(_)) => Err(Fail::usage("exclusiveFlag", "id --key")),
        (None, None) => Err(Fail::usage("missingArg", "id")),
    }
}

fn need_id(id: Option<u64>) -> CliResult<u64> {
    match id {
        Some(id) => Ok(id),
        None => Err(Fail::usage("missingArg", "id")),
    }
}

fn need_kind(kind: &Option<String>) -> CliResult<String> {
    match kind {
        Some(kind) => Ok(kind.clone()),
        None => Err(Fail::usage("missingArg", "kind")),
    }
}

fn need_holder(holder: &Option<String>) -> CliResult<&str> {
    match holder {
        Some(holder) => Ok(holder.as_str()),
        None => Err(Fail::usage("missingArg", "holder")),
    }
}

fn create_ops(invocation: &Invocation, value: Option<String>) -> CliResult<Vec<WriteOp>> {
    let kinds = create_kinds(invocation, value)?;
    let first = match kinds.first() {
        Some(pair) => pair,
        None => {
            return Err(Fail::usage_flags("missingFlag", "--kind", &["--kind"]));
        }
    };
    let mut ops = vec![WriteOp::CreateNode {
        key: invocation.key.clone(),
        kind: first.0.clone(),
        value: first.1.clone(),
    }];
    for pair in kinds.iter().skip(1) {
        ops.push(WriteOp::SetNodeKind {
            node: NodeRef::BatchOp(0),
            kind: pair.0.clone(),
            value: pair.1.clone(),
        });
    }
    Ok(ops)
}

fn create_kinds(
    invocation: &Invocation,
    shared: Option<String>,
) -> CliResult<Vec<(String, Option<String>)>> {
    let mut kinds = Vec::new();
    let mut used_shared = false;
    for raw in &invocation.kinds {
        let (kind, value) = split_kind(raw);
        if kind.is_empty() {
            return Err(Fail::usage("emptyKind", "--kind"));
        }
        let value = match value {
            Some(text) => Some(text),
            None if !used_shared && shared.is_some() => {
                used_shared = true;
                shared.clone()
            }
            None => None,
        };
        kinds.push((kind, value));
    }
    Ok(kinds)
}

fn split_kind(raw: &str) -> (String, Option<String>) {
    match raw.split_once('=') {
        Some((kind, value)) => (kind.to_string(), Some(value.to_string())),
        None => (raw.to_string(), None),
    }
}

fn one_kind(invocation: &Invocation) -> CliResult<String> {
    let (kind, value) = one_kind_pair(invocation)?;
    if value.is_some() {
        return Err(Fail::usage("exclusiveFlag", "--kind KIND=VALUE"));
    }
    Ok(kind)
}

fn one_kind_pair(invocation: &Invocation) -> CliResult<(String, Option<String>)> {
    match invocation.kinds.as_slice() {
        [kind] => {
            let (name, value) = split_kind(kind);
            if name.is_empty() {
                Err(Fail::usage("emptyKind", "--kind"))
            } else {
                Ok((name, value))
            }
        }
        [] => Err(Fail::usage_flags("missingFlag", "--kind", &["--kind"])),
        _ => Err(Fail::usage("repeatedFlag", "--kind")),
    }
}

fn set_kind_value(flagged: Option<String>, inline: Option<String>) -> CliResult<Option<String>> {
    match (flagged, inline) {
        (Some(_), Some(_)) => Err(Fail::usage("exclusiveFlag", "--value --kind KIND=VALUE")),
        (Some(text), None) => Ok(Some(text)),
        (None, inline) => Ok(inline),
    }
}

fn read_value(invocation: &Invocation) -> CliResult<Option<String>> {
    if let Some(path) = &invocation.value_file {
        return Ok(Some(read_value_file(path)?));
    }
    Ok(invocation.value.clone())
}

fn read_value_file(path: &str) -> CliResult<String> {
    if path == "-" {
        return read_stdin();
    }
    let bytes = fs::read(path).map_err(|_| Fail::from_core(CoreError::Io { op: "value-file" }))?;
    utf8_text(bytes, "--value-file")
}

fn read_stdin() -> CliResult<String> {
    let mut bytes = Vec::new();
    io::stdin()
        .read_to_end(&mut bytes)
        .map_err(|_| Fail::from_core(CoreError::Io { op: "stdin" }))?;
    utf8_text(bytes, "stdin")
}

fn utf8_text(bytes: Vec<u8>, source: &str) -> CliResult<String> {
    String::from_utf8(bytes).map_err(|_| Fail::usage("invalidUtf8", source))
}

fn claim_acquire(
    node: NodeRef,
    holder: &str,
    invocation: &Invocation,
    graph: &Graph,
) -> CliResult<WriteOp> {
    Ok(WriteOp::AcquireClaim {
        node,
        holder: holder.to_string(),
        expires_at: resolve_expires(invocation, graph)?,
    })
}

fn claim_transfer(
    claim: u64,
    holder: &str,
    invocation: &Invocation,
    graph: &Graph,
) -> CliResult<WriteOp> {
    Ok(WriteOp::TransferClaim {
        old: ClaimId::new(claim),
        holder: holder.to_string(),
        expires_at: resolve_expires(invocation, graph)?,
    })
}

fn resolve_expires(invocation: &Invocation, graph: &Graph) -> CliResult<i64> {
    match (invocation.expires_at, invocation.ttl_ms) {
        (Some(expires_at), None) => Ok(expires_at),
        (None, Some(ttl_ms)) => add_ttl(graph.effective_time(), ttl_ms),
        _ => Err(Fail::usage_flags(
            "missingFlag",
            "--expires-at",
            &["--expires-at", "--ttl-ms"],
        )),
    }
}

fn add_ttl(effective: i64, ttl_ms: u64) -> CliResult<i64> {
    let ttl = match i64::try_from(ttl_ms) {
        Ok(value) => value,
        Err(_) => return Err(Fail::usage("ttlMs", &ttl_ms.to_string())),
    };
    match effective.checked_add(ttl) {
        Some(expires_at) => Ok(expires_at),
        None => Err(Fail::usage("ttlMs", &ttl_ms.to_string())),
    }
}

fn run_read(invocation: &Invocation, command: &Command, clock: CliClock) -> CliResult<()> {
    let graph = open_read(invocation, clock)?;
    match command {
        Command::Status | Command::Store => write_status(invocation, &graph),
        Command::Clock => write_clock(invocation, &graph),
        Command::VocabList => read_kinds(invocation, &graph),
        Command::NodeGet { node } => read_node(invocation, &graph, *node),
        Command::NodeList => read_node_list(invocation, &graph),
        Command::NodeReady => read_ready(invocation, &graph),
        Command::NodeUnclaimed => read_unclaimed(invocation, &graph),
        Command::NodeHistory { node } => read_node_history(invocation, &graph, *node),
        Command::EdgeGet { edge } => read_edge(invocation, &graph, need_read_id(*edge)?),
        Command::EdgeList => read_edges(invocation, &graph),
        Command::EdgeHistory { edge } => {
            read_edge_history(invocation, &graph, need_read_id(*edge)?)
        }
        Command::ClaimGet { claim } => read_claim(invocation, &graph, need_read_id(*claim)?),
        Command::ClaimList => read_claims(invocation, &graph),
        Command::ClaimHistory { claim } => {
            read_claim_history(invocation, &graph, need_read_id(*claim)?)
        }
        Command::EventList => read_events(invocation, &graph),
        Command::Entity { id } => read_entity(invocation, &graph, need_read_id(*id)?),
        Command::UnknownKinds => read_unknown_cmd(invocation, &graph),
        _ => Err(Fail::usage("unknownCommand", "read")),
    }
}

fn view_state(graph: &Graph, as_of_id: Option<u64>) -> CliResult<State> {
    match as_of_id {
        Some(id) => graph.as_of(EventId::new(id)).map_err(Fail::from_core),
        None => match graph.state() {
            Some(state) => Ok(state.clone()),
            None => Err(Fail::from_core(CoreError::HeaderOnly)),
        },
    }
}

fn view_ts(invocation: &Invocation, state: &State, graph: &Graph) -> i64 {
    observation_time(
        state,
        graph.now_ms(),
        historical_as_of(invocation, state) && !CliClock::explicit(invocation.now),
    )
}

fn historical_as_of(invocation: &Invocation, state: &State) -> bool {
    match invocation.as_of {
        Some(id) => id <= state.last_id(),
        None => false,
    }
}

fn write_init(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let dir = invocation.dir.to_string_lossy();
    write_chosen_repairs(
        invocation.format,
        || {
            emit::init_json(
                dir.as_ref(),
                state.last_id(),
                state.last_time(),
                graph.now_ms(),
                view_ts(invocation, &state, graph),
                graph.created(),
                graph.repairs(),
            )
        },
        || {
            emit::text_init(
                dir.as_ref(),
                state.last_id(),
                state.last_time(),
                graph.now_ms(),
                view_ts(invocation, &state, graph),
                graph.created(),
                graph.repairs(),
            )
        },
        graph.repairs(),
    )
}

fn write_status(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let dir = invocation.dir.to_string_lossy();
    write_chosen(
        invocation.format,
        || {
            emit::status_json(
                dir.as_ref(),
                state.last_id(),
                state.last_time(),
                graph.now_ms(),
                view_ts(invocation, &state, graph),
            )
        },
        || {
            emit::text_status(
                dir.as_ref(),
                state.last_id(),
                state.last_time(),
                graph.now_ms(),
                view_ts(invocation, &state, graph),
            )
        },
    )
}

fn write_clock(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    write_chosen(
        invocation.format,
        || {
            emit::clock_json(
                graph.now_ms(),
                view_ts(invocation, &state, graph),
                state.last_time(),
            )
        },
        || {
            emit::text_clock(
                graph.now_ms(),
                view_ts(invocation, &state, graph),
                state.last_time(),
            )
        },
    )
}

fn read_kinds(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let kinds = kinds_of(&state);
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_kinds_json(out, &kinds)),
        Format::Text => write_stream(|out| emit::write_text_kinds(out, &kinds)),
    }
}

fn kind_refs(kinds: &[String]) -> Vec<&str> {
    kinds.iter().map(String::as_str).collect()
}

fn filter_names(invocation: &Invocation) -> Vec<&str> {
    let mut names = kind_refs(&invocation.depends_on);
    names.extend(kind_refs(&invocation.done_kinds));
    names.extend(kind_refs(&invocation.kinds));
    names.extend(kind_refs(&invocation.all_of));
    names.extend(kind_refs(&invocation.exclude_kinds));
    if let Some(kind) = &invocation.value_kind {
        names.push(kind.as_str());
    }
    names
}

fn read_unknown(invocation: &Invocation, state: &State) -> CliResult<Vec<String>> {
    let unknown = unknown_kinds(state, &filter_names(invocation));
    if invocation.strict && !unknown.is_empty() {
        return Err(Fail::unknown_kinds(unknown));
    }
    Ok(unknown)
}

fn window_nodes(
    nodes: Vec<NodeView>,
    limit: Option<usize>,
    tail: Option<usize>,
) -> (Vec<NodeView>, Option<u64>, Option<bool>) {
    window_items(nodes, limit, tail)
}

fn window_items<T>(
    items: Vec<T>,
    limit: Option<usize>,
    tail: Option<usize>,
) -> (Vec<T>, Option<u64>, Option<bool>) {
    let total = items.len() as u64;
    if let Some(count) = limit {
        let truncated = items.len() > count;
        return (
            items.into_iter().take(count).collect(),
            Some(total),
            Some(truncated),
        );
    }
    if let Some(count) = tail {
        let truncated = items.len() > count;
        let skip = items.len().saturating_sub(count);
        return (
            items.into_iter().skip(skip).collect(),
            Some(total),
            Some(truncated),
        );
    }
    (items, None, None)
}

fn write_nodes(
    invocation: &Invocation,
    nodes: &[NodeView],
    unknown: &[String],
    total: Option<u64>,
    truncated: Option<bool>,
) -> CliResult<()> {
    let meta = ListMeta {
        total,
        truncated,
        unknown_kinds: unknown,
    };
    if invocation.ids_only {
        let ids: Vec<u64> = nodes.iter().map(|view| view.node.get()).collect();
        write_ids(invocation.format, &ids, meta)?;
        return warn_unknown(invocation, unknown);
    }
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_nodes_json(out, nodes, meta))?,
        Format::Text => write_stream(|out| emit::write_text_nodes(out, nodes))?,
    }
    warn_unknown(invocation, unknown)
}

fn write_ids(format: Format, ids: &[u64], meta: ListMeta<'_>) -> CliResult<()> {
    match format {
        Format::Json => write_stream(|out| emit::write_ids_json(out, ids, meta)),
        Format::Text => write_stream(|out| emit::write_text_ids(out, ids)),
    }
}

fn warn_unknown(invocation: &Invocation, unknown: &[String]) -> CliResult<()> {
    if invocation.format != Format::Text || unknown.is_empty() {
        return Ok(());
    }
    let mut body = String::from("unknownKinds ");
    body.push_str(&unknown.join(" "));
    body.push('\n');
    body.push_str("use --strict to fail on unknown kinds\n");
    io::stderr()
        .write_all(body.as_bytes())
        .map_err(|_| io_fail())
}

fn list_filter_kinds(invocation: &Invocation) -> (Vec<&str>, Vec<&str>, Vec<&str>) {
    (
        kind_refs(&invocation.all_of),
        kind_refs(&invocation.kinds),
        kind_refs(&invocation.exclude_kinds),
    )
}

fn read_node_list(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let unknown = read_unknown(invocation, &state)?;
    let (all_of, any_of, none_of) = list_filter_kinds(invocation);
    let mut nodes = nodes_filtered(
        &state,
        &all_of,
        &any_of,
        &none_of,
        invocation.value_kind.as_deref(),
        invocation.value.as_deref(),
    );
    if let Some(key) = &invocation.key {
        nodes.retain(|view| view.key.as_deref() == Some(key.as_str()));
    }
    let (nodes, total, truncated) = window_nodes(nodes, invocation.limit, invocation.tail);
    write_nodes(invocation, &nodes, &unknown, total, truncated)
}

fn read_unclaimed(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let unknown = read_unknown(invocation, &state)?;
    let (all_of, any_of, none_of) = list_filter_kinds(invocation);
    let mut nodes = unclaimed_filtered(
        &state,
        view_ts(invocation, &state, graph),
        &any_of,
        &none_of,
    );
    if !all_of.is_empty() {
        nodes.retain(|view| {
            all_of
                .iter()
                .all(|kind| view.kinds.iter().any(|pair| pair.0 == *kind))
        });
    }
    let (nodes, total, truncated) = window_nodes(nodes, invocation.limit, invocation.tail);
    write_nodes(invocation, &nodes, &unknown, total, truncated)
}

fn read_ready(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let unknown = read_unknown(invocation, &state)?;
    let (all_of, any_of, none_of) = list_filter_kinds(invocation);
    let nodes = ready_filtered(
        &state,
        view_ts(invocation, &state, graph),
        &kind_refs(&invocation.depends_on),
        &kind_refs(&invocation.done_kinds),
        &all_of,
        &any_of,
        &none_of,
    );
    let (nodes, total, truncated) = window_nodes(nodes, invocation.limit, invocation.tail);
    write_nodes(invocation, &nodes, &unknown, total, truncated)
}

fn read_node(invocation: &Invocation, graph: &Graph, node: Option<u64>) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let view = match (node, invocation.key.as_deref()) {
        (Some(_), Some(_)) => {
            return Err(Fail::usage("exclusiveFlag", "id --key"));
        }
        (Some(id), None) => node_view(&state, NodeId::new(id)),
        (None, Some(key)) => return read_node_key(invocation, &state, key),
        (None, None) => return Err(Fail::usage("missingArg", "id")),
    };
    match view {
        Some(view) => write_chosen(
            invocation.format,
            || emit::node_get_json(&view),
            || emit::text_node(&view),
        ),
        None => match node {
            Some(id) => Err(read_fail(&state, "node", id)),
            None => Err(Fail::usage("missingArg", "id")),
        },
    }
}

fn read_node_key(invocation: &Invocation, state: &State, key: &str) -> CliResult<()> {
    match key_lookup(state, key) {
        KeyLookup::Active(id) => match node_view(state, id) {
            Some(view) => write_chosen(
                invocation.format,
                || emit::node_get_json(&view),
                || emit::text_node(&view),
            ),
            None => Err(Fail::missing_key(key)),
        },
        KeyLookup::Retired(id) => Err(Fail::retired_key(key, id.get())),
        KeyLookup::Missing => Err(Fail::missing_key(key)),
    }
}

fn need_read_id(id: Option<u64>) -> CliResult<u64> {
    match id {
        Some(id) => Ok(id),
        None => Err(Fail::usage("missingArg", "id")),
    }
}

fn history_node_id(state: &State, node: Option<u64>, key: Option<&str>) -> CliResult<u64> {
    match (node, key) {
        (Some(_), Some(_)) => Err(Fail::usage("exclusiveFlag", "id --key")),
        (Some(id), None) => Ok(id),
        (None, Some(key)) => match key_lookup(state, key) {
            KeyLookup::Active(id) | KeyLookup::Retired(id) => Ok(id.get()),
            KeyLookup::Missing => Err(Fail::missing_key(key)),
        },
        (None, None) => Err(Fail::usage("missingArg", "id")),
    }
}

fn read_node_history(invocation: &Invocation, graph: &Graph, node: Option<u64>) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let node = history_node_id(&state, node, invocation.key.as_deref())?;
    let rows: Vec<_> = state
        .nodes()
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    if rows.is_empty() {
        return Err(read_fail(&state, "node", node));
    }
    let kinds: Vec<_> = state
        .node_kinds()
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_node_history_json(out, &rows, &kinds)),
        Format::Text => write_stream(|out| emit::write_text_node_history(out, &rows, &kinds)),
    }
}

fn edge_list_endpoint(
    state: &State,
    id: Option<u64>,
    key: Option<&str>,
) -> CliResult<Option<NodeId>> {
    match (id, key) {
        (Some(_), Some(_)) => Err(Fail::usage("exclusiveFlag", "id --key")),
        (Some(id), None) => Ok(Some(NodeId::new(id))),
        (None, Some(key)) => match key_lookup(state, key) {
            KeyLookup::Active(node) => Ok(Some(node)),
            KeyLookup::Retired(node) => Err(Fail::retired_key(key, node.get())),
            KeyLookup::Missing => Err(Fail::missing_key(key)),
        },
        (None, None) => Ok(None),
    }
}

fn claim_list_node(state: &State, id: Option<u64>, key: Option<&str>) -> CliResult<Option<NodeId>> {
    edge_list_endpoint(state, id, key)
}

fn collect_edges(invocation: &Invocation, state: &State) -> CliResult<Vec<EdgeView>> {
    let src = edge_list_endpoint(state, invocation.src, invocation.src_key.as_deref())?;
    let dst = edge_list_endpoint(state, invocation.dst, invocation.dst_key.as_deref())?;
    let mut edges = if invocation.kinds.len() == 1 {
        edges_filtered(state, Some(invocation.kinds[0].as_str()), src, dst)
    } else {
        edges_filtered(state, None, src, dst)
    };
    if invocation.kinds.len() > 1 {
        edges.retain(|edge| invocation.kinds.iter().any(|kind| kind == &edge.kind));
    }
    Ok(edges)
}

fn write_edges(
    invocation: &Invocation,
    state: &State,
    edges: &[EdgeView],
    unknown: &[String],
    total: Option<u64>,
    truncated: Option<bool>,
) -> CliResult<()> {
    let meta = ListMeta {
        total,
        truncated,
        unknown_kinds: unknown,
    };
    if invocation.ids_only {
        let ids: Vec<u64> = edges.iter().map(|view| view.edge.get()).collect();
        write_ids(invocation.format, &ids, meta)?;
        return warn_unknown(invocation, unknown);
    }
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_edges_json(out, state, edges, meta))?,
        Format::Text => write_stream(|out| emit::write_text_edges(out, state, edges))?,
    }
    warn_unknown(invocation, unknown)
}

fn read_edges(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let unknown = read_unknown(invocation, &state)?;
    let edges = collect_edges(invocation, &state)?;
    let (edges, total, truncated) = window_items(edges, invocation.limit, invocation.tail);
    write_edges(invocation, &state, &edges, &unknown, total, truncated)
}

fn read_edge_history(invocation: &Invocation, graph: &Graph, edge: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let rows: Vec<_> = state
        .edges()
        .iter()
        .filter(|row| row.edge.get() == edge)
        .cloned()
        .collect();
    if rows.is_empty() {
        return Err(read_fail(&state, "edge", edge));
    }
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_edge_history_json(out, &rows)),
        Format::Text => write_stream(|out| emit::write_text_edge_history(out, &rows)),
    }
}

fn read_edge(invocation: &Invocation, graph: &Graph, edge: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    match flygraph_core::edge_view(&state, EdgeId::new(edge)) {
        Some(view) => write_chosen(
            invocation.format,
            || emit::edge_get_json(&state, &view),
            || emit::text_edge(&state, &view),
        ),
        None => Err(read_fail(&state, "edge", edge)),
    }
}

fn read_claims(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let unknown = read_unknown(invocation, &state)?;
    let node = claim_list_node(&state, invocation.node, invocation.node_key.as_deref())?;
    let mut claims = claims_filtered(&state, view_ts(invocation, &state, graph), node);
    if !invocation.kinds.is_empty() {
        claims.retain(|row| claim_has_kind(&state, row.node, &invocation.kinds));
    }
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_claims_json(out, &claims, &unknown))?,
        Format::Text => write_stream(|out| emit::write_text_claims(out, &claims))?,
    }
    warn_unknown(invocation, &unknown)
}

fn claim_has_kind(state: &State, node: NodeId, kinds: &[String]) -> bool {
    match node_view(state, node) {
        Some(view) => kinds
            .iter()
            .any(|kind| view.kinds.iter().any(|pair| pair.0 == *kind)),
        None => false,
    }
}

fn read_claim(invocation: &Invocation, graph: &Graph, claim: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    match flygraph_core::claim_of(&state, ClaimId::new(claim)) {
        Some(row) => write_chosen(
            invocation.format,
            || emit::claim_get_json(row, view_ts(invocation, &state, graph)),
            || emit::text_claim(row, view_ts(invocation, &state, graph)),
        ),
        None => Err(read_fail(&state, "claim", claim)),
    }
}

fn read_claim_history(invocation: &Invocation, graph: &Graph, claim: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let rows: Vec<_> = state
        .claims()
        .iter()
        .filter(|row| row.claim.get() == claim)
        .cloned()
        .collect();
    if rows.is_empty() {
        return Err(read_fail(&state, "claim", claim));
    }
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_claim_history_json(out, &rows)),
        Format::Text => write_stream(|out| emit::write_text_claims(out, &rows)),
    }
}

fn filter_events(invocation: &Invocation, graph: &Graph) -> Vec<LogEvent> {
    let mut events = graph.log_events();
    if let Some(as_of) = invocation.as_of {
        events.retain(|event| event.seq <= as_of);
    }
    if let Some(after) = invocation.after {
        events.retain(|event| event.seq > after);
    }
    events
}

fn read_events(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let events = filter_events(invocation, graph);
    let (events, total, truncated) = window_items(events, invocation.limit, invocation.tail);
    let meta = ListMeta {
        total,
        truncated,
        unknown_kinds: &[],
    };
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_events_json(out, &events, meta)),
        Format::Text => write_stream(|out| emit::write_text_events(out, &events)),
    }
}

fn read_entity(invocation: &Invocation, graph: &Graph, id: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let kind = entity_type(&state, EventId::new(id));
    write_chosen(
        invocation.format,
        || emit::entity_json(id, kind.as_str()),
        || emit::text_entity(id, kind.as_str()),
    )
}

fn read_unknown_cmd(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let unknown = unknown_kinds(&state, &kind_refs(&invocation.kinds));
    if invocation.strict && !unknown.is_empty() {
        return Err(Fail::unknown_kinds(unknown));
    }
    match invocation.format {
        Format::Json => write_stream(|out| emit::write_kinds_json(out, &unknown))?,
        Format::Text => write_stream(|out| emit::write_text_kinds(out, &unknown))?,
    }
    warn_unknown(invocation, &unknown)
}

fn write_chosen(
    format: Format,
    json: impl FnOnce() -> String,
    text: impl FnOnce() -> String,
) -> CliResult<()> {
    match format {
        Format::Json => write_stream(|out| emit::write_json_body(out, &json())),
        Format::Text => write_stream(|out| emit::write_text_body(out, &text())),
    }
}

fn write_chosen_repairs(
    format: Format,
    json: impl FnOnce() -> String,
    text: impl FnOnce() -> String,
    repairs: &[flygraph_core::Repair],
) -> CliResult<()> {
    match write_chosen(format, json, text) {
        Ok(()) => Ok(()),
        Err(fail) => Err(attach_repairs(fail, repairs)),
    }
}

fn write_stream_repairs(
    repairs: &[flygraph_core::Repair],
    write: impl FnOnce(&mut BufWriter<io::StdoutLock<'_>>) -> io::Result<()>,
) -> CliResult<()> {
    match write_stream(write) {
        Ok(()) => Ok(()),
        Err(fail) => Err(attach_repairs(fail, repairs)),
    }
}

fn write_stream(
    write: impl FnOnce(&mut BufWriter<io::StdoutLock<'_>>) -> io::Result<()>,
) -> CliResult<()> {
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    write(&mut out).map_err(|_| io_fail())?;
    out.flush().map_err(|_| io_fail())
}

fn attach_repairs(mut fail: Box<Fail>, repairs: &[flygraph_core::Repair]) -> Box<Fail> {
    fail.set_lifecycle(None, repairs.to_vec());
    fail
}

fn write_err(fail: &Fail) -> CliResult<()> {
    let mut body = fail.json();
    body.push('\n');
    io::stderr()
        .write_all(body.as_bytes())
        .map_err(|_| io_fail())
}
