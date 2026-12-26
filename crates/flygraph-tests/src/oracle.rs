pub const FORMAT_VERSION: u32 = 1;
pub const HEADER_LEN: usize = 32;
pub const MAX_FRAME_LEN: usize = 16_777_216;
pub const MAX_PAYLOAD: usize = 16_777_171;
pub const MAX_EVENT_ID: u64 = 9_223_372_036_854_775_807;
pub const LEAN_PAYLOAD_CEILING: usize = 200_000;
pub const MAGIC: [u8; 8] = [0x46, 0x4C, 0x59, 0x47, 0x52, 0x41, 0x50, 0x48];
pub const LEGACY_MAGIC: [u8; 8] = [0x46, 0x4C, 0x59, 0x47, 0x5F, 0x4C, 0x4F, 0x47];

const CRC32C_POLY: u32 = 0x82F6_3B78;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderError {
    CorruptHeader,
    BadVersion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    BadLengthChecksum,
    BadLength,
    BadChecksum,
    BadBody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEvent {
    pub seq: u64,
    pub timestamp: i64,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    Ready {
        batches: Vec<Vec<LogEvent>>,
        kept: Vec<u8>,
    },
    Halted {
        batches: Vec<Vec<LogEvent>>,
        offset: usize,
        damage: Damage,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    AddKind {
        kind: String,
    },
    RetireKind {
        kind: String,
    },
    CreateNode {
        kind: String,
        value: Option<String>,
    },
    LabelNode {
        node: u64,
        kind: String,
        value: Option<String>,
    },
    RetireNode {
        node: u64,
    },
    CreateEdge {
        src: u64,
        dst: u64,
        kind: String,
    },
    LabelEdge {
        edge: u64,
        kind: String,
    },
    RetireEdge {
        edge: u64,
    },
    AcquireClaim {
        node: u64,
        holder: String,
        expires_at: i64,
    },
    RetireClaim {
        claim: u64,
    },
    TransferClaim {
        old: u64,
        holder: String,
        expires_at: i64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    Genesis,
    Op(Op),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    TooLarge,
    IdsExhausted,
    ClockRewind,
    KindWasRetired,
    KindExists,
    KindUnknown,
    KindAlreadyRetired,
    KindInactive,
    NodeUnknown,
    NodeRetired,
    EdgeUnknown,
    EdgeRetired,
    EndpointUnknown,
    EndpointRetired,
    ClaimNodeUnknown,
    ClaimNodeRetired,
    ExpiryNotFuture,
    NodeHeld,
    ClaimUnknown,
    ClaimAlreadyRetired,
    TransferNodeRetired,
    ClaimExpired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    WrongSeq,
    Undecodable,
    MissingGenesis,
    RepeatedGenesis,
    Rejected(Reject),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindAction {
    Add,
    Retire,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: u64,
    pub time: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindRow {
    pub event_id: u64,
    pub kind: String,
    pub action: KindAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeEntry {
    Labeled { kind: String, value: Option<String> },
    Retired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EdgeEntry {
    Linked { kind: String },
    Retired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimStatus {
    Leased,
    Retired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRow {
    pub event_id: u64,
    pub node: u64,
    pub entry: NodeEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeRow {
    pub event_id: u64,
    pub edge: u64,
    pub src: u64,
    pub dst: u64,
    pub entry: EdgeEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimRow {
    pub event_id: u64,
    pub claim: u64,
    pub node: u64,
    pub holder: String,
    pub status: ClaimStatus,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    pub events: Vec<Event>,
    pub kinds: Vec<KindRow>,
    pub nodes: Vec<NodeRow>,
    pub edges: Vec<EdgeRow>,
    pub claims: Vec<ClaimRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub state: Option<Store>,
    pub fault: Option<(u64, Reason)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeView {
    pub node: u64,
    pub kind: String,
    pub value: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeView {
    pub edge: u64,
    pub src: u64,
    pub dst: u64,
    pub kind: String,
}

pub fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF;
    for byte in bytes {
        crc ^= u32::from(*byte);
        crc = crc32c_bits(8, crc);
    }
    crc ^ 0xFFFF_FFFF
}

fn crc32c_bits(n: u32, mut crc: u32) -> u32 {
    let mut left = n;
    while left > 0 {
        crc = crc32c_bit(crc);
        left -= 1;
    }
    crc
}

fn crc32c_bit(crc: u32) -> u32 {
    if crc & 1 == 1 {
        (crc >> 1) ^ CRC32C_POLY
    } else {
        crc >> 1
    }
}

pub fn encode_u32(n: u32) -> [u8; 4] {
    n.to_le_bytes()
}

pub fn encode_u64(n: u64) -> [u8; 8] {
    n.to_le_bytes()
}

pub fn encode_i64(n: i64) -> [u8; 8] {
    n.to_le_bytes()
}

fn read_u32(bytes: &[u8]) -> Option<(u32, &[u8])> {
    if bytes.len() < 4 {
        None
    } else {
        let mut buf = [0u8; 4];
        buf.copy_from_slice(&bytes[..4]);
        Some((u32::from_le_bytes(buf), &bytes[4..]))
    }
}

fn read_u64(bytes: &[u8]) -> Option<(u64, &[u8])> {
    if bytes.len() < 8 {
        None
    } else {
        let mut buf = [0u8; 8];
        buf.copy_from_slice(&bytes[..8]);
        Some((u64::from_le_bytes(buf), &bytes[8..]))
    }
}

fn read_i64(bytes: &[u8]) -> Option<(i64, &[u8])> {
    if bytes.len() < 8 {
        None
    } else {
        let mut buf = [0u8; 8];
        buf.copy_from_slice(&bytes[..8]);
        Some((i64::from_le_bytes(buf), &bytes[8..]))
    }
}

pub fn encode_header() -> [u8; 32] {
    encode_header_v(FORMAT_VERSION, 1)
}

pub fn encode_header_v(version: u32, first_seq: u64) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[..8].copy_from_slice(&MAGIC);
    out[8..12].copy_from_slice(&encode_u32(version));
    out[12..16].copy_from_slice(&encode_u32(0));
    out[16..24].copy_from_slice(&encode_u64(first_seq));
    out[24..28].copy_from_slice(&encode_u32(0));
    let crc = crc32c(&out[..28]);
    out[28..32].copy_from_slice(&encode_u32(crc));
    out
}

pub fn decode_header(bytes: &[u8]) -> Result<(u64, &[u8]), HeaderError> {
    if bytes.len() < HEADER_LEN {
        return Err(HeaderError::CorruptHeader);
    }
    if bytes[..8] != MAGIC {
        return Err(HeaderError::CorruptHeader);
    }
    let version = match read_u32(&bytes[8..]) {
        Some((v, _)) => v,
        None => return Err(HeaderError::CorruptHeader),
    };
    if version != FORMAT_VERSION {
        return Err(HeaderError::BadVersion);
    }
    let first_seq = match read_u64(&bytes[16..]) {
        Some((seq, _)) => seq,
        None => return Err(HeaderError::CorruptHeader),
    };
    if first_seq == 0 || bytes[..HEADER_LEN] != encode_header_v(FORMAT_VERSION, first_seq) {
        return Err(HeaderError::CorruptHeader);
    }
    Ok((first_seq, &bytes[HEADER_LEN..]))
}

pub fn encode_string(s: &str) -> Vec<u8> {
    let raw = s.as_bytes();
    let mut out = Vec::with_capacity(4 + raw.len());
    out.extend_from_slice(&encode_u32(raw.len() as u32));
    out.extend_from_slice(raw);
    out
}

fn decode_string(bytes: &[u8]) -> Option<(String, &[u8])> {
    let (n, rest) = read_u32(bytes)?;
    let len = n as usize;
    if rest.len() < len {
        return None;
    }
    let text = std::str::from_utf8(&rest[..len]).ok()?;
    Some((text.to_string(), &rest[len..]))
}

pub fn encode_opt_string(value: &Option<String>) -> Vec<u8> {
    match value {
        None => vec![0],
        Some(s) => {
            let mut out = vec![1];
            out.extend(encode_string(s));
            out
        }
    }
}

fn decode_opt_string(bytes: &[u8]) -> Option<(Option<String>, &[u8])> {
    if bytes.is_empty() {
        return None;
    }
    match bytes[0] {
        0 => Some((None, &bytes[1..])),
        1 => {
            let (s, rest) = decode_string(&bytes[1..])?;
            Some((Some(s), rest))
        }
        _ => None,
    }
}

pub fn encode_record(record: &Record) -> Vec<u8> {
    match record {
        Record::Genesis => vec![0x10],
        Record::Op(op) => encode_op(op),
    }
}

fn encode_op(op: &Op) -> Vec<u8> {
    match op {
        Op::AddKind { kind } => tagged_string(0x11, kind),
        Op::RetireKind { kind } => tagged_string(0x12, kind),
        Op::CreateNode { kind, value } => tagged_kind_value(0x13, kind, value),
        Op::LabelNode { node, kind, value } => {
            let mut out = vec![0x14];
            out.extend_from_slice(&encode_u64(*node));
            out.extend(encode_string(kind));
            out.extend(encode_opt_string(value));
            out
        }
        Op::RetireNode { node } => tagged_id(0x15, *node),
        Op::CreateEdge { src, dst, kind } => {
            let mut out = vec![0x16];
            out.extend_from_slice(&encode_u64(*src));
            out.extend_from_slice(&encode_u64(*dst));
            out.extend(encode_string(kind));
            out
        }
        Op::LabelEdge { edge, kind } => {
            let mut out = vec![0x17];
            out.extend_from_slice(&encode_u64(*edge));
            out.extend(encode_string(kind));
            out
        }
        Op::RetireEdge { edge } => tagged_id(0x18, *edge),
        Op::AcquireClaim {
            node,
            holder,
            expires_at,
        } => tagged_claim(0x19, *node, holder, *expires_at),
        Op::RetireClaim { claim } => tagged_id(0x1A, *claim),
        Op::TransferClaim {
            old,
            holder,
            expires_at,
        } => tagged_claim(0x1B, *old, holder, *expires_at),
    }
}

fn tagged_string(tag: u8, text: &str) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(encode_string(text));
    out
}

fn tagged_id(tag: u8, id: u64) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend_from_slice(&encode_u64(id));
    out
}

fn tagged_kind_value(tag: u8, kind: &str, value: &Option<String>) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(encode_string(kind));
    out.extend(encode_opt_string(value));
    out
}

fn tagged_claim(tag: u8, id: u64, holder: &str, expires_at: i64) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend_from_slice(&encode_u64(id));
    out.extend(encode_string(holder));
    out.extend_from_slice(&encode_i64(expires_at));
    out
}

pub fn decode_record(bytes: &[u8]) -> Option<Record> {
    if bytes.len() > MAX_PAYLOAD {
        return None;
    }
    if bytes.is_empty() {
        return None;
    }
    let (record, rest) = decode_body(bytes[0], &bytes[1..])?;
    if rest.is_empty() { Some(record) } else { None }
}

fn decode_body(tag: u8, rest: &[u8]) -> Option<(Record, &[u8])> {
    match tag {
        0x10 => Some((Record::Genesis, rest)),
        0x11 => decode_kind_op(rest, true),
        0x12 => decode_kind_op(rest, false),
        0x13 => decode_create_node(rest),
        0x14 => decode_label_node(rest),
        0x15 => decode_id_op(rest, true),
        0x16 => decode_create_edge(rest),
        0x17 => decode_label_edge(rest),
        0x18 => decode_id_op(rest, false),
        0x19 => decode_claim_op(rest, true),
        0x1A => decode_retire_claim(rest),
        0x1B => decode_claim_op(rest, false),
        _ => None,
    }
}

fn decode_kind_op(rest: &[u8], add: bool) -> Option<(Record, &[u8])> {
    let (kind, leftover) = decode_string(rest)?;
    let op = if add {
        Op::AddKind { kind }
    } else {
        Op::RetireKind { kind }
    };
    Some((Record::Op(op), leftover))
}

fn decode_create_node(rest: &[u8]) -> Option<(Record, &[u8])> {
    let (kind, after_kind) = decode_string(rest)?;
    let (value, leftover) = decode_opt_string(after_kind)?;
    Some((Record::Op(Op::CreateNode { kind, value }), leftover))
}

fn decode_label_node(rest: &[u8]) -> Option<(Record, &[u8])> {
    let (node, after_node) = read_u64(rest)?;
    let (kind, after_kind) = decode_string(after_node)?;
    let (value, leftover) = decode_opt_string(after_kind)?;
    Some((Record::Op(Op::LabelNode { node, kind, value }), leftover))
}

fn decode_id_op(rest: &[u8], node: bool) -> Option<(Record, &[u8])> {
    let (id, leftover) = read_u64(rest)?;
    let op = if node {
        Op::RetireNode { node: id }
    } else {
        Op::RetireEdge { edge: id }
    };
    Some((Record::Op(op), leftover))
}

fn decode_create_edge(rest: &[u8]) -> Option<(Record, &[u8])> {
    let (src, after_src) = read_u64(rest)?;
    let (dst, after_dst) = read_u64(after_src)?;
    let (kind, leftover) = decode_string(after_dst)?;
    Some((Record::Op(Op::CreateEdge { src, dst, kind }), leftover))
}

fn decode_label_edge(rest: &[u8]) -> Option<(Record, &[u8])> {
    let (edge, after_edge) = read_u64(rest)?;
    let (kind, leftover) = decode_string(after_edge)?;
    Some((Record::Op(Op::LabelEdge { edge, kind }), leftover))
}

fn decode_retire_claim(rest: &[u8]) -> Option<(Record, &[u8])> {
    let (claim, leftover) = read_u64(rest)?;
    Some((Record::Op(Op::RetireClaim { claim }), leftover))
}

fn decode_claim_op(rest: &[u8], acquire: bool) -> Option<(Record, &[u8])> {
    let (id, after_id) = read_u64(rest)?;
    let (holder, after_holder) = decode_string(after_id)?;
    let (expires_at, leftover) = read_i64(after_holder)?;
    let op = if acquire {
        Op::AcquireClaim {
            node: id,
            holder,
            expires_at,
        }
    } else {
        Op::TransferClaim {
            old: id,
            holder,
            expires_at,
        }
    };
    Some((Record::Op(op), leftover))
}

pub fn text_size(s: &str) -> usize {
    4 + s.len()
}

pub fn value_size(value: &Option<String>) -> usize {
    match value {
        None => 1,
        Some(s) => 1 + text_size(s),
    }
}

pub fn op_size(op: &Op) -> usize {
    match op {
        Op::AddKind { kind } | Op::RetireKind { kind } => 1 + text_size(kind),
        Op::CreateNode { kind, value } => 1 + text_size(kind) + value_size(value),
        Op::LabelNode { kind, value, .. } => 1 + 8 + text_size(kind) + value_size(value),
        Op::RetireNode { .. } | Op::RetireEdge { .. } | Op::RetireClaim { .. } => 1 + 8,
        Op::CreateEdge { kind, .. } => 1 + 8 + 8 + text_size(kind),
        Op::LabelEdge { kind, .. } => 1 + 8 + text_size(kind),
        Op::AcquireClaim { holder, .. } | Op::TransferClaim { holder, .. } => {
            1 + 8 + text_size(holder) + 8
        }
    }
}

pub fn encode_event(event: &LogEvent) -> Vec<u8> {
    let mut out = Vec::with_capacity(20 + event.payload.len());
    out.extend_from_slice(&encode_u64(event.seq));
    out.extend_from_slice(&encode_i64(event.timestamp));
    out.extend_from_slice(&encode_u32(event.payload.len() as u32));
    out.extend_from_slice(&event.payload);
    out
}

fn decode_event(bytes: &[u8]) -> Option<(LogEvent, &[u8])> {
    let (seq, r1) = read_u64(bytes)?;
    let (timestamp, r2) = read_i64(r1)?;
    let (plen, r3) = read_u32(r2)?;
    let len = plen as usize;
    if r3.len() < len {
        return None;
    }
    Some((
        LogEvent {
            seq,
            timestamp,
            payload: r3[..len].to_vec(),
        },
        &r3[len..],
    ))
}

fn decode_events(count: u32, mut bytes: &[u8]) -> Option<(Vec<LogEvent>, &[u8])> {
    let mut events = Vec::new();
    let mut left = count;
    while left > 0 {
        let (event, rest) = decode_event(bytes)?;
        events.push(event);
        bytes = rest;
        left -= 1;
    }
    Some((events, bytes))
}

pub fn frame_body(events: &[LogEvent]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&encode_u32(events.len() as u32));
    for event in events {
        body.extend(encode_event(event));
    }
    body
}

pub fn encode_frame(events: &[LogEvent]) -> Vec<u8> {
    let body = frame_body(events);
    let mut out = Vec::with_capacity(8 + body.len() + 4);
    let len_bytes = encode_u32(body.len() as u32);
    out.extend_from_slice(&len_bytes);
    out.extend_from_slice(&encode_u32(crc32c(&len_bytes)));
    out.extend_from_slice(&body);
    out.extend_from_slice(&encode_u32(crc32c(&body)));
    out
}

pub fn encode_frames(batches: &[Vec<LogEvent>]) -> Vec<u8> {
    let mut out = Vec::new();
    for batch in batches {
        out.extend(encode_frame(batch));
    }
    out
}

pub fn encode_file(batches: &[Vec<LogEvent>]) -> Vec<u8> {
    let mut out = encode_header().to_vec();
    out.extend(encode_frames(batches));
    out
}

enum FrameRead<'a> {
    Eof,
    Torn,
    Corrupt(Damage),
    Got(Vec<LogEvent>, &'a [u8]),
}

fn decode_frame_body(body: &[u8]) -> Option<Vec<LogEvent>> {
    let (count, rest) = read_u32(body)?;
    if count == 0 {
        return None;
    }
    let (events, leftover) = decode_events(count, rest)?;
    if leftover.is_empty() {
        Some(events)
    } else {
        None
    }
}

fn read_frame(bytes: &[u8]) -> FrameRead<'_> {
    if bytes.is_empty() {
        return FrameRead::Eof;
    }
    let Some((len, r1)) = read_u32(bytes) else {
        return FrameRead::Torn;
    };
    let Some((len_crc, r2)) = read_u32(r1) else {
        return FrameRead::Torn;
    };
    if len_crc != crc32c(&encode_u32(len)) {
        return FrameRead::Corrupt(Damage::BadLengthChecksum);
    }
    let len_n = len as usize;
    if !(4..=MAX_FRAME_LEN).contains(&len_n) {
        return FrameRead::Corrupt(Damage::BadLength);
    }
    if r2.len() < len_n {
        return FrameRead::Torn;
    }
    let body = &r2[..len_n];
    let r3 = &r2[len_n..];
    let Some((body_crc, rest)) = read_u32(r3) else {
        return FrameRead::Torn;
    };
    if body_crc != crc32c(body) {
        return FrameRead::Corrupt(Damage::BadChecksum);
    }
    match decode_frame_body(body) {
        Some(events) => FrameRead::Got(events, rest),
        None => FrameRead::Corrupt(Damage::BadBody),
    }
}

pub fn open_log(bytes: &[u8]) -> Opened {
    let mut batches = Vec::new();
    let mut rest = bytes;
    let mut offset = 0usize;
    loop {
        match read_frame(rest) {
            FrameRead::Eof | FrameRead::Torn => {
                return Opened::Ready {
                    batches,
                    kept: bytes[..offset].to_vec(),
                };
            }
            FrameRead::Corrupt(damage) => {
                return Opened::Halted {
                    batches,
                    offset,
                    damage,
                };
            }
            FrameRead::Got(events, next) => {
                offset += rest.len() - next.len();
                batches.push(events);
                rest = next;
            }
        }
    }
}

pub fn open_file(bytes: &[u8]) -> Result<Opened, HeaderError> {
    let (first_seq, rest) = decode_header(bytes)?;
    if first_seq != 1 {
        return Err(HeaderError::CorruptHeader);
    }
    match open_log(rest) {
        Opened::Ready { batches, kept } => {
            let mut full = encode_header().to_vec();
            full.extend(kept);
            Ok(Opened::Ready {
                batches,
                kept: full,
            })
        }
        Opened::Halted {
            batches,
            offset,
            damage,
        } => Ok(Opened::Halted {
            batches,
            offset: HEADER_LEN + offset,
            damage,
        }),
    }
}

impl Store {
    pub fn last_id(&self) -> u64 {
        match self.events.last() {
            Some(event) => event.id,
            None => 0,
        }
    }

    pub fn last_time(&self) -> i64 {
        match self.events.last() {
            Some(event) => event.time,
            None => 0,
        }
    }

    pub fn with_last(id: u64, time: i64) -> Self {
        Self {
            events: vec![Event { id, time }],
            kinds: Vec::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            claims: Vec::new(),
        }
    }
}

pub fn genesis(t0: i64) -> Store {
    Store {
        events: vec![Event { id: 1, time: t0 }],
        kinds: Vec::new(),
        nodes: Vec::new(),
        edges: Vec::new(),
        claims: Vec::new(),
    }
}

fn kind_known(kinds: &[KindRow], kind: &str) -> bool {
    kinds.iter().any(|row| row.kind == kind)
}

fn kind_retired(kinds: &[KindRow], kind: &str) -> bool {
    kinds
        .iter()
        .any(|row| row.kind == kind && row.action == KindAction::Retire)
}

fn node_known(nodes: &[NodeRow], node: u64) -> bool {
    nodes.iter().any(|row| row.node == node)
}

fn node_retired(nodes: &[NodeRow], node: u64) -> bool {
    nodes
        .iter()
        .any(|row| row.node == node && matches!(row.entry, NodeEntry::Retired))
}

fn edge_known(edges: &[EdgeRow], edge: u64) -> bool {
    edges.iter().any(|row| row.edge == edge)
}

fn edge_retired(edges: &[EdgeRow], edge: u64) -> bool {
    edges
        .iter()
        .any(|row| row.edge == edge && matches!(row.entry, EdgeEntry::Retired))
}

fn edge_endpoints(edges: &[EdgeRow], edge: u64) -> Option<(u64, u64)> {
    edges
        .iter()
        .find(|row| row.edge == edge)
        .map(|row| (row.src, row.dst))
}

fn stored_endpoint_retired(store: &Store, edge: u64) -> bool {
    match edge_endpoints(&store.edges, edge) {
        None => false,
        Some((a, b)) => node_retired(&store.nodes, a) || node_retired(&store.nodes, b),
    }
}

fn claim_retired(claims: &[ClaimRow], claim: u64) -> bool {
    claims
        .iter()
        .any(|row| row.claim == claim && row.status == ClaimStatus::Retired)
}

fn lease_of(claims: &[ClaimRow], claim: u64) -> Option<&ClaimRow> {
    claims
        .iter()
        .rev()
        .find(|row| row.claim == claim && row.status == ClaimStatus::Leased)
}

fn node_held(store: &Store, node: u64, ts: i64) -> bool {
    store.claims.iter().any(|row| {
        row.node == node
            && row.status == ClaimStatus::Leased
            && !claim_retired(&store.claims, row.claim)
            && ts < row.expires_at
    })
}

fn first_broken(rules: &[(Reject, bool)]) -> Option<Reject> {
    rules
        .iter()
        .find(|(_, broken)| *broken)
        .map(|(reject, _)| *reject)
}

pub fn check(store: &Store, ts: i64, op: &Op) -> Option<Reject> {
    let mut rules = Vec::new();
    rules.push((Reject::TooLarge, op_size(op) > MAX_PAYLOAD));
    rules.push((Reject::IdsExhausted, store.last_id() >= MAX_EVENT_ID));
    rules.push((Reject::ClockRewind, ts < store.last_time()));
    push_kind_rules(&mut rules, store, op);
    push_graph_rules(&mut rules, store, ts, op);
    first_broken(&rules)
}

fn push_kind_rules(rules: &mut Vec<(Reject, bool)>, store: &Store, op: &Op) {
    match op {
        Op::AddKind { kind } => {
            rules.push((Reject::KindWasRetired, kind_retired(&store.kinds, kind)));
            rules.push((Reject::KindExists, kind_known(&store.kinds, kind)));
        }
        Op::RetireKind { kind } => {
            rules.push((Reject::KindUnknown, !kind_known(&store.kinds, kind)));
            rules.push((Reject::KindAlreadyRetired, kind_retired(&store.kinds, kind)));
        }
        Op::CreateNode { kind, .. }
        | Op::LabelNode { kind, .. }
        | Op::CreateEdge { kind, .. }
        | Op::LabelEdge { kind, .. } => {
            let inactive = !kind_known(&store.kinds, kind) || kind_retired(&store.kinds, kind);
            rules.push((Reject::KindInactive, inactive));
        }
        _ => {}
    }
}

fn push_graph_rules(rules: &mut Vec<(Reject, bool)>, store: &Store, ts: i64, op: &Op) {
    match op {
        Op::LabelNode { node, .. } | Op::RetireNode { node } => {
            rules.push((Reject::NodeUnknown, !node_known(&store.nodes, *node)));
            rules.push((Reject::NodeRetired, node_retired(&store.nodes, *node)));
        }
        Op::CreateEdge { src, dst, .. } => {
            let unknown = !node_known(&store.nodes, *src) || !node_known(&store.nodes, *dst);
            let retired = node_retired(&store.nodes, *src) || node_retired(&store.nodes, *dst);
            rules.push((Reject::EndpointUnknown, unknown));
            rules.push((Reject::EndpointRetired, retired));
        }
        Op::LabelEdge { edge, .. } => {
            rules.push((Reject::EdgeUnknown, !edge_known(&store.edges, *edge)));
            rules.push((Reject::EdgeRetired, edge_retired(&store.edges, *edge)));
            rules.push((
                Reject::EndpointRetired,
                stored_endpoint_retired(store, *edge),
            ));
        }
        Op::RetireEdge { edge } => {
            rules.push((Reject::EdgeUnknown, !edge_known(&store.edges, *edge)));
            rules.push((Reject::EdgeRetired, edge_retired(&store.edges, *edge)));
        }
        Op::AcquireClaim {
            node, expires_at, ..
        } => {
            rules.push((Reject::ClaimNodeUnknown, !node_known(&store.nodes, *node)));
            rules.push((Reject::ClaimNodeRetired, node_retired(&store.nodes, *node)));
            rules.push((Reject::ExpiryNotFuture, *expires_at <= ts));
            rules.push((Reject::NodeHeld, node_held(store, *node, ts)));
        }
        Op::RetireClaim { claim } => match lease_of(&store.claims, *claim) {
            None => rules.push((Reject::ClaimUnknown, true)),
            Some(_) => rules.push((
                Reject::ClaimAlreadyRetired,
                claim_retired(&store.claims, *claim),
            )),
        },
        Op::TransferClaim {
            old, expires_at, ..
        } => match lease_of(&store.claims, *old) {
            None => rules.push((Reject::ClaimUnknown, true)),
            Some(row) => {
                rules.push((
                    Reject::ClaimAlreadyRetired,
                    claim_retired(&store.claims, *old),
                ));
                rules.push((
                    Reject::TransferNodeRetired,
                    node_retired(&store.nodes, row.node),
                ));
                rules.push((Reject::ClaimExpired, row.expires_at <= ts));
                rules.push((Reject::ExpiryNotFuture, *expires_at <= ts));
            }
        },
        _ => {}
    }
}

pub fn apply(store: &Store, ts: i64, op: &Op) -> Store {
    let id = store.last_id() + 1;
    let mut next = store.clone();
    next.events.push(Event { id, time: ts });
    apply_kinds(&mut next, id, op);
    apply_graph(&mut next, id, op);
    next
}

fn apply_kinds(store: &mut Store, id: u64, op: &Op) {
    match op {
        Op::AddKind { kind } => store.kinds.push(KindRow {
            event_id: id,
            kind: kind.clone(),
            action: KindAction::Add,
        }),
        Op::RetireKind { kind } => store.kinds.push(KindRow {
            event_id: id,
            kind: kind.clone(),
            action: KindAction::Retire,
        }),
        _ => {}
    }
}

fn apply_graph(store: &mut Store, id: u64, op: &Op) {
    match op {
        Op::CreateNode { kind, value } => store.nodes.push(NodeRow {
            event_id: id,
            node: id,
            entry: NodeEntry::Labeled {
                kind: kind.clone(),
                value: value.clone(),
            },
        }),
        Op::LabelNode { node, kind, value } => store.nodes.push(NodeRow {
            event_id: id,
            node: *node,
            entry: NodeEntry::Labeled {
                kind: kind.clone(),
                value: value.clone(),
            },
        }),
        Op::RetireNode { node } => store.nodes.push(NodeRow {
            event_id: id,
            node: *node,
            entry: NodeEntry::Retired,
        }),
        Op::CreateEdge { src, dst, kind } => store.edges.push(EdgeRow {
            event_id: id,
            edge: id,
            src: *src,
            dst: *dst,
            entry: EdgeEntry::Linked { kind: kind.clone() },
        }),
        Op::LabelEdge { edge, kind } => apply_label_edge(store, id, *edge, kind),
        Op::RetireEdge { edge } => apply_retire_edge(store, id, *edge),
        Op::AcquireClaim {
            node,
            holder,
            expires_at,
        } => store.claims.push(ClaimRow {
            event_id: id,
            claim: id,
            node: *node,
            holder: holder.clone(),
            status: ClaimStatus::Leased,
            expires_at: *expires_at,
        }),
        Op::RetireClaim { claim } => apply_retire_claim(store, id, *claim),
        Op::TransferClaim {
            old,
            holder,
            expires_at,
        } => apply_transfer_claim(store, id, *old, holder, *expires_at),
        _ => {}
    }
}

fn apply_label_edge(store: &mut Store, id: u64, edge: u64, kind: &str) {
    if let Some((src, dst)) = edge_endpoints(&store.edges, edge) {
        store.edges.push(EdgeRow {
            event_id: id,
            edge,
            src,
            dst,
            entry: EdgeEntry::Linked {
                kind: kind.to_string(),
            },
        });
    }
}

fn apply_retire_edge(store: &mut Store, id: u64, edge: u64) {
    if let Some((src, dst)) = edge_endpoints(&store.edges, edge) {
        store.edges.push(EdgeRow {
            event_id: id,
            edge,
            src,
            dst,
            entry: EdgeEntry::Retired,
        });
    }
}

fn apply_retire_claim(store: &mut Store, id: u64, claim: u64) {
    if let Some(old) = lease_of(&store.claims, claim).cloned() {
        store.claims.push(retired_row(id, &old));
    }
}

fn apply_transfer_claim(store: &mut Store, id: u64, old: u64, holder: &str, expires_at: i64) {
    if let Some(prev) = lease_of(&store.claims, old).cloned() {
        store.claims.push(retired_row(id, &prev));
        store.claims.push(ClaimRow {
            event_id: id,
            claim: id,
            node: prev.node,
            holder: holder.to_string(),
            status: ClaimStatus::Leased,
            expires_at,
        });
    }
}

fn retired_row(id: u64, old: &ClaimRow) -> ClaimRow {
    ClaimRow {
        event_id: id,
        claim: old.claim,
        node: old.node,
        holder: old.holder.clone(),
        status: ClaimStatus::Retired,
        expires_at: old.expires_at,
    }
}

pub fn step(store: &Store, ts: i64, op: &Op) -> Result<Store, Reject> {
    match check(store, ts, op) {
        Some(reject) => Err(reject),
        None => Ok(apply(store, ts, op)),
    }
}

pub fn effective_time(store: &Store, now: i64) -> i64 {
    if store.last_time() <= now {
        now
    } else {
        store.last_time()
    }
}

fn expected_seq(state: &Option<Store>) -> u64 {
    match state {
        None => 1,
        Some(store) => store.last_id() + 1,
    }
}

fn read_one(state: &Option<Store>, event: &LogEvent) -> Result<Store, Reason> {
    if event.seq != expected_seq(state) {
        return Err(Reason::WrongSeq);
    }
    match (decode_record(&event.payload), state) {
        (None, _) => Err(Reason::Undecodable),
        (Some(Record::Genesis), None) => Ok(genesis(event.timestamp)),
        (Some(Record::Genesis), Some(_)) => Err(Reason::RepeatedGenesis),
        (Some(Record::Op(_)), None) => Err(Reason::MissingGenesis),
        (Some(Record::Op(op)), Some(store)) => match step(store, event.timestamp, &op) {
            Ok(next) => Ok(next),
            Err(reject) => Err(Reason::Rejected(reject)),
        },
    }
}

pub fn replay(log: &[LogEvent]) -> Outcome {
    let mut state: Option<Store> = None;
    for event in log {
        match read_one(&state, event) {
            Err(reason) => {
                return Outcome {
                    fault: Some((expected_seq(&state), reason)),
                    state,
                };
            }
            Ok(next) => state = Some(next),
        }
    }
    Outcome { state, fault: None }
}

pub fn as_of(store: &Store, at_id: u64) -> Store {
    Store {
        events: store
            .events
            .iter()
            .filter(|event| event.id <= at_id)
            .cloned()
            .collect(),
        kinds: store
            .kinds
            .iter()
            .filter(|row| row.event_id <= at_id)
            .cloned()
            .collect(),
        nodes: store
            .nodes
            .iter()
            .filter(|row| row.event_id <= at_id)
            .cloned()
            .collect(),
        edges: store
            .edges
            .iter()
            .filter(|row| row.event_id <= at_id)
            .cloned()
            .collect(),
        claims: store
            .claims
            .iter()
            .filter(|row| row.event_id <= at_id)
            .cloned()
            .collect(),
    }
}

pub fn kinds_of(store: &Store) -> Vec<String> {
    store
        .kinds
        .iter()
        .filter(|row| row.action == KindAction::Add && !kind_retired(&store.kinds, &row.kind))
        .map(|row| row.kind.clone())
        .collect()
}

fn latest_node(nodes: &[NodeRow], node: u64) -> Option<&NodeRow> {
    nodes.iter().rev().find(|row| row.node == node)
}

fn node_view(store: &Store, node: u64) -> Option<NodeView> {
    match latest_node(&store.nodes, node) {
        Some(NodeRow {
            entry: NodeEntry::Labeled { kind, value },
            ..
        }) => Some(NodeView {
            node,
            kind: kind.clone(),
            value: value.clone(),
        }),
        _ => None,
    }
}

pub fn active_nodes(store: &Store) -> Vec<NodeView> {
    let mut views: Vec<NodeView> = store
        .nodes
        .iter()
        .filter(|row| row.event_id == row.node)
        .filter_map(|row| node_view(store, row.node))
        .collect();
    views.sort_by_key(|view| view.node);
    views
}

fn node_live(store: &Store, node: u64) -> bool {
    node_known(&store.nodes, node) && !node_retired(&store.nodes, node)
}

fn latest_edge(edges: &[EdgeRow], edge: u64) -> Option<&EdgeRow> {
    edges.iter().rev().find(|row| row.edge == edge)
}

fn edge_view(store: &Store, edge: u64) -> Option<EdgeView> {
    match latest_edge(&store.edges, edge) {
        Some(EdgeRow {
            src,
            dst,
            entry: EdgeEntry::Linked { kind },
            ..
        }) if node_live(store, *src) && node_live(store, *dst) => Some(EdgeView {
            edge,
            src: *src,
            dst: *dst,
            kind: kind.clone(),
        }),
        _ => None,
    }
}

pub fn active_edges(store: &Store) -> Vec<EdgeView> {
    let mut views: Vec<EdgeView> = store
        .edges
        .iter()
        .filter(|row| row.event_id == row.edge)
        .filter_map(|row| edge_view(store, row.edge))
        .collect();
    views.sort_by_key(|view| view.edge);
    views
}

pub fn active_claims(store: &Store, ts: i64) -> Vec<ClaimRow> {
    let mut rows: Vec<ClaimRow> = store
        .claims
        .iter()
        .filter(|row| {
            row.status == ClaimStatus::Leased
                && !claim_retired(&store.claims, row.claim)
                && ts < row.expires_at
        })
        .cloned()
        .collect();
    rows.sort_by_key(|row| row.claim);
    rows
}

pub fn bytes_hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".to_string();
    }
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(hex_digit(byte >> 4));
        out.push(hex_digit(byte & 0x0F));
    }
    out
}

fn hex_digit(n: u8) -> char {
    if n < 10 {
        char::from(b'0' + n)
    } else {
        char::from(b'a' + (n - 10))
    }
}

pub fn text_hex(s: &str) -> String {
    bytes_hex(s.as_bytes())
}

fn render_reject(reject: Reject) -> &'static str {
    match reject {
        Reject::TooLarge => "tooLarge",
        Reject::IdsExhausted => "idsExhausted",
        Reject::ClockRewind => "clockRewind",
        Reject::KindWasRetired => "kindWasRetired",
        Reject::KindExists => "kindExists",
        Reject::KindUnknown => "kindUnknown",
        Reject::KindAlreadyRetired => "kindAlreadyRetired",
        Reject::KindInactive => "kindInactive",
        Reject::NodeUnknown => "nodeUnknown",
        Reject::NodeRetired => "nodeRetired",
        Reject::EdgeUnknown => "edgeUnknown",
        Reject::EdgeRetired => "edgeRetired",
        Reject::EndpointUnknown => "endpointUnknown",
        Reject::EndpointRetired => "endpointRetired",
        Reject::ClaimNodeUnknown => "claimNodeUnknown",
        Reject::ClaimNodeRetired => "claimNodeRetired",
        Reject::ExpiryNotFuture => "expiryNotFuture",
        Reject::NodeHeld => "nodeHeld",
        Reject::ClaimUnknown => "claimUnknown",
        Reject::ClaimAlreadyRetired => "claimAlreadyRetired",
        Reject::TransferNodeRetired => "transferNodeRetired",
        Reject::ClaimExpired => "claimExpired",
    }
}

pub fn render_reason(reason: Reason) -> String {
    match reason {
        Reason::WrongSeq => "wrongSeq".to_string(),
        Reason::Undecodable => "undecodable".to_string(),
        Reason::MissingGenesis => "missingGenesis".to_string(),
        Reason::RepeatedGenesis => "repeatedGenesis".to_string(),
        Reason::Rejected(reject) => format!("rejected {}", render_reject(reject)),
    }
}

fn render_value(value: &Option<String>) -> String {
    match value {
        None => "none".to_string(),
        Some(s) => format!("some:{}", text_hex(s)),
    }
}

pub fn render_state(store: &Store) -> Vec<String> {
    let mut lines = vec![format!(
        "state {} {} {} {} {} {} {}",
        store.last_id(),
        store.last_time(),
        store.events.len(),
        store.kinds.len(),
        store.nodes.len(),
        store.edges.len(),
        store.claims.len()
    )];
    for event in &store.events {
        lines.push(format!("event {} {}", event.id, event.time));
    }
    for row in &store.kinds {
        let action = match row.action {
            KindAction::Add => "add",
            KindAction::Retire => "retire",
        };
        lines.push(format!(
            "kind {} {} {}",
            row.event_id,
            text_hex(&row.kind),
            action
        ));
    }
    for row in &store.nodes {
        lines.push(render_node_row(row));
    }
    for row in &store.edges {
        lines.push(render_edge_row(row));
    }
    for row in &store.claims {
        lines.push(render_claim_row(row));
    }
    lines
}

fn render_node_row(row: &NodeRow) -> String {
    match &row.entry {
        NodeEntry::Labeled { kind, value } => format!(
            "node {} {} labeled {} {}",
            row.event_id,
            row.node,
            text_hex(kind),
            render_value(value)
        ),
        NodeEntry::Retired => format!("node {} {} retired", row.event_id, row.node),
    }
}

fn render_edge_row(row: &EdgeRow) -> String {
    match &row.entry {
        EdgeEntry::Linked { kind } => format!(
            "edge {} {} {} {} linked {}",
            row.event_id,
            row.edge,
            row.src,
            row.dst,
            text_hex(kind)
        ),
        EdgeEntry::Retired => format!(
            "edge {} {} {} {} retired",
            row.event_id, row.edge, row.src, row.dst
        ),
    }
}

fn render_claim_row(row: &ClaimRow) -> String {
    let status = match row.status {
        ClaimStatus::Leased => "leased",
        ClaimStatus::Retired => "retired",
    };
    format!(
        "claim {} {} {} {} {} {}",
        row.event_id,
        row.claim,
        row.node,
        text_hex(&row.holder),
        status,
        row.expires_at
    )
}

pub fn render_outcome(outcome: &Outcome) -> Vec<String> {
    let mut lines = match &outcome.state {
        None => vec!["empty".to_string()],
        Some(store) => render_state(store),
    };
    match outcome.fault {
        None => lines.push("ok".to_string()),
        Some((seq, reason)) => lines.push(format!("fault {} {}", seq, render_reason(reason))),
    }
    lines
}

pub fn flatten_batches(batches: &[Vec<LogEvent>]) -> Vec<LogEvent> {
    let mut log = Vec::new();
    for batch in batches {
        log.extend(batch.iter().cloned());
    }
    log
}

pub fn write_event(store: &Store, now: i64, op: &Op) -> Result<(LogEvent, Store), Reject> {
    let ts = effective_time(store, now);
    let next = step(store, ts, op)?;
    Ok((
        LogEvent {
            seq: next.last_id(),
            timestamp: ts,
            payload: encode_record(&Record::Op(op.clone())),
        },
        next,
    ))
}

pub fn genesis_event(t0: i64) -> LogEvent {
    LogEvent {
        seq: 1,
        timestamp: t0,
        payload: encode_record(&Record::Genesis),
    }
}
