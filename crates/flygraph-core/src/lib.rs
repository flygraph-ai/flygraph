#![forbid(unsafe_code)]

mod clock;
mod error;
mod graph;
mod observe;
mod replay;
mod rules;
mod state;
mod v1;
mod write;

pub use clock::{Clock, FixedClock, SystemClock};
pub use error::{Category, CoreError, RejectDetail, reject_category, reject_detail};
pub use flygraph_spec::{
    ClaimId, CodecError, Damage, EdgeId, EventId, FORMAT_VERSION, FrameError, FrameRead,
    HEADER_LEN, Header, HeaderError, LEGACY_MAGIC, LogEvent, MAGIC, MAX_EVENT_ID, MAX_FRAME_LEN,
    MAX_PAYLOAD, NodeId, Op, Record, Reject, TAG_ACQUIRE_CLAIM, TAG_ADD_KIND, TAG_CREATE_EDGE,
    TAG_CREATE_NODE, TAG_GENESIS, TAG_LABEL_EDGE, TAG_RETIRE_CLAIM, TAG_RETIRE_EDGE,
    TAG_RETIRE_KIND, TAG_RETIRE_NODE, TAG_SET_NODE_KIND, TAG_TRANSFER_CLAIM, TAG_UNSET_NODE_KIND,
    crc32c, decode_header, decode_record, encode_event, encode_frame, encode_header,
    encode_header_version, encode_opt_string, encode_record, encode_string, frame_body, log_header,
    op_size, read_frame, record_fits, record_size, text_size, value_size,
};
pub use flygraph_store::Repair;
pub use graph::{Graph, GraphFail, export_v1_store, reject_of};
pub use observe::{
    EdgeView, EntityType, KeyLookup, NodeView, Observation, ObservedClaimStatus, active_claims,
    active_edges, active_nodes, as_of, claim_of, claims_filtered, edge_view, edges_filtered,
    entity_type, event_of, filter_nodes, key_lookup, kinds_of, list_edges, list_nodes, node_by_key,
    node_key, node_kind_rows, node_view, nodes_by_value, nodes_filtered, observation_time, observe,
    observed_claim_status, ready, ready_filtered, unclaimed_filtered, unknown_kinds,
};
pub use replay::{
    Outcome, Reason, effective_time, expected_seq, genesis_event, replay, write_event,
};
pub use rules::{apply, check, step};
pub use state::{
    ClaimRow, ClaimStatus, EdgeEntry, EdgeRow, Event, KindAction, KindRow, NodeAction,
    NodeKindAction, NodeKindRow, NodeRow, State, genesis,
};
pub use v1::{V1Export, V1TimedOp};
pub use write::{NodeRef, WriteOp};
