pub const FORMAT_VERSION: u32 = 2;
pub const HEADER_LEN: usize = 32;
pub const MAX_FRAME_LEN: usize = 16_777_216;
pub const MAX_PAYLOAD: usize = 16_777_171;
pub const MAX_EVENT_ID: u64 = 9_223_372_036_854_775_807;
pub const MAGIC: [u8; 8] = [0x46, 0x4C, 0x59, 0x47, 0x52, 0x41, 0x50, 0x48];
pub const LEGACY_MAGIC: [u8; 8] = [0x46, 0x4C, 0x59, 0x47, 0x5F, 0x4C, 0x4F, 0x47];

pub const TAG_GENESIS: u8 = 0x10;
pub const TAG_ADD_KIND: u8 = 0x11;
pub const TAG_RETIRE_KIND: u8 = 0x12;
pub const TAG_CREATE_NODE: u8 = 0x13;
pub const TAG_SET_NODE_KIND: u8 = 0x14;
pub const TAG_UNSET_NODE_KIND: u8 = 0x15;
pub const TAG_RETIRE_NODE: u8 = 0x16;
pub const TAG_CREATE_EDGE: u8 = 0x17;
pub const TAG_LABEL_EDGE: u8 = 0x18;
pub const TAG_RETIRE_EDGE: u8 = 0x19;
pub const TAG_ACQUIRE_CLAIM: u8 = 0x1A;
pub const TAG_RETIRE_CLAIM: u8 = 0x1B;
pub const TAG_TRANSFER_CLAIM: u8 = 0x1C;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClaimId(u64);

impl EventId {
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl NodeId {
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl EdgeId {
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl ClaimId {
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}
