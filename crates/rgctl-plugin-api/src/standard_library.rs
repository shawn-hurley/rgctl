//! Versioned identities and invocation roles for standard-library summaries.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StandardCallable {
    EcmaArrayMap,
}
impl StandardCallable {
    pub const fn qualified_name(self) -> &'static str {
        match self {
            Self::EcmaArrayMap => "Array.prototype.map",
        }
    }
    pub const fn profile(self) -> &'static str {
        "<ecmascript:2025>"
    }
    pub const fn callback_argument(self) -> usize {
        match self {
            Self::EcmaArrayMap => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StandardCallRole {
    Invocation,
    Callback,
}

/// The written caller and reference span remain on Relation. This record links
/// an implicit callback invocation to its originating standard API call site;
/// it does not turn a callback reference into a direct source-written call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardCall {
    pub callable: StandardCallable,
    pub role: StandardCallRole,
    pub invocation_start_byte: u32,
}
