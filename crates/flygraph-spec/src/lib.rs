#![forbid(unsafe_code)]

mod codec;
mod crc;
mod frame;
mod header;
mod ids;
mod op;
mod wire;

pub use codec::{CodecError, decode_record, encode_opt_string, encode_record, encode_string};
pub use crc::crc32c;
pub use frame::{
    Damage, FrameError, FrameRead, LogEvent, encode_event, encode_frame, frame_body, read_frame,
};
pub use header::{
    Header, HeaderError, decode_header, encode_header, encode_header_version, log_header,
};
pub use ids::{
    ClaimId, EdgeId, EventId, FORMAT_VERSION, HEADER_LEN, LEGACY_MAGIC, MAGIC, MAX_EVENT_ID,
    MAX_FRAME_LEN, MAX_PAYLOAD, NodeId, TAG_ACQUIRE_CLAIM, TAG_ADD_KIND, TAG_CREATE_EDGE,
    TAG_CREATE_NODE, TAG_GENESIS, TAG_LABEL_EDGE, TAG_RETIRE_CLAIM, TAG_RETIRE_EDGE,
    TAG_RETIRE_KIND, TAG_RETIRE_NODE, TAG_SET_NODE_KIND, TAG_TRANSFER_CLAIM, TAG_UNSET_NODE_KIND,
};
pub use op::{Op, Record, Reject, op_size, record_fits, record_size, text_size, value_size};
