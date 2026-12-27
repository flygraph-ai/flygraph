use crate::args::{
    Command, Format, Invocation, allows_depends_on, allows_exclude_kind, allows_kind, allows_value,
    help_for, is_write, needs_expires, parse,
};
use crate::clock::CliClock;
use crate::emit;
use crate::fail::{CliResult, Fail, io_fail};
use flygraph_core::{
    ClaimId, CoreError, EdgeId, EntityType, EventId, Graph, NodeId, Op, State, active_claims,
    active_edges, active_nodes, effective_time, entity_type, kinds_of, node_view, ready,
    ready_filtered,
};
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::Path;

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
    let invocation = parse(args)?;
    if invocation.help {
        let text = help_for(&invocation.help_topic);
        return write_ok(invocation.format, &emit::help_json(&text), &text);
    }
    if invocation.version {
        let json = emit::version_json();
        return write_ok(invocation.format, &json, env!("CARGO_PKG_VERSION"));
    }
    execute(&invocation)
}

fn execute(invocation: &Invocation) -> CliResult<()> {
    let command = match &invocation.command {
        Some(command) => command,
        None => return Err(Fail::usage("missingCommand", "command")),
    };
    check_flags(invocation, command)?;
    let clock =
        CliClock::from_flag(invocation.now).map_err(|_| Fail::usage("now", "FLYGRAPH_NOW"))?;
    if matches!(command, Command::Init) {
        return run_init(invocation, clock);
    }
    require_store(&invocation.dir)?;
    if is_write(command) {
        run_write(invocation, command, clock)
    } else {
        run_read(invocation, command, clock)
    }
}

fn check_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if invocation.as_of.is_some() && is_write(command) {
        return Err(Fail::usage("asOfWrite", "--as-of"));
    }
    if invocation.value.is_some() && !allows_value(command) {
        return Err(Fail::usage("unexpectedFlag", "--value"));
    }
    if needs_expires(command) && invocation.expires_at.is_none() {
        return Err(Fail::usage_flags(
            "missingFlag",
            "--expires-at",
            &["--expires-at"],
        ));
    }
    if invocation.expires_at.is_some() && !needs_expires(command) {
        return Err(Fail::usage("unexpectedFlag", "--expires-at"));
    }
    check_filter_flags(invocation, command)
}

fn check_filter_flags(invocation: &Invocation, command: &Command) -> CliResult<()> {
    if !invocation.depends_on.is_empty() && !allows_depends_on(command) {
        return Err(Fail::usage("unexpectedFlag", "--depends-on"));
    }
    if !invocation.kinds.is_empty() && !allows_kind(command) {
        return Err(Fail::usage("unexpectedFlag", "--kind"));
    }
    if !invocation.exclude_kinds.is_empty() && !allows_exclude_kind(command) {
        return Err(Fail::usage("unexpectedFlag", "--exclude-kind"));
    }
    Ok(())
}

fn require_store(dir: &Path) -> CliResult<()> {
    match fs::metadata(dir.join("log")) {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err(Fail::missing_store()),
        Err(error) if missing_log(&error) => Err(Fail::missing_store()),
        Err(_) => Err(Fail::from_core(CoreError::Io { op: "open log" })),
    }
}

fn missing_log(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn run_init(invocation: &Invocation, clock: CliClock) -> CliResult<()> {
    let graph = Graph::try_open_with_clock(&invocation.dir, clock).map_err(Fail::from_core)?;
    write_status(invocation, &graph)
}

fn run_write(invocation: &Invocation, command: &Command, clock: CliClock) -> CliResult<()> {
    let mut graph = Graph::try_open_with_clock(&invocation.dir, clock).map_err(Fail::from_core)?;
    let op = write_op(command, invocation)?;
    let id = match graph.write(op) {
        Ok(id) => id,
        Err(error) => return Err(write_fail(&graph, command, error)),
    };
    write_ok(
        invocation.format,
        &emit::ok_id(id.get()),
        &emit::text_ok_id(id.get()),
    )
}

fn write_fail(graph: &Graph, command: &Command, error: CoreError) -> Box<Fail> {
    let mut fail = Fail::from_core(error);
    if let Some(id) = write_lookup_id(graph.state(), command, &fail) {
        attach_actual(fail.as_mut(), graph.state(), id);
    }
    fail
}

fn write_lookup_id(state: Option<&State>, command: &Command, fail: &Fail) -> Option<u64> {
    if !id_reject(&fail.code) {
        return None;
    }
    match command {
        Command::NodeLabel { node, .. }
        | Command::NodeRetire { node }
        | Command::ClaimAcquire { node, .. } => Some(*node),
        Command::EdgeLabel { edge, .. } => Some(edge_label_id(state, *edge, &fail.code)),
        Command::EdgeRetire { edge } => Some(*edge),
        Command::ClaimTransfer { claim, .. } | Command::ClaimRetire { claim } => Some(*claim),
        Command::EdgeRecord { src, dst, .. } => Some(bad_endpoint(state, &fail.code, *src, *dst)),
        _ => None,
    }
}

fn id_reject(code: &str) -> bool {
    matches!(
        code,
        "nodeUnknown"
            | "nodeRetired"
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
        state.and_then(|state| entity_type(state, EventId::new(id))),
        Some(EntityType::Node | EntityType::RetiredNode)
    )
}

fn retired_node(state: Option<&State>, id: u64) -> bool {
    matches!(
        state.and_then(|state| entity_type(state, EventId::new(id))),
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
        .graph
        .edges
        .iter()
        .find(|row| row.edge.get() == edge)
        .map(|row| (row.src.get(), row.dst.get()))
}

fn attach_actual(fail: &mut Fail, state: Option<&State>, id: u64) {
    if let Some(actual) = state.and_then(|state| entity_type(state, EventId::new(id))) {
        fail.set_actual_type(actual.as_str());
    }
}

fn read_fail(state: &State, kind: &'static str, id: u64) -> Box<Fail> {
    let mut fail = Fail::from_core(CoreError::NotFound { kind, id });
    attach_actual(fail.as_mut(), Some(state), id);
    fail
}

fn write_op(command: &Command, invocation: &Invocation) -> CliResult<Op> {
    match command {
        Command::VocabAdd { kind } => Ok(Op::AddKind { kind: kind.clone() }),
        Command::VocabRetire { kind } => Ok(Op::RetireKind { kind: kind.clone() }),
        Command::NodeRecord { kind } => Ok(Op::CreateNode {
            kind: kind.clone(),
            value: invocation.value.clone(),
        }),
        Command::NodeLabel { node, kind } => Ok(Op::LabelNode {
            node: NodeId::new(*node),
            kind: kind.clone(),
            value: invocation.value.clone(),
        }),
        Command::NodeRetire { node } => Ok(Op::RetireNode {
            node: NodeId::new(*node),
        }),
        Command::EdgeRecord { src, dst, kind } => Ok(Op::CreateEdge {
            src: NodeId::new(*src),
            dst: NodeId::new(*dst),
            kind: kind.clone(),
        }),
        Command::EdgeLabel { edge, kind } => Ok(Op::LabelEdge {
            edge: EdgeId::new(*edge),
            kind: kind.clone(),
        }),
        Command::EdgeRetire { edge } => Ok(Op::RetireEdge {
            edge: EdgeId::new(*edge),
        }),
        Command::ClaimAcquire { node, holder } => claim_acquire(*node, holder, invocation),
        Command::ClaimTransfer { claim, holder } => claim_transfer(*claim, holder, invocation),
        Command::ClaimRetire { claim } => Ok(Op::RetireClaim {
            claim: ClaimId::new(*claim),
        }),
        _ => Err(Fail::usage("unknownCommand", "write")),
    }
}

fn claim_acquire(node: u64, holder: &str, invocation: &Invocation) -> CliResult<Op> {
    match invocation.expires_at {
        Some(expires_at) => Ok(Op::AcquireClaim {
            node: NodeId::new(node),
            holder: holder.to_string(),
            expires_at,
        }),
        None => Err(Fail::usage_flags(
            "missingFlag",
            "--expires-at",
            &["--expires-at"],
        )),
    }
}

fn claim_transfer(claim: u64, holder: &str, invocation: &Invocation) -> CliResult<Op> {
    match invocation.expires_at {
        Some(expires_at) => Ok(Op::TransferClaim {
            old: ClaimId::new(claim),
            holder: holder.to_string(),
            expires_at,
        }),
        None => Err(Fail::usage_flags(
            "missingFlag",
            "--expires-at",
            &["--expires-at"],
        )),
    }
}

fn run_read(invocation: &Invocation, command: &Command, clock: CliClock) -> CliResult<()> {
    let graph = Graph::open_shared_with_clock(&invocation.dir, clock).map_err(Fail::from_core)?;
    match command {
        Command::Status | Command::Store => write_status(invocation, &graph),
        Command::Clock => write_clock(invocation, &graph),
        Command::VocabList => read_kinds(invocation, &graph),
        Command::NodeGet { node } => read_node(invocation, &graph, *node),
        Command::NodeList => read_node_list(invocation, &graph),
        Command::NodeReady => read_ready(invocation, &graph),
        Command::NodeUnclaimed => read_unclaimed(invocation, &graph),
        Command::NodeHistory { node } => read_node_history(invocation, &graph, *node),
        Command::EdgeGet { edge } => read_edge(invocation, &graph, *edge),
        Command::EdgeList => read_edges(invocation, &graph),
        Command::EdgeHistory { edge } => read_edge_history(invocation, &graph, *edge),
        Command::ClaimGet { claim } => read_claim(invocation, &graph, *claim),
        Command::ClaimList => read_claims(invocation, &graph),
        Command::ClaimHistory { claim } => read_claim_history(invocation, &graph, *claim),
        Command::EventList => read_events(invocation, &graph),
        _ => Err(Fail::usage("unknownCommand", "read")),
    }
}

fn view_state(graph: &Graph, as_of_id: Option<u64>) -> CliResult<State> {
    match as_of_id {
        Some(id) => graph.as_of(EventId::new(id)).map_err(Fail::from_core),
        None => match graph.state() {
            Some(state) => Ok(state.clone()),
            None => Err(Fail::from_core(CoreError::Replay {
                expected_seq: 1,
                reason: flygraph_core::Reason::MissingGenesis,
            })),
        },
    }
}

fn view_ts(state: &State, graph: &Graph) -> i64 {
    effective_time(state, graph.now_ms())
}

fn write_status(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let dir = invocation.dir.to_string_lossy();
    let json = emit::status_json(
        dir.as_ref(),
        state.last_id(),
        state.last_time(),
        graph.now_ms(),
        view_ts(&state, graph),
    );
    let text = emit::text_status(
        dir.as_ref(),
        state.last_id(),
        state.last_time(),
        graph.now_ms(),
        view_ts(&state, graph),
    );
    write_ok(invocation.format, &json, &text)
}

fn write_clock(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let json = emit::clock_json(graph.now_ms(), view_ts(&state, graph), state.last_time());
    let text = emit::text_clock(graph.now_ms(), view_ts(&state, graph), state.last_time());
    write_ok(invocation.format, &json, &text)
}

fn read_kinds(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let kinds = kinds_of(&state);
    write_ok(
        invocation.format,
        &emit::kinds_json(&kinds),
        &emit::text_kinds(&kinds),
    )
}

fn kind_refs(kinds: &[String]) -> Vec<&str> {
    kinds.iter().map(String::as_str).collect()
}

fn filter_node_kinds(
    nodes: Vec<flygraph_core::NodeView>,
    kinds: &[String],
) -> Vec<flygraph_core::NodeView> {
    if kinds.is_empty() {
        return nodes;
    }
    nodes
        .into_iter()
        .filter(|view| kinds.iter().any(|kind| kind == &view.kind))
        .collect()
}

fn filter_edge_kinds(
    edges: Vec<flygraph_core::EdgeView>,
    kinds: &[String],
) -> Vec<flygraph_core::EdgeView> {
    if kinds.is_empty() {
        return edges;
    }
    edges
        .into_iter()
        .filter(|view| kinds.iter().any(|kind| kind == &view.kind))
        .collect()
}

fn write_nodes(invocation: &Invocation, nodes: &[flygraph_core::NodeView]) -> CliResult<()> {
    write_ok(
        invocation.format,
        &emit::nodes_json(nodes),
        &emit::text_nodes(nodes),
    )
}

fn read_node_list(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let nodes = filter_node_kinds(active_nodes(&state), &invocation.kinds);
    write_nodes(invocation, &nodes)
}

fn read_unclaimed(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let nodes = ready(&state, view_ts(&state, graph));
    write_nodes(invocation, &nodes)
}

fn read_ready(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let ts = view_ts(&state, graph);
    let nodes = if ready_filtered_flags(invocation) {
        ready_filtered(
            &state,
            ts,
            &kind_refs(&invocation.depends_on),
            &kind_refs(&invocation.kinds),
            &kind_refs(&invocation.exclude_kinds),
        )
    } else {
        ready(&state, ts)
    };
    write_nodes(invocation, &nodes)
}

fn ready_filtered_flags(invocation: &Invocation) -> bool {
    !invocation.depends_on.is_empty()
        || !invocation.kinds.is_empty()
        || !invocation.exclude_kinds.is_empty()
}

fn read_node(invocation: &Invocation, graph: &Graph, node: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    match node_view(&state, NodeId::new(node)) {
        Some(view) => write_ok(
            invocation.format,
            &emit::node_get_json(&view),
            &emit::text_node(&view),
        ),
        None => Err(read_fail(&state, "node", node)),
    }
}

fn read_node_history(invocation: &Invocation, graph: &Graph, node: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let rows: Vec<_> = state
        .graph
        .nodes
        .iter()
        .filter(|row| row.node.get() == node)
        .cloned()
        .collect();
    if rows.is_empty() {
        return Err(read_fail(&state, "node", node));
    }
    write_ok(
        invocation.format,
        &emit::node_history_json(&rows),
        &emit::text_node_history(&rows),
    )
}

fn read_edges(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let edges = filter_edge_kinds(active_edges(&state), &invocation.kinds);
    write_ok(
        invocation.format,
        &emit::edges_json(&edges),
        &emit::text_edges(&edges),
    )
}

fn read_edge_history(invocation: &Invocation, graph: &Graph, edge: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let rows: Vec<_> = state
        .graph
        .edges
        .iter()
        .filter(|row| row.edge.get() == edge)
        .cloned()
        .collect();
    if rows.is_empty() {
        return Err(read_fail(&state, "edge", edge));
    }
    write_ok(
        invocation.format,
        &emit::edge_history_json(&rows),
        &emit::text_edge_history(&rows),
    )
}

fn read_edge(invocation: &Invocation, graph: &Graph, edge: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    match flygraph_core::edge_view(&state, EdgeId::new(edge)) {
        Some(view) => write_ok(
            invocation.format,
            &emit::edge_get_json(&view),
            &emit::text_edge(&view),
        ),
        None => Err(read_fail(&state, "edge", edge)),
    }
}

fn read_claims(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let claims = active_claims(&state, view_ts(&state, graph));
    write_ok(
        invocation.format,
        &emit::claims_json(&claims),
        &emit::text_claims(&claims),
    )
}

fn read_claim(invocation: &Invocation, graph: &Graph, claim: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    match flygraph_core::claim_of(&state, ClaimId::new(claim)) {
        Some(row) => write_ok(
            invocation.format,
            &emit::claim_get_json(row),
            &emit::text_claim(row),
        ),
        None => Err(read_fail(&state, "claim", claim)),
    }
}

fn read_claim_history(invocation: &Invocation, graph: &Graph, claim: u64) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    let rows: Vec<_> = state
        .graph
        .claims
        .iter()
        .filter(|row| row.claim.get() == claim)
        .cloned()
        .collect();
    if rows.is_empty() {
        return Err(read_fail(&state, "claim", claim));
    }
    write_ok(
        invocation.format,
        &emit::claim_history_json(&rows),
        &emit::text_claims(&rows),
    )
}

fn read_events(invocation: &Invocation, graph: &Graph) -> CliResult<()> {
    let state = view_state(graph, invocation.as_of)?;
    write_ok(
        invocation.format,
        &emit::events_json(&state.events),
        &emit::text_events(&state.events),
    )
}

fn write_ok(format: Format, json: &str, text: &str) -> CliResult<()> {
    let body = emit::render(format, json, text);
    io::stdout()
        .write_all(body.as_bytes())
        .map_err(|_| io_fail())
}

fn write_err(fail: &Fail) -> CliResult<()> {
    let mut body = fail.json();
    body.push('\n');
    io::stderr()
        .write_all(body.as_bytes())
        .map_err(|_| io_fail())
}
