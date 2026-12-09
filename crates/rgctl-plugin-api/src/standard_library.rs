//! Versioned identities and invocation roles for standard-library summaries.
use serde::{Deserialize, Serialize};
#[path = "ecmascript_builtins.rs"]
mod catalog;
pub use catalog::EcmaBuiltin;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StandardCallable {
    EcmaArrayMap,
    EcmaFunctionCall,
    EcmaFunctionApply,
    EcmaFunctionBind,
    EcmaReflectApply,
    EcmaReflectConstruct,
    EcmaBuiltin(EcmaBuiltin),
}
// Canonical catalog metadata, not graph display-name classification. Preserve
// the existing const callback-role API for packed fixed-edition identities.
const fn fixed_callback_argument(name: &str) -> Option<usize> {
    let callbacks = [
        ("Array.prototype.reduce", 0),
        ("Array.prototype.reduceRight", 0),
        ("Array.prototype.sort", 0),
        ("Array.prototype.toSorted", 0),
        ("Array.prototype.flatMap", 0),
        ("Array.prototype.filter", 0),
        ("Array.prototype.forEach", 0),
        ("Array.prototype.some", 0),
        ("Array.prototype.every", 0),
        ("Array.prototype.find", 0),
        ("Array.prototype.findLast", 0),
        ("Array.prototype.findIndex", 0),
        ("Array.prototype.findLastIndex", 0),
        ("Array.from", 1),
        ("Object.groupBy", 1),
        ("Map.groupBy", 1),
        ("%TypedArray%.from", 1),
        ("Map.prototype.forEach", 0),
        ("Set.prototype.forEach", 0),
        ("JSON.parse", 1),
        ("JSON.stringify", 1),
        ("Promise", 0),
        ("Promise.try", 0),
    ];
    let mut candidate = 0;
    while candidate < callbacks.len() {
        if catalog_name(name, callbacks[candidate].0) {
            return Some(callbacks[candidate].1);
        }
        candidate += 1;
    }
    None
}
const fn catalog_name(name: &str, expected: &str) -> bool {
    let bytes = name.as_bytes();
    let expected = expected.as_bytes();
    if bytes.len() != expected.len() {
        return false;
    }
    let mut offset = 0;
    while offset < bytes.len() {
        if bytes[offset] != expected[offset] {
            return false;
        }
        offset += 1;
    }
    true
}

impl StandardCallable {
    pub const fn qualified_name(self) -> &'static str {
        match self {
            Self::EcmaArrayMap => "Array.prototype.map",
            Self::EcmaFunctionCall => "Function.prototype.call",
            Self::EcmaFunctionApply => "Function.prototype.apply",
            Self::EcmaFunctionBind => "Function.prototype.bind",
            Self::EcmaReflectApply => "Reflect.apply",
            Self::EcmaReflectConstruct => "Reflect.construct",
            Self::EcmaBuiltin(id) => id.qualified_name(),
        }
    }
    pub fn from_qualified_name(name: &str) -> Option<Self> {
        Some(match name {
            "Array.prototype.map" => Self::EcmaArrayMap,
            "Function.prototype.call" => Self::EcmaFunctionCall,
            "Function.prototype.apply" => Self::EcmaFunctionApply,
            "Function.prototype.bind" => Self::EcmaFunctionBind,
            "Reflect.apply" => Self::EcmaReflectApply,
            "Reflect.construct" => Self::EcmaReflectConstruct,
            _ => Self::EcmaBuiltin(EcmaBuiltin::from_qualified_name(name)?),
        })
    }
    pub fn catalog() -> impl Iterator<Item = Self> {
        [
            Self::EcmaArrayMap,
            Self::EcmaFunctionCall,
            Self::EcmaFunctionApply,
            Self::EcmaFunctionBind,
            Self::EcmaReflectApply,
            Self::EcmaReflectConstruct,
        ]
        .into_iter()
        .chain(EcmaBuiltin::all().map(Self::EcmaBuiltin))
    }
    pub const fn profile(self) -> &'static str {
        "<ecmascript:2025>"
    }
    pub const fn callback_argument(self) -> Option<usize> {
        match self {
            Self::EcmaArrayMap | Self::EcmaReflectApply | Self::EcmaReflectConstruct => Some(0),
            Self::EcmaBuiltin(id) => fixed_callback_argument(id.qualified_name()),
            Self::EcmaFunctionCall | Self::EcmaFunctionApply | Self::EcmaFunctionBind => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StandardCallRole {
    Invocation,
    Callback,
    /// A source-written construction attempt reaches this intrinsic constructor.
    Construction,
    /// Evaluating a canonical builtin function value does not invoke it.
    Reference,
    /// This API may invoke another canonical builtin at the written wrapper
    /// site. The wrapper remains `StandardCall.callable`; neither endpoint is
    /// recovered from a display name or a legacy relation target hint.
    BuiltinCallback {
        target: StandardCallable,
    },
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
