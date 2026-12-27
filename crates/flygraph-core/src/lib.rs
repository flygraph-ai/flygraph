#![forbid(unsafe_code)]

mod clock;
mod error;
mod graph;
mod observe;
mod replay;
mod rules;
mod state;

pub use clock::{Clock, FixedClock, SystemClock};
pub use error::{Category, CoreError, reject_category};
pub use flygraph_spec::{
    ClaimId, CodecError, Damage, EdgeId, EventId, FORMAT_VERSION, FrameError, FrameRead,
    HEADER_LEN, Header, HeaderError, LEGACY_MAGIC, LogEvent, MAGIC, MAX_EVENT_ID, MAX_FRAME_LEN,
    MAX_PAYLOAD, NodeId, Op, Record, Reject, TAG_ACQUIRE_CLAIM, TAG_ADD_KIND, TAG_CREATE_EDGE,
    TAG_CREATE_NODE, TAG_GENESIS, TAG_LABEL_EDGE, TAG_LABEL_NODE, TAG_RETIRE_CLAIM,
    TAG_RETIRE_EDGE, TAG_RETIRE_KIND, TAG_RETIRE_NODE, TAG_TRANSFER_CLAIM, crc32c, decode_header,
    decode_record, encode_event, encode_frame, encode_header, encode_header_version,
    encode_opt_string, encode_record, encode_string, frame_body, log_header, op_size, read_frame,
    record_fits, record_size, text_size, value_size,
};
pub use graph::{Graph, reject_of};
pub use observe::{
    EdgeView, EntityType, NodeView, Observation, active_claims, active_edges, active_nodes, as_of,
    claim_of, edge_view, entity_type, event_of, filter_nodes, kinds_of, list_edges, list_nodes,
    node_view, observe, ready, ready_filtered, unclaimed_filtered, unknown_kinds,
};
pub use replay::{
    Outcome, Reason, effective_time, expected_seq, genesis_event, replay, write_event,
};
pub use rules::{apply, check, step};
pub use state::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, Event, GraphRows, KindAction, KindRow, NodeEntry,
    NodeRow, State, genesis,
};
