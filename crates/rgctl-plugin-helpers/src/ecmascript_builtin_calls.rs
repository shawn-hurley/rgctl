//! Source-derived intrinsic selection. This is not a library-effect interpreter.
//! Brands and aliases are indexed once per file; source operands remain intact.
//! The fixed catalog follows ECMA-262, 16th edition (2025), chapters 19–28
//! and Annex B: https://262.ecma-international.org/16.0/.
use crate::ecmascript::identifier_name;
use crate::ecmascript_receivers::FieldMask;
use crate::ecmascript_source_facts::{
    AccessorEffect, AccessorKind, CallableProof, ReferenceEffect, ReferenceOperation,
};
use rgctl_plugin_api::{
    BindingVisibility, CallBinding, Relation, RelationType, StandardCall, StandardCallRole,
    StandardCallable, Symbol, SymbolType,
};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    sync::OnceLock,
};
use tree_sitter::Node;

type Span = (usize, usize);
const MAX_DEPTH: usize = 2048;
const GLOBAL_CTORS: &[&str] = &[
    "AggregateError",
    "Array",
    "ArrayBuffer",
    "BigInt",
    "BigInt64Array",
    "BigUint64Array",
    "Boolean",
    "DataView",
    "Date",
    "Error",
    "EvalError",
    "FinalizationRegistry",
    "Float16Array",
    "Float32Array",
    "Float64Array",
    "Function",
    "Int8Array",
    "Int16Array",
    "Int32Array",
    "Iterator",
    "Map",
    "Number",
    "Object",
    "Promise",
    "Proxy",
    "RangeError",
    "ReferenceError",
    "RegExp",
    "Set",
    "SharedArrayBuffer",
    "String",
    "Symbol",
    "SyntaxError",
    "TypeError",
    "Uint8Array",
    "Uint8ClampedArray",
    "Uint16Array",
    "Uint32Array",
    "URIError",
    "WeakMap",
    "WeakRef",
    "WeakSet",
];
const GLOBAL_NUMBERS: &[&str] = &["NaN", "Infinity"];
const GLOBAL_FUNCTIONS: &[&str] = &[
    "eval",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "decodeURI",
    "decodeURIComponent",
    "encodeURI",
    "encodeURIComponent",
    "escape",
    "unescape",
];
const WELL_KNOWN: &[&str] = &[
    "asyncIterator",
    "hasInstance",
    "isConcatSpreadable",
    "iterator",
    "match",
    "matchAll",
    "replace",
    "search",
    "species",
    "split",
    "toPrimitive",
    "toStringTag",
    "unscopables",
];
fn text<'a>(node: Node<'_>, source: &'a [u8]) -> &'a str {
    node.utf8_text(source).unwrap_or("")
}
fn span(node: Node<'_>) -> Span {
    (node.start_byte(), node.end_byte())
}
fn typed_constructor(name: &str) -> bool {
    matches!(
        name,
        "BigInt64Array"
            | "BigUint64Array"
            | "Float16Array"
            | "Float32Array"
            | "Float64Array"
            | "Int8Array"
            | "Int16Array"
            | "Int32Array"
            | "Uint8Array"
            | "Uint8ClampedArray"
            | "Uint16Array"
            | "Uint32Array"
    )
}
pub(crate) fn constructor(name: &str) -> bool {
    (GLOBAL_CTORS.contains(&name) && !matches!(name, "BigInt" | "Symbol"))
        || matches!(
            name,
            "%TypedArray%" | "GeneratorFunction" | "AsyncGeneratorFunction" | "AsyncFunction"
        )
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key<'a> {
    Name(Cow<'a, str>),
    Private(Cow<'a, str>),
    Symbol(&'static str),
    UniqueSymbol(usize),
}
impl<'a> Key<'a> {
    fn named(&self, name: &str) -> bool {
        matches!(self,Self::Name(value) if value==name)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Proto {
    Object,
    Function,
    Array,
    String,
    Boolean,
    Number,
    BigInt,
    Symbol,
    RegExp,
    Date,
    Map,
    Set,
    WeakMap,
    WeakSet,
    WeakRef,
    FinalizationRegistry,
    ArrayBuffer,
    SharedArrayBuffer,
    DataView,
    Error(&'static str),
    TypedArray(Option<&'static str>),
    Iterator,
    Promise,
    ArrayIterator,
    StringIterator,
    MapIterator,
    SetIterator,
    RegExpIterator,
    IteratorHelper,
    IteratorWrapper,
    GeneratorFunction,
    AsyncFunction,
    AsyncGeneratorFunction,
    Generator,
    AsyncGenerator,
    AsyncIterator,
}
impl Proto {
    fn owner(self) -> &'static str {
        match self {
            Self::Object => "Object.prototype",
            Self::Function => "Function.prototype",
            Self::Array => "Array.prototype",
            Self::String => "String.prototype",
            Self::Boolean => "Boolean.prototype",
            Self::Number => "Number.prototype",
            Self::BigInt => "BigInt.prototype",
            Self::Symbol => "Symbol.prototype",
            Self::RegExp => "RegExp.prototype",
            Self::Date => "Date.prototype",
            Self::Map => "Map.prototype",
            Self::Set => "Set.prototype",
            Self::WeakMap => "WeakMap.prototype",
            Self::WeakSet => "WeakSet.prototype",
            Self::WeakRef => "WeakRef.prototype",
            Self::FinalizationRegistry => "FinalizationRegistry.prototype",
            Self::ArrayBuffer => "ArrayBuffer.prototype",
            Self::SharedArrayBuffer => "SharedArrayBuffer.prototype",
            Self::DataView => "DataView.prototype",
            Self::Error(_) => "Error.prototype",
            Self::TypedArray(_) => "%TypedArray%.prototype",
            Self::Iterator => "Iterator.prototype",
            Self::Promise => "Promise.prototype",
            Self::ArrayIterator => "%ArrayIteratorPrototype%",
            Self::StringIterator => "%StringIteratorPrototype%",
            Self::MapIterator => "%MapIteratorPrototype%",
            Self::SetIterator => "%SetIteratorPrototype%",
            Self::RegExpIterator => "%RegExpStringIteratorPrototype%",
            Self::IteratorHelper => "%IteratorHelperPrototype%",
            Self::IteratorWrapper => "%WrapForValidIteratorPrototype%",
            Self::GeneratorFunction => "GeneratorFunction.prototype",
            Self::AsyncFunction => "AsyncFunction.prototype",
            Self::AsyncGeneratorFunction => "AsyncGeneratorFunction.prototype",
            Self::Generator => "%GeneratorPrototype%",
            Self::AsyncGenerator => "%AsyncGeneratorPrototype%",
            Self::AsyncIterator => "%AsyncIteratorPrototype%",
        }
    }
    fn parent(self) -> Option<Self> {
        match self {
            Self::Object => None,
            Self::TypedArray(Some(_)) => Some(Self::TypedArray(None)),
            Self::Error(name) if name != "Error" => Some(Self::Error("Error")),
            Self::ArrayIterator
            | Self::StringIterator
            | Self::MapIterator
            | Self::SetIterator
            | Self::RegExpIterator
            | Self::IteratorHelper
            | Self::IteratorWrapper
            | Self::Generator => Some(Self::Iterator),
            Self::AsyncGenerator => Some(Self::AsyncIterator),
            Self::GeneratorFunction | Self::AsyncFunction | Self::AsyncGeneratorFunction => {
                Some(Self::Function)
            }
            _ => Some(Self::Object),
        }
    }
    fn ctor(self) -> Option<&'static str> {
        Some(match self {
            Self::Object => "Object",
            Self::Function => "Function",
            Self::Array => "Array",
            Self::String => "String",
            Self::Boolean => "Boolean",
            Self::Number => "Number",
            Self::BigInt => "BigInt",
            Self::Symbol => "Symbol",
            Self::RegExp => "RegExp",
            Self::Date => "Date",
            Self::Map => "Map",
            Self::Set => "Set",
            Self::WeakMap => "WeakMap",
            Self::WeakSet => "WeakSet",
            Self::WeakRef => "WeakRef",
            Self::FinalizationRegistry => "FinalizationRegistry",
            Self::ArrayBuffer => "ArrayBuffer",
            Self::SharedArrayBuffer => "SharedArrayBuffer",
            Self::DataView => "DataView",
            Self::Error(name) => name,
            Self::TypedArray(name) => name.unwrap_or("%TypedArray%"),
            Self::Iterator => "Iterator",
            Self::Promise => "Promise",
            Self::GeneratorFunction => "GeneratorFunction",
            Self::AsyncFunction => "AsyncFunction",
            Self::AsyncGeneratorFunction => "AsyncGeneratorFunction",
            _ => return None,
        })
    }
}
fn prototype(name: &'static str) -> Option<Proto> {
    Some(match name {
        "Object" => Proto::Object,
        "Function" => Proto::Function,
        "Array" => Proto::Array,
        "String" => Proto::String,
        "Boolean" => Proto::Boolean,
        "Number" => Proto::Number,
        "BigInt" => Proto::BigInt,
        "Symbol" => Proto::Symbol,
        "RegExp" => Proto::RegExp,
        "Date" => Proto::Date,
        "Map" => Proto::Map,
        "Set" => Proto::Set,
        "WeakMap" => Proto::WeakMap,
        "WeakSet" => Proto::WeakSet,
        "WeakRef" => Proto::WeakRef,
        "FinalizationRegistry" => Proto::FinalizationRegistry,
        "ArrayBuffer" => Proto::ArrayBuffer,
        "SharedArrayBuffer" => Proto::SharedArrayBuffer,
        "DataView" => Proto::DataView,
        "Error" | "EvalError" | "RangeError" | "ReferenceError" | "SyntaxError" | "TypeError"
        | "URIError" | "AggregateError" => Proto::Error(name),
        "%TypedArray%" => Proto::TypedArray(None),
        "Iterator" => Proto::Iterator,
        "Promise" => Proto::Promise,
        "GeneratorFunction" => Proto::GeneratorFunction,
        "AsyncFunction" => Proto::AsyncFunction,
        "AsyncGeneratorFunction" => Proto::AsyncGeneratorFunction,
        _ if typed_constructor(name) => Proto::TypedArray(Some(name)),
        _ => return None,
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Function {
    Ordinary,
    Class,
    Arrow,
    Generator,
    Async,
    AsyncGenerator,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Unknown,
    Null,
    Undefined,
    /// Exact source-derived unsigned scalar, with no fabricated source node.
    Unsigned(u64),
    Namespace(&'static str),
    Builtin(StandardCallable),
    Function(Function),
    Prototype(Proto),
    Instance(Proto),
    Object,
    /// Noncallable, nonrevocable Proxy with constructor operands in this index.
    Proxy,
    Symbol(&'static str),
    UniqueSymbol(usize),
}
impl Kind {
    fn is_nullish(self) -> bool {
        matches!(self, Self::Null | Self::Undefined)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Root {
    Node(usize),
    FunctionPrototype(usize),
    InstanceFields(usize),
    Global(&'static str),
    Prototype(Proto),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Value {
    kind: Kind,
    root: Option<Root>,
}
impl Value {
    const UNKNOWN: Self = Self {
        kind: Kind::Unknown,
        root: None,
    };
    fn node(kind: Kind, index: usize) -> Self {
        Self {
            kind,
            root: Some(Root::Node(index)),
        }
    }
    fn proto(proto: Proto) -> Self {
        Self {
            kind: Kind::Prototype(proto),
            root: Some(Root::Prototype(proto)),
        }
    }
    fn global(name: &'static str) -> Self {
        if let Some(api) = StandardCallable::from_qualified_name(name) {
            Self::builtin(api)
        } else {
            Self {
                kind: if GLOBAL_NUMBERS.contains(&name) {
                    Kind::Instance(Proto::Number)
                } else {
                    Kind::Namespace(name)
                },
                root: Some(Root::Global(name)),
            }
        }
    }
    fn builtin(api: StandardCallable) -> Self {
        Self {
            kind: Kind::Builtin(api),
            root: Some(Root::Global(function_identity(api.qualified_name()))),
        }
    }
}
fn numeric_global(value: Value) -> Option<&'static str> {
    if value.kind != Kind::Instance(Proto::Number) {
        return None;
    }
    let Root::Global(name) = value.root? else {
        return None;
    };
    GLOBAL_NUMBERS.contains(&name).then_some(name)
}
fn function_identity(name: &'static str) -> &'static str {
    match name {
        "Array.prototype[Symbol.iterator]" => "Array.prototype.values",
        "%TypedArray%.prototype[Symbol.iterator]" => "%TypedArray%.prototype.values",
        "Map.prototype[Symbol.iterator]" => "Map.prototype.entries",
        "Set.prototype.keys" | "Set.prototype[Symbol.iterator]" => "Set.prototype.values",
        "Number.parseInt" => "parseInt",
        "Number.parseFloat" => "parseFloat",
        "String.prototype.trimLeft" => "String.prototype.trimStart",
        "String.prototype.trimRight" => "String.prototype.trimEnd",
        "%TypedArray%.prototype.toString" => "Array.prototype.toString",
        _ => name,
    }
}
#[derive(Default)]
struct Members {
    names: HashMap<&'static str, StandardCallable>,
    symbols: HashMap<&'static str, StandardCallable>,
}
#[derive(Default)]
struct Catalog {
    owners: HashMap<&'static str, Members>,
}
impl Catalog {
    fn get() -> &'static Self {
        static C: OnceLock<Catalog> = OnceLock::new();
        C.get_or_init(|| {
            let mut result = Self::default();
            for api in StandardCallable::catalog() {
                let name = api.qualified_name();
                // These properties share the exact intrinsic function, rather than
                // creating a distinct callable (ECMA-262 16th edition clauses
                // 21.1.2.12–13, 23.1.3.40, 23.2.3.34/37, 24.1.3.12,
                // and 24.2.4.13/18).
                let canonical = match name {
                    "Number.parseFloat" => "parseFloat",
                    "Number.parseInt" => "parseInt",
                    "Array.prototype[Symbol.iterator]" => "Array.prototype.values",
                    "Map.prototype[Symbol.iterator]" => "Map.prototype.entries",
                    "Set.prototype.keys" | "Set.prototype[Symbol.iterator]" => {
                        "Set.prototype.values"
                    }
                    "%TypedArray%.prototype[Symbol.iterator]" => "%TypedArray%.prototype.values",
                    "%TypedArray%.prototype.toString" => "Array.prototype.toString",
                    _ => name,
                };
                let api = StandardCallable::from_qualified_name(canonical)
                    .expect("catalog intrinsic alias");
                if let Some((owner, symbol)) = name
                    .split_once("[Symbol.")
                    .and_then(|(owner, key)| key.strip_suffix(']').map(|key| (owner, key)))
                {
                    result
                        .owners
                        .entry(owner)
                        .or_default()
                        .symbols
                        .insert(symbol, api);
                } else if let Some((owner, key)) = name.rsplit_once('.') {
                    result
                        .owners
                        .entry(owner)
                        .or_default()
                        .names
                        .insert(key, api);
                }
            }
            result
        })
    }
    fn lookup(&self, owner: &str, key: &Key<'_>) -> Option<StandardCallable> {
        let members = self.owners.get(owner)?;
        match key {
            Key::Name(name) => members.names.get(name.as_ref()).copied(),
            Key::Symbol(name) => members.symbols.get(name).copied(),
            Key::Private(_) | Key::UniqueSymbol(_) => None,
        }
    }
}
#[derive(Clone, Copy)]
enum Descriptor {
    Data(usize, Option<bool>),
    /// Generated data property, distinct from a source expression reference.
    Unsigned(u64, Option<bool>),
    Unknown,
    Accessor {
        get: Option<usize>,
        set: Option<usize>,
        yield_known: bool,
        enumerable: Option<bool>,
    },
}
enum PropertyLookup {
    Known(Descriptor),
    Fallback(Value),
    Unknown,
}
#[derive(Clone, Copy)]
enum GetterReturn {
    Value(usize),
    Undefined,
    Abrupt,
    Unknown,
}
#[derive(Clone)]
struct PropertyWrite {
    property: Descriptor,
    site: usize,
    definition: Option<Root>,
}
#[derive(Clone, Copy)]
struct ResultSite {
    id: usize,
    construct: bool,
    depth: usize,
    ignore: bool,
}

#[derive(Default)]
struct Slots<'a> {
    known: HashMap<Key<'a>, Descriptor>,
    opaque: bool,
    prototype: Option<usize>,
}
#[derive(Clone, Copy)]
enum Mutation {
    Only(usize),
    MultipleOrUnknown,
}
impl Mutation {
    fn applies(self, except: Option<usize>) -> bool {
        !matches!(self, Self::Only(site) if Some(site) == except)
    }
}
fn record_mutation<K: Eq + std::hash::Hash>(
    map: &mut HashMap<K, Mutation>,
    key: K,
    site: Option<usize>,
) {
    map.entry(key)
        .and_modify(|old| {
            if !matches!((*old, site), (Mutation::Only(old), Some(site)) if old == site) {
                *old = Mutation::MultipleOrUnknown;
            }
        })
        .or_insert(
            site.map(Mutation::Only)
                .unwrap_or(Mutation::MultipleOrUnknown),
        );
}
#[derive(Default)]
struct Changes<'a> {
    all: HashMap<Root, Mutation>,
    keys: HashMap<Root, HashMap<Key<'a>, Mutation>>,
    globals: HashSet<&'static str>,
}
impl<'a> Changes<'a> {
    fn blocks(&self, root: Option<Root>, key: &Key<'_>) -> bool {
        self.blocks_except(root, key, None)
    }
    fn blocks_except(&self, root: Option<Root>, key: &Key<'_>, except: Option<usize>) -> bool {
        root.is_some_and(|root| {
            self.all
                .get(&root)
                .is_some_and(|change| change.applies(except))
                || self
                    .keys
                    .get(&root)
                    .and_then(|keys| keys.get(key))
                    .is_some_and(|change| change.applies(except))
        })
    }
    fn write(&mut self, root: Option<Root>, key: Option<Key<'a>>, site: Option<usize>) {
        if root == Some(Root::Global("globalThis")) {
            if let Some(Key::Name(name)) = &key {
                if let Some(global) = GLOBAL_CTORS
                    .iter()
                    .chain(GLOBAL_FUNCTIONS)
                    .chain(GLOBAL_NUMBERS)
                    .copied()
                    .chain(["Math", "JSON", "Reflect", "Atomics", "globalThis"])
                    .find(|g| *g == name.as_ref())
                {
                    self.globals.insert(global);
                }
            } else if key.is_none() {
                self.globals.extend(
                    GLOBAL_CTORS
                        .iter()
                        .chain(GLOBAL_FUNCTIONS)
                        .chain(GLOBAL_NUMBERS)
                        .copied()
                        .chain(["Math", "JSON", "Reflect", "Atomics", "globalThis"]),
                );
            }
        }
        if let Some(root) = root {
            if let Some(key) = key {
                record_mutation(self.keys.entry(root).or_default(), key, site);
            } else {
                record_mutation(&mut self.all, root, site);
            }
        }
    }
}
#[derive(Clone, Copy)]
struct Site {
    api: StandardCallable,
    construction: bool,
    owner: Option<usize>,
}
struct Owner {
    from: String,
    file: String,
    language: Option<std::borrow::Cow<'static, str>>,
    discriminator: Option<Box<str>>,
}
#[derive(Clone, Copy)]
struct ClassExecution {
    owner: usize,
    evaluation_owner: Option<usize>,
}
struct Record<'a> {
    node: Node<'a>,
    in_function: bool,
    in_class: bool,
    dynamic_scope: Option<usize>,
    function_owner: Option<usize>,
    // Source execution ownership is distinct from lexical/native syntax scope.
    execution_owner: Option<usize>,
    // A var initializer can have run on a prior iteration in this owner.
    repeated: bool,
}
/// Immutable source selections produced from one bounded indexed traversal.
#[derive(Default)]
pub struct BuiltinCalls<'a> {
    sites: HashMap<usize, Site>,
    module_sites: Vec<Node<'a>>,
    owners: HashMap<usize, Owner>,
}
#[derive(Default)]
pub(crate) struct SourceFacts<'a, 'v> {
    index: Option<Index<'a, 'v>>,
    projection: BuiltinCalls<'a>,
    effects: Vec<AccessorEffect<'a>>,
    reference_effects: Vec<ReferenceEffect<'a>>,
    owners: HashMap<usize, Node<'a>>,
}
struct Index<'a, 'v> {
    source: &'a [u8],
    visibility: &'v BindingVisibility<'a>,
    nodes: Vec<Record<'a>>,
    ids: HashMap<usize, usize>,
    initializers: HashMap<Span, usize>,
    functions: HashMap<Span, (Function, usize)>,
    slots: HashMap<Root, Slots<'a>>,
    values: Vec<Value>,
    changed_bindings: HashSet<Span>,
    changes: Changes<'a>,
    dependents: Vec<Vec<usize>>,
    // Sparse direct return-expression notifications, deduplicated across solves.
    return_dependencies: HashSet<(usize, usize)>,
    arguments: HashMap<usize, Vec<usize>>,
    array_items: HashMap<usize, Vec<usize>>,
    property_writes: HashMap<(Root, Key<'a>), Vec<PropertyWrite>>,
    getter_returns: HashMap<usize, GetterReturn>,
    property_other_writes: HashSet<(Root, Key<'a>)>,
    property_call_mutations: HashMap<Root, Mutation>,
    early_invocations: HashMap<usize, usize>,
    accessor_uncertain: HashSet<Root>,
    // Finite source candidates, not a runtime enumeration of array-like length.
    indexed_keys: HashMap<Root, Vec<(u64, Key<'a>)>>,
}
fn accessor_kind(node: Node<'_>) -> Option<AccessorKind> {
    if node.kind() != "method_definition" {
        return None;
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find_map(|token| match token.kind() {
            "get" => Some(AccessorKind::Get),
            "set" => Some(AccessorKind::Set),
            _ => None,
        })
}
// Erased wrappers retain their actual expression identity but add no execution.
// No call, member, construction, await or branch body is interpreted here.
fn simple_return_value(node: Node<'_>) -> bool {
    matches!(
        crate::ecmascript_receivers::unparen(node).kind(),
        "identifier"
            | "undefined"
            | "number"
            | "string"
            | "true"
            | "false"
            | "null"
            | "function_expression"
            | "arrow_function"
            | "object"
            | "array"
    )
}
// A local literal initializer cannot invoke user code or read a TDZ binding.
fn primitive_local_declaration<'a>(
    node: Node<'_>,
    source: &'a [u8],
    names: &mut HashSet<Cow<'a, str>>,
) -> bool {
    if !matches!(node.kind(), "lexical_declaration" | "variable_declaration")
        || node.has_error()
        || !node
            .child(0)
            .is_some_and(|kind| matches!(kind.kind(), "let" | "const" | "var"))
    {
        return false;
    }
    let mut declarations = 0;
    let mut cursor = node.walk();
    for declaration in node
        .named_children(&mut cursor)
        .filter(|node| node.kind() != "comment")
    {
        if declaration.kind() != "variable_declarator" {
            return false;
        }
        let Some(name) = declaration
            .child_by_field_name("name")
            .filter(|name| name.kind() == "identifier")
        else {
            return false;
        };
        if !declaration
            .child_by_field_name("value")
            .is_some_and(|value| {
                matches!(
                    value.kind(),
                    "true" | "false" | "null" | "number" | "string"
                )
            })
            || !identifier_name(text(name, source)).is_some_and(|name| names.insert(name))
        {
            return false;
        }
        declarations += 1;
    }
    declarations > 0
}
fn simple_return_parameters<'a>(
    node: Node<'_>,
    source: &'a [u8],
    names: &mut HashSet<Cow<'a, str>>,
) -> bool {
    let Some(parameters) = node
        .child_by_field_name("parameters")
        .or_else(|| node.child_by_field_name("parameter"))
    else {
        return true;
    };
    let insert = |parameter: Node<'_>, names: &mut HashSet<Cow<'a, str>>| {
        let name = if parameter.kind() == "identifier" {
            parameter
        } else if matches!(
            parameter.kind(),
            "required_parameter" | "optional_parameter"
        ) && parameter.child_by_field_name("value").is_none()
        {
            let Some(pattern) = parameter
                .child_by_field_name("pattern")
                .filter(|pattern| pattern.kind() == "identifier")
            else {
                return false;
            };
            let mut cursor = parameter.walk();
            if parameter.named_children(&mut cursor).any(|child| {
                child.id() != pattern.id() && !matches!(child.kind(), "type_annotation" | "comment")
            }) {
                return false;
            }
            pattern
        } else {
            return false;
        };
        identifier_name(text(name, source)).is_some_and(|name| names.insert(name))
    };
    if parameters.kind() == "identifier" {
        return insert(parameters, names);
    }
    if parameters.kind() != "formal_parameters" || parameters.has_error() {
        return false;
    }
    let mut cursor = parameters.walk();
    parameters
        .named_children(&mut cursor)
        .filter(|node| node.kind() != "comment")
        .all(|parameter| insert(parameter, names))
}
fn source_function(node: Node<'_>) -> Option<Function> {
    let kind = node.kind();
    if matches!(
        kind,
        "class" | "class_declaration" | "abstract_class_declaration"
    ) {
        return Some(Function::Class);
    }
    if !matches!(
        kind,
        "function_declaration"
            | "function_expression"
            | "generator_function"
            | "generator_function_declaration"
            | "arrow_function"
            | "method_definition"
    ) {
        return None;
    }
    let mut cursor = node.walk();
    let async_fn = node.children(&mut cursor).any(|n| n.kind() == "async");
    let generator = kind.contains("generator") || {
        let mut c = node.walk();
        node.children(&mut c).any(|n| n.kind() == "*")
    };
    Some(
        match (
            async_fn,
            generator,
            matches!(kind, "arrow_function" | "method_definition"),
        ) {
            (true, true, _) => Function::AsyncGenerator,
            (false, true, _) => Function::Generator,
            (true, false, _) => Function::Async,
            (_, _, true) => Function::Arrow,
            _ => Function::Ordinary,
        },
    )
}
/// Construction capability of a recognized source header, independent of body coverage.
/// A class constructor procedure is classified through its contextual owning class.
pub fn source_constructible(node: Node<'_>) -> Option<bool> {
    let kind = source_function(node)?;
    let body = node.child_by_field_name("body")?;
    if body.is_missing() {
        return None;
    }
    let mut cursor = node.walk();
    if node
        .children(&mut cursor)
        .any(|child| child.id() != body.id() && (child.has_error() || child.is_missing()))
    {
        return None;
    }
    Some(matches!(kind, Function::Ordinary | Function::Class))
}

/// Canonical intrinsic metadata shared with native factory summaries.
pub fn intrinsic_constructible(api: StandardCallable) -> bool {
    constructor(api.qualified_name())
}

/// Owned source-unit input; no borrowed CST or graph identity escapes the producer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandardCallableSpan {
    pub start: u32,
    pub end: u32,
    pub callable: StandardCallable,
}

/// Project builtin values once from the selected language's existing lexical rules.
pub fn standard_callable_value_spans(
    root: Node<'_>,
    source: &[u8],
    semantics: &'static rgctl_plugin_api::LanguageSemantics,
) -> Vec<StandardCallableSpan> {
    native_source_projection(root, source, semantics).standard_values
}
pub(crate) fn native_source_projection(
    root: Node<'_>,
    source: &[u8],
    semantics: &'static rgctl_plugin_api::LanguageSemantics,
) -> crate::ecmascript::NativeSourceProjection {
    if !matches!(semantics.id, "javascript" | "typescript") {
        return Default::default();
    }
    let mut lexical = rgctl_plugin_api::LexicalCallTargets::with_semantics(semantics);
    let mut pending = vec![(root, 0usize)];
    while let Some((node, depth)) = pending.pop() {
        if depth > MAX_DEPTH {
            return Default::default();
        }
        lexical.observe(node, source);
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            pending.push((child, depth + 1));
        }
    }
    let visibility = lexical.value_visibility();
    let facts = SourceFacts::new(root, source, &visibility, &[]);
    let receivers =
        crate::ecmascript_receivers::ReceiverTargets::new(&facts, source, &[], &visibility);
    let standard_values = facts
        .standard_values()
        .filter_map(|(node, callable)| {
            Some(StandardCallableSpan {
                start: u32::try_from(node.start_byte()).ok()?,
                end: u32::try_from(node.end_byte()).ok()?,
                callable,
            })
        })
        .collect();
    let source_span = |node: Node<'_>| {
        Some((
            u32::try_from(node.start_byte()).ok()?,
            u32::try_from(node.end_byte()).ok()?,
        ))
    };
    let mut getters: Vec<_> = facts
        .accessor_effects()
        .iter()
        .copied()
        .chain(receivers.accessor_effects(&facts))
        .filter(|effect| effect.kind == AccessorKind::Get)
        .filter_map(|effect| {
            if !matches!(
                effect.site.kind(),
                "member_expression" | "subscript_expression"
            ) {
                return None;
            }
            // Native value invocation currently captures pure reads only;
            // compound/update Get+Set completion remains a separate contract.
            if accessor_operations(effect.site) != (true, false) {
                return None;
            }
            let receiver = effect.site.child_by_field_name("object")?;
            // Super's actual receiver is implicit this, not its syntax value.
            // Preserve the existing unresolved native contract until supplied.
            if receiver.kind() == "super" {
                return None;
            }
            Some(crate::ecmascript::GetterReadSpan {
                read: source_span(effect.site)?,
                getter: source_span(effect.target)?,
                receiver: source_span(receiver)?,
            })
        })
        .collect();
    getters.sort_by_key(|getter| (getter.read, getter.getter, getter.receiver));
    getters.dedup();
    crate::ecmascript::NativeSourceProjection {
        standard_values,
        getters,
    }
}

/// Shared erased-TypeScript subtree boundary for source and native lowering.
pub fn erased_type(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "type_annotation"
            | "type_arguments"
            | "type_parameters"
            | "type_query"
            | "type_alias_declaration"
            | "interface_declaration"
            | "ambient_declaration"
            | "function_signature"
            | "method_signature"
            | "abstract_method_signature"
            | "generic_type"
            | "nested_type_identifier"
            | "predefined_type"
            | "union_type"
            | "intersection_type"
            | "object_type"
            | "function_type"
            | "constructor_type"
            | "infer_type"
            | "literal_type"
            | "readonly_type"
            | "array_type"
            | "tuple_type"
            | "parenthesized_type"
            | "rest_type"
            | "optional_type"
            | "index_type_query"
            | "conditional_type"
            | "type_predicate"
            | "asserts_annotation"
            | "import_type"
    )
}

fn runtime_value(node: Node<'_>) -> bool {
    if !matches!(
        node.kind(),
        "identifier"
            | "shorthand_property_identifier"
            | "member_expression"
            | "subscript_expression"
            | "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "type_assertion"
            | "instantiation_expression"
            | "call_expression"
            | "new_expression"
    ) {
        return false;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    if matches!(
        parent.kind(),
        "formal_parameters"
            | "import_clause"
            | "import_specifier"
            | "namespace_import"
            | "export_specifier"
            | "labeled_statement"
            | "break_statement"
            | "continue_statement"
    ) {
        return false;
    }
    if matches!(parent.kind(), "required_parameter" | "optional_parameter")
        && !parent
            .child_by_field_name("value")
            .is_some_and(|value| value.id() == node.id())
    {
        return false;
    }
    if parent.kind() == "assignment_pattern"
        && parent
            .child_by_field_name("left")
            .is_some_and(|left| left.id() == node.id())
    {
        return false;
    }
    if matches!(
        parent.kind(),
        "variable_declarator"
            | "function_declaration"
            | "function_expression"
            | "generator_function"
            | "generator_function_declaration"
            | "class"
            | "class_declaration"
            | "abstract_class_declaration"
            | "method_definition"
            | "field_definition"
            | "public_field_definition"
            | "property_definition"
            | "internal_module"
    ) && parent
        .child_by_field_name("name")
        .is_some_and(|name| name.id() == node.id())
    {
        return false;
    }
    if parent.kind() == "arrow_function"
        && parent
            .child_by_field_name("parameter")
            .is_some_and(|parameter| parameter.id() == node.id())
    {
        return false;
    }
    if matches!(
        parent.kind(),
        "assignment_expression" | "augmented_assignment_expression"
    ) && parent
        .child_by_field_name("left")
        .is_some_and(|left| left.id() == node.id())
    {
        return false;
    }
    true
}

fn accessor_operations(node: Node<'_>) -> (bool, bool) {
    let mut parent = node.parent();
    for _ in 0..64 {
        let Some(wrapper) = parent else {
            return (false, false);
        };
        let inner = crate::ecmascript_receivers::unparen(wrapper);
        if inner.id() == wrapper.id() {
            break;
        }
        if inner.id() != node.id() {
            return (false, false);
        }
        parent = wrapper.parent();
    }
    let Some(parent) = parent else {
        return (false, false);
    };
    if crate::ecmascript_receivers::unparen(parent).id() != parent.id() {
        return (false, false);
    }
    let left = parent
        .child_by_field_name("left")
        .is_some_and(|left| crate::ecmascript_receivers::unparen(left).id() == node.id());
    if matches!(parent.kind(), "array_pattern" | "rest_pattern")
        || parent.kind() == "pair_pattern"
            && parent
                .child_by_field_name("value")
                .is_some_and(|value| crate::ecmascript_receivers::unparen(value).id() == node.id())
        || left
            && matches!(
                parent.kind(),
                "for_in_statement" | "assignment_pattern" | "object_assignment_pattern"
            )
        || parent.kind() == "unary_expression"
            && parent
                .child(0)
                .is_some_and(|token| token.kind() == "delete")
    {
        return (false, false);
    }
    if left && parent.kind() == "assignment_expression" {
        return (false, true);
    }
    if left && parent.kind() == "augmented_assignment_expression"
        || parent.kind() == "update_expression"
    {
        return (true, true);
    }
    (true, false)
}
fn simple_string<'a>(node: Node<'_>, source: &'a [u8]) -> Option<&'a str> {
    let value = text(node, source);
    if matches!(node.kind(), "string" | "template_string")
        && value.len() >= 2
        && !value.contains('\\')
        && !value.contains("${")
    {
        value.get(1..value.len() - 1)
    } else {
        None
    }
}
impl<'a, 'v> Index<'a, 'v> {
    fn node_id(&self, node: Node<'_>) -> Option<usize> {
        self.ids.get(&node.id()).copied()
    }
    fn proxy_operands(&self, proxy: Value) -> Option<(Value, Value)> {
        self.proxy_operands_except(proxy, None)
    }
    fn proxy_operands_except(&self, proxy: Value, except: Option<usize>) -> Option<(Value, Value)> {
        if proxy.kind != Kind::Proxy {
            return None;
        }
        let Root::Node(id) = proxy.root? else {
            return None;
        };
        // Unknown calls receiving the proxy may invoke traps and invalidate
        // their handler proof. A written proxy property is not its internal
        // target/handler slot, so keyed writes alone do not erase identity.
        if self
            .changes
            .all
            .get(&Root::Node(id))
            .is_some_and(|mutation| mutation.applies(except))
        {
            return None;
        }
        let args = self.arguments.get(&id)?;
        Some((self.argument(args, 0), self.argument(args, 1)))
    }
    fn value(&self, node: Node<'_>) -> Value {
        self.node_id(node)
            .and_then(|id| self.values.get(id))
            .copied()
            .unwrap_or(Value::UNKNOWN)
    }
    fn child_value(&self, node: Node<'_>, field: &str) -> Value {
        node.child_by_field_name(field)
            .map(|n| self.value(n))
            .unwrap_or(Value::UNKNOWN)
    }
    fn instance_constructor(&self, node: Node<'_>) -> bool {
        if node.kind() != "method_definition"
            || !node
                .parent()
                .is_some_and(|parent| parent.kind() == "class_body")
            || accessor_kind(node).is_some()
            || node
                .children(&mut node.walk())
                .any(|token| token.kind() == "static")
        {
            return false;
        }
        let Some(name) = node.child_by_field_name("name") else {
            return false;
        };
        match name.kind() {
            "property_identifier" => self
                .static_key(name)
                .is_some_and(|key| key.named("constructor")),
            "string" => {
                crate::ecmascript::module_string_value(text(name, self.source)).as_deref()
                    == Some("constructor")
            }
            _ => false,
        }
    }
    fn string_key(&self, node: Node<'_>) -> Option<Cow<'a, str>> {
        if let Some(value) = simple_string(node, self.source) {
            return Some(Cow::Borrowed(value));
        }
        if !matches!(node.kind(), "string" | "template_string")
            || node
                .named_children(&mut node.walk())
                .any(|child| child.kind() == "template_substitution")
        {
            return None;
        }
        crate::ecmascript::module_string_value(text(node, self.source)).map(Cow::Owned)
    }
    fn static_key(&self, node: Node<'_>) -> Option<Key<'a>> {
        match node.kind() {
            "property_identifier"
            | "identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern" => {
                identifier_name(text(node, self.source)).map(Key::Name)
            }
            "private_property_identifier" => {
                identifier_name(text(node, self.source)).map(Key::Private)
            }
            "string" | "template_string" => self.string_key(node).map(Key::Name),
            "number" => self.expression_key(node),
            "computed_property_name" => node.named_child(0).and_then(|n| self.expression_key(n)),
            _ => None,
        }
    }
    fn expression_key(&self, node: Node<'_>) -> Option<Key<'a>> {
        let node = crate::ecmascript_receivers::unparen(node);
        if let Some(s) = self.string_key(node) {
            return Some(Key::Name(s));
        }
        if node.kind() == "number" {
            let digits = text(node, self.source);
            // These decimal integers have identical source and Number-to-string
            // property keys. Other spellings/rounded numbers stay unproved.
            if digits.len() <= 16
                && (digits == "0" || !digits.starts_with('0'))
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && digits
                    .parse::<u64>()
                    .is_ok_and(|value| value <= 9_007_199_254_740_991)
            {
                return Some(Key::Name(Cow::Borrowed(digits)));
            }
        }
        let value = self.value(node);
        if value.kind == Kind::Instance(Proto::String)
            && let (Some(Root::Node(producer)), Some(at)) = (value.root, self.node_id(node))
            && let Some(key) = self.string_key(self.nodes[producer].node)
            && self.constant_value_ready(at, at)
        {
            return Some(Key::Name(key));
        }
        match value.kind {
            Kind::Symbol(symbol) => Some(Key::Symbol(symbol)),
            Kind::UniqueSymbol(symbol) => Some(Key::UniqueSymbol(symbol)),
            _ => None,
        }
    }
    fn member_key(&self, node: Node<'_>) -> Option<Key<'a>> {
        if let Some(property) = node.child_by_field_name("property") {
            self.static_key(property)
        } else {
            node.child_by_field_name("index")
                .and_then(|n| self.expression_key(n))
        }
    }
    fn identifier(&self, id: usize, ignore_changes: bool) -> Value {
        let record = &self.nodes[id];
        let node = record.node;
        let Some(name) = identifier_name(text(node, self.source)) else {
            return Value::UNKNOWN;
        };
        let name = name.as_ref();
        let binding = self.visibility.binding_at(name, node.start_byte());
        if record
            .dynamic_scope
            .is_some_and(|start| binding.is_none_or(|b| b.visibility.0 < start))
        {
            return Value::UNKNOWN;
        }
        if let Some(binding) = binding {
            if !ignore_changes
                && binding
                    .identifier
                    .is_some_and(|id| self.changed_bindings.contains(&id))
            {
                return Value::UNKNOWN;
            }
            if let Some(index) = binding.identifier.and_then(|id| self.initializers.get(&id)) {
                if record.function_owner == self.nodes[*index].function_owner
                    && node.start_byte() < self.nodes[*index].node.end_byte()
                {
                    return Value::UNKNOWN;
                }
                return self.values[*index];
            }
            if let Some(&(kind, index)) = self.functions.get(&binding.declaration) {
                return Value::node(Kind::Function(kind), index);
            }
            return Value::UNKNOWN;
        }
        let Some(global) = GLOBAL_CTORS
            .iter()
            .chain(GLOBAL_FUNCTIONS)
            .chain(GLOBAL_NUMBERS)
            .copied()
            .find(|g| *g == name)
            .or_else(|| {
                ["Math", "JSON", "Reflect", "Atomics", "globalThis"]
                    .into_iter()
                    .find(|g| *g == name)
            })
        else {
            return if name == "undefined"
                && (ignore_changes
                    || !self.changes.globals.contains("globalThis")
                        && !self.changes.blocks(
                            Some(Root::Global("globalThis")),
                            &Key::Name(Cow::Borrowed("undefined")),
                        ))
            {
                Value::node(Kind::Undefined, id)
            } else {
                Value::UNKNOWN
            };
        };
        if !ignore_changes && self.changes.globals.contains(global) {
            return Value::UNKNOWN;
        }
        Value::global(global)
    }
    fn lookup(&self, value: Value, key: &Key<'a>, ignore_changes: bool, at: usize) -> Value {
        self.lookup_with_absence(value, key, ignore_changes, at).0
    }
    fn lookup_with_absence(
        &self,
        value: Value,
        key: &Key<'a>,
        ignore_changes: bool,
        at: usize,
    ) -> (Value, bool) {
        let mut absent = false;
        let value = self.lookup_inner(value, key, ignore_changes, at, &mut absent);
        (value, absent)
    }
    fn lookup_inner(
        &self,
        mut value: Value,
        key: &Key<'a>,
        ignore_changes: bool,
        at: usize,
        absent: &mut bool,
    ) -> Value {
        for _ in 0..32 {
            // Returning a value exposes it only after evaluating that expression.
            // All other writes/escapes still participate in the shared mutation proof.
            let own_return = value
                .root
                .and_then(|root| self.changes.all.get(&root))
                .and_then(|mutation| {
                    let Mutation::Only(site) = mutation else {
                        return None;
                    };
                    let escaped = self.nodes.get(*site)?;
                    let use_site = self.nodes.get(at)?;
                    (escaped.node.kind() == "return_statement"
                        && escaped.function_owner.is_some()
                        && escaped.function_owner == use_site.function_owner
                        && escaped.node.named_child(0).is_some_and(|expression| {
                            expression.start_byte() <= use_site.node.start_byte()
                                && use_site.node.end_byte() <= expression.end_byte()
                        }))
                    .then_some(*site)
                });
            match self.property_except(value, key, at, ignore_changes, own_return) {
                PropertyLookup::Known(descriptor) => return self.descriptor_value(descriptor),
                PropertyLookup::Unknown => return Value::UNKNOWN,
                PropertyLookup::Fallback(next) => value = next,
            }
            match value.kind {
                Kind::Builtin(api) => {
                    let name = api.qualified_name();
                    if key.named("prototype") {
                        return prototype(name).map(Value::proto).unwrap_or(Value::UNKNOWN);
                    }
                    if name == "Symbol"
                        && let Key::Name(name) = key
                        && let Some(symbol) =
                            WELL_KNOWN.iter().copied().find(|s| *s == name.as_ref())
                    {
                        return Value {
                            kind: Kind::Symbol(symbol),
                            root: None,
                        };
                    }
                    if let Key::Symbol("species") = key
                        && (matches!(
                            name,
                            "Array"
                                | "RegExp"
                                | "Map"
                                | "Set"
                                | "ArrayBuffer"
                                | "SharedArrayBuffer"
                                | "Promise"
                                | "%TypedArray%"
                        ) || typed_constructor(name))
                    {
                        return value;
                    }
                    if key.named("name") {
                        return Value {
                            kind: Kind::Instance(Proto::String),
                            root: None,
                        };
                    }
                    if key.named("length") {
                        return Value {
                            kind: Kind::Instance(Proto::Number),
                            root: None,
                        };
                    }
                    if let Some(api) = Catalog::get().lookup(name, key) {
                        return Value::builtin(api);
                    }
                    if typed_constructor(name) {
                        value = Value::builtin(
                            match StandardCallable::from_qualified_name("%TypedArray%") {
                                Some(api) => api,
                                None => return Value::UNKNOWN,
                            },
                        );
                        continue;
                    }
                    if matches!(
                        name,
                        "EvalError"
                            | "RangeError"
                            | "ReferenceError"
                            | "SyntaxError"
                            | "TypeError"
                            | "URIError"
                            | "AggregateError"
                    ) {
                        value =
                            Value::builtin(match StandardCallable::from_qualified_name("Error") {
                                Some(api) => api,
                                None => return Value::UNKNOWN,
                            });
                        continue;
                    }
                    value = Value::proto(Proto::Function);
                }
                Kind::Namespace(owner) => {
                    if owner == "globalThis"
                        && let Key::Name(name) = key
                        && let Some(global) = GLOBAL_CTORS
                            .iter()
                            .chain(GLOBAL_FUNCTIONS)
                            .chain(GLOBAL_NUMBERS)
                            .copied()
                            .chain(["Math", "JSON", "Reflect", "Atomics", "globalThis"])
                            .find(|g| *g == name.as_ref())
                    {
                        if !ignore_changes && self.changes.globals.contains(global) {
                            return Value::UNKNOWN;
                        }
                        return Value::global(global);
                    }
                    return Catalog::get()
                        .lookup(owner, key)
                        .map(Value::builtin)
                        .unwrap_or(Value::UNKNOWN);
                }
                Kind::Function(kind) => {
                    if key.named("prototype") {
                        return match kind {
                            Function::Ordinary | Function::Class => Value {
                                kind: Kind::Instance(Proto::Object),
                                root: value.root.and_then(|r| {
                                    if let Root::Node(id) = r {
                                        Some(Root::FunctionPrototype(id))
                                    } else {
                                        None
                                    }
                                }),
                            },
                            Function::Generator => Value::proto(Proto::Generator),
                            Function::AsyncGenerator => Value::proto(Proto::AsyncGenerator),
                            _ => Value::UNKNOWN,
                        };
                    }
                    if key.named("name") {
                        return Value {
                            kind: Kind::Instance(Proto::String),
                            root: None,
                        };
                    }
                    if key.named("length") {
                        return Value {
                            kind: Kind::Instance(Proto::Number),
                            root: None,
                        };
                    }
                    value = Value::proto(match kind {
                        Function::Generator => Proto::GeneratorFunction,
                        Function::Async => Proto::AsyncFunction,
                        Function::AsyncGenerator => Proto::AsyncGeneratorFunction,
                        _ => Proto::Function,
                    });
                }
                Kind::Prototype(proto) => {
                    if key.named("constructor") {
                        if let Some(name) = proto.ctor() {
                            return StandardCallable::from_qualified_name(name)
                                .map(Value::builtin)
                                .unwrap_or(Value::UNKNOWN);
                        }
                        if matches!(proto, Proto::Generator | Proto::AsyncGenerator) {
                            return Value::proto(if proto == Proto::Generator {
                                Proto::GeneratorFunction
                            } else {
                                Proto::AsyncGeneratorFunction
                            });
                        }
                    }
                    if key.named("prototype") {
                        return match proto {
                            Proto::GeneratorFunction => Value::proto(Proto::Generator),
                            Proto::AsyncGeneratorFunction => Value::proto(Proto::AsyncGenerator),
                            _ => Value::UNKNOWN,
                        };
                    }
                    if !matches!(proto, Proto::TypedArray(Some(_)))
                        && !matches!(proto,Proto::Error(name) if name!="Error")
                        && let Some(api) = Catalog::get().lookup(proto.owner(), key)
                    {
                        return Value::builtin(api);
                    }
                    if let Some(parent) = proto.parent() {
                        value = Value::proto(parent)
                    } else {
                        *absent = true;
                        return Value::UNKNOWN;
                    }
                }
                Kind::Instance(proto) => value = Value::proto(proto),
                Kind::Object => value = Value::proto(Proto::Object),
                Kind::UniqueSymbol(_) => value = Value::proto(Proto::Symbol),
                Kind::Unsigned(_) => value = Value::proto(Proto::Number),
                _ => return Value::UNKNOWN,
            }
        }
        Value::UNKNOWN
    }
    fn slot_prototype(&self, owner: Value, source: usize) -> Value {
        let next = self.values[source];
        if matches!(owner.root, Some(Root::FunctionPrototype(class)) if source_function(self.nodes[class].node) == Some(Function::Class))
            && let Value {
                kind: Kind::Function(Function::Class),
                root: Some(Root::Node(base)),
            } = next
        {
            // Same ordinary prototype value as an actual Base.prototype read;
            // static constructor inheritance instead retains Base itself.
            return Value {
                kind: Kind::Instance(Proto::Object),
                root: Some(Root::FunctionPrototype(base)),
            };
        }
        next
    }
    fn get_prototype(&self, value: Value) -> Value {
        if let Some(root) = value.root
            && let Some(prototype) = self.slots.get(&root).and_then(|slots| slots.prototype)
        {
            return if self.changes.all.contains_key(&root) {
                Value::UNKNOWN
            } else {
                self.slot_prototype(value, prototype)
            };
        }
        if value.kind == Kind::Function(Function::Class)
            && let Some(Root::Node(id)) = value.root
        {
            let mut cursor = self.nodes[id].node.walk();
            if self.nodes[id]
                .node
                .named_children(&mut cursor)
                .any(|node| node.kind() == "class_heritage")
            {
                return Value::UNKNOWN;
            }
        }
        match value.kind {
            Kind::Builtin(api) => {
                let name = api.qualified_name();
                if typed_constructor(name) {
                    StandardCallable::from_qualified_name("%TypedArray%")
                        .map(Value::builtin)
                        .unwrap_or(Value::UNKNOWN)
                } else if matches!(
                    name,
                    "EvalError"
                        | "RangeError"
                        | "ReferenceError"
                        | "SyntaxError"
                        | "TypeError"
                        | "URIError"
                        | "AggregateError"
                ) {
                    StandardCallable::from_qualified_name("Error")
                        .map(Value::builtin)
                        .unwrap_or(Value::UNKNOWN)
                } else {
                    Value::proto(Proto::Function)
                }
            }
            Kind::Function(kind) => Value::proto(match kind {
                Function::Generator => Proto::GeneratorFunction,
                Function::Async => Proto::AsyncFunction,
                Function::AsyncGenerator => Proto::AsyncGeneratorFunction,
                _ => Proto::Function,
            }),
            Kind::Prototype(proto) => proto.parent().map(Value::proto).unwrap_or(Value {
                kind: Kind::Null,
                root: None,
            }),
            Kind::Instance(proto) => Value::proto(proto),
            Kind::UniqueSymbol(_) => Value::proto(Proto::Symbol),
            Kind::Unsigned(_) => Value::proto(Proto::Number),
            Kind::Object | Kind::Namespace(_) => Value::proto(Proto::Object),
            _ => Value::UNKNOWN,
        }
    }
    fn argument(&self, args: &[usize], index: usize) -> Value {
        args.get(index).map(|i| self.values[*i]).unwrap_or(Value {
            kind: Kind::Undefined,
            root: None,
        })
    }
    fn result(
        &self,
        api: StandardCallable,
        receiver: Value,
        args: &[usize],
        site: ResultSite,
    ) -> Value {
        let ResultSite {
            id,
            construct,
            depth,
            ignore,
        } = site;
        if depth > 32 {
            return Value::UNKNOWN;
        }
        let name = api.qualified_name();
        let instance = |proto| Value::node(Kind::Instance(proto), id);
        if name == "Object.getPrototypeOf" || name == "Reflect.getPrototypeOf" {
            return self.get_prototype(self.argument(args, 0));
        }
        if name == "Object.create" {
            if args.len() > 1 {
                return Value::UNKNOWN;
            }
            return match self.argument(args, 0).kind {
                Kind::Prototype(proto) => instance(proto),
                Kind::Object | Kind::Function(_) => instance(Proto::Object),
                _ => Value::UNKNOWN,
            };
        }
        if matches!(name, "Function.prototype.call" | "Function.prototype.apply") {
            if let Kind::Builtin(underlying) = receiver.kind {
                let this = self.argument(args, 0);
                if name == "Function.prototype.call" {
                    return self.result(
                        underlying,
                        this,
                        args.get(1..).unwrap_or(&[]),
                        ResultSite {
                            id,
                            construct: false,
                            depth: depth + 1,
                            ignore,
                        },
                    );
                }
                if let Some(array) = args.get(1).and_then(|i| self.array_items.get(i)) {
                    return self.result(
                        underlying,
                        this,
                        array,
                        ResultSite {
                            id,
                            construct: false,
                            depth: depth + 1,
                            ignore,
                        },
                    );
                }
            }
            return Value::UNKNOWN;
        }
        if name == "Function.prototype.bind" {
            return match receiver.kind {
                Kind::Function(kind) => Value::node(
                    Kind::Function(match kind {
                        Function::Ordinary => Function::Arrow,
                        other => other,
                    }),
                    id,
                ),
                Kind::Builtin(_) => Value::node(Kind::Function(Function::Arrow), id),
                _ => Value::UNKNOWN,
            };
        }
        if name == "Reflect.apply" {
            if let Kind::Builtin(target) = self.argument(args, 0).kind
                && let Some(array) = args.get(2).and_then(|i| self.array_items.get(i))
            {
                return self.result(
                    target,
                    self.argument(args, 1),
                    array,
                    ResultSite {
                        id,
                        construct: false,
                        depth: depth + 1,
                        ignore,
                    },
                );
            }
            return Value::UNKNOWN;
        }
        if name == "Reflect.construct" {
            if let Kind::Builtin(target) = self.argument(args, 0).kind
                && (args.len() < 3 || self.argument(args, 2).kind == Kind::Builtin(target))
                && let Some(array) = args.get(1).and_then(|i| self.array_items.get(i))
            {
                return self.result(
                    target,
                    Value::UNKNOWN,
                    array,
                    ResultSite {
                        id,
                        construct: true,
                        depth: depth + 1,
                        ignore,
                    },
                );
            }
            return Value::UNKNOWN;
        }
        if !name.contains('.') && !name.contains('[') {
            if construct && !constructor(name) {
                return Value::UNKNOWN;
            }
            if name == "Symbol" && !construct {
                let call = self.nodes[id].node;
                if self.nodes[id].function_owner.is_none()
                    && !self.nodes[id].in_class
                    && let Some(declaration) = call
                        .parent()
                        .filter(|node| node.kind() == "variable_declarator")
                    && declaration
                        .child_by_field_name("value")
                        .is_some_and(|value| value.id() == call.id())
                    && declaration
                        .child_by_field_name("name")
                        .is_some_and(|name| name.kind() == "identifier")
                    && let Some(statement) = declaration.parent()
                    && statement
                        .child_by_field_name("kind")
                        .is_some_and(|kind| kind.kind() == "const")
                    && statement
                        .parent()
                        .is_some_and(|parent| parent.kind() == "program")
                {
                    return Value {
                        kind: Kind::UniqueSymbol(id),
                        root: None,
                    };
                }
                return instance(Proto::Symbol);
            }
            if name == "Object" {
                let value = self.argument(args, 0);
                return match value.kind {
                    Kind::UniqueSymbol(_) => instance(Proto::Symbol),
                    Kind::Unsigned(_) => instance(Proto::Number),
                    Kind::Null | Kind::Undefined => instance(Proto::Object),
                    Kind::Unknown => Value::UNKNOWN,
                    _ => value,
                };
            }
            if name == "Date" && !construct {
                return instance(Proto::String);
            }
            if let Some(kind) = match name {
                "Function" => Some(Function::Ordinary),
                "GeneratorFunction" => Some(Function::Generator),
                "AsyncFunction" => Some(Function::Async),
                "AsyncGeneratorFunction" => Some(Function::AsyncGenerator),
                _ => None,
            } {
                return Value::node(Kind::Function(kind), id);
            }
            if name == "Proxy" {
                // Proxy() cannot be called. Retain only a proved noncallable
                // object target and object handler; operands already belong to
                // this source index, so no second proxy heap/index is needed.
                let target = self.argument(args, 0);
                let handler = self.argument(args, 1);
                return if construct
                    && args
                        .iter()
                        .take(2)
                        .all(|&argument| self.nodes[argument].node.kind() != "spread_element")
                    && !matches!(
                        target.kind,
                        Kind::Function(_) | Kind::Builtin(_) | Kind::Proxy
                    )
                    && handler.kind != Kind::Proxy
                    && self.coercion_value_return(target) == CoercionReturn::Object
                    && self.coercion_value_return(handler) == CoercionReturn::Object
                {
                    Value::node(Kind::Proxy, id)
                } else {
                    Value::UNKNOWN
                };
            }
            if matches!(name, "%TypedArray%" | "Iterator") {
                return Value::UNKNOWN;
            }
            if let Some(proto) = prototype(name) {
                return instance(proto);
            }
            return match name {
                "isFinite" | "isNaN" => instance(Proto::Boolean),
                "parseFloat" | "parseInt" => instance(Proto::Number),
                "decodeURI" | "decodeURIComponent" | "encodeURI" | "encodeURIComponent"
                | "escape" | "unescape" => instance(Proto::String),
                _ => Value::UNKNOWN,
            };
        }
        if name == "Iterator.from" {
            let input = self.argument(args, 0);
            return match input.kind {
                Kind::Instance(Proto::Array) => instance(Proto::ArrayIterator),
                Kind::Instance(Proto::String) => instance(Proto::StringIterator),
                Kind::Instance(proto) if iterator_proto(proto) => input,
                Kind::Object => {
                    if let Some(Root::Node(root)) = input.root
                        && self.slots.get(&Root::Node(root)).is_some_and(|slots| {
                            !slots.opaque
                                && !slots.known.contains_key(&Key::Symbol("iterator"))
                                && slots.known.keys().any(|k| k.named("next"))
                        })
                    {
                        instance(Proto::IteratorWrapper)
                    } else {
                        Value::UNKNOWN
                    }
                }
                _ => Value::UNKNOWN,
            };
        }
        if name.starts_with("Iterator.prototype.")
            && matches!(
                name.rsplit('.').next(),
                Some("map" | "filter" | "drop" | "take" | "flatMap")
            )
        {
            return instance(Proto::IteratorHelper);
        }
        if matches!(
            name,
            "Iterator.prototype[Symbol.iterator]"
                | "%AsyncIteratorPrototype%[Symbol.asyncIterator]"
        ) {
            return receiver;
        }
        if matches!(
            name,
            "Array.prototype.values"
                | "Array.prototype.entries"
                | "Array.prototype.keys"
                | "Array.prototype[Symbol.iterator]"
                | "%TypedArray%.prototype.values"
                | "%TypedArray%.prototype.entries"
                | "%TypedArray%.prototype.keys"
                | "%TypedArray%.prototype[Symbol.iterator]"
        ) {
            return instance(Proto::ArrayIterator);
        }
        if name == "String.prototype[Symbol.iterator]" {
            return instance(Proto::StringIterator);
        }
        if name == "RegExp.prototype[Symbol.matchAll]" {
            return instance(Proto::RegExpIterator);
        }
        if name == "String.prototype.matchAll" {
            let argument = self.argument(args, 0);
            if !ignore
                && (self.changes.blocks(argument.root, &Key::Symbol("matchAll"))
                    || matches!(argument.kind, Kind::Instance(Proto::RegExp))
                        && self.changes.blocks(
                            Some(Root::Prototype(Proto::RegExp)),
                            &Key::Symbol("matchAll"),
                        ))
            {
                return Value::UNKNOWN;
            }
            if matches!(
                self.argument(args, 0).kind,
                Kind::Instance(Proto::RegExp)
                    | Kind::Instance(Proto::String)
                    | Kind::Null
                    | Kind::Undefined
            ) {
                return instance(Proto::RegExpIterator);
            }
            return Value::UNKNOWN;
        }
        if matches!(
            name,
            "Map.prototype.entries"
                | "Map.prototype.keys"
                | "Map.prototype.values"
                | "Map.prototype[Symbol.iterator]"
        ) {
            return instance(Proto::MapIterator);
        }
        if matches!(
            name,
            "Set.prototype.entries"
                | "Set.prototype.keys"
                | "Set.prototype.values"
                | "Set.prototype[Symbol.iterator]"
        ) {
            return instance(Proto::SetIterator);
        }
        if matches!(name, "Array.from" | "Array.of") {
            return if matches!(receiver.kind,Kind::Builtin(a) if a.qualified_name()=="Array")
                || matches!(receiver.kind, Kind::Null | Kind::Undefined)
            {
                instance(Proto::Array)
            } else {
                Value::UNKNOWN
            };
        }
        if name == "Array.fromAsync" {
            return instance(Proto::Promise);
        }
        if name.starts_with("Promise.") {
            if name == "Promise.withResolvers" {
                return Value::UNKNOWN;
            }
            if name.starts_with("Promise.prototype.") {
                if !matches!(receiver.kind, Kind::Instance(Proto::Promise)) {
                    return Value::UNKNOWN;
                }
                if !ignore
                    && (self
                        .changes
                        .blocks(receiver.root, &Key::Name(Cow::Borrowed("constructor")))
                        || self.changes.blocks(
                            Some(Root::Prototype(Proto::Promise)),
                            &Key::Name(Cow::Borrowed("constructor")),
                        )
                        || self
                            .changes
                            .blocks(Some(Root::Global("Promise")), &Key::Symbol("species")))
                {
                    return Value::UNKNOWN;
                }
                if matches!(
                    name,
                    "Promise.prototype.catch" | "Promise.prototype.finally"
                ) && !matches!(self.lookup(receiver, &Key::Name(Cow::Borrowed("then")), ignore, id).kind,
                        Kind::Builtin(api) if api.qualified_name() == "Promise.prototype.then")
                {
                    return Value::UNKNOWN;
                }
            } else {
                if !matches!(receiver.kind, Kind::Builtin(api) if api.qualified_name() == "Promise")
                {
                    return Value::UNKNOWN;
                }
                if name == "Promise.resolve" {
                    let argument = self.argument(args, 0);
                    if matches!(argument.kind, Kind::Unknown) {
                        return Value::UNKNOWN;
                    }
                    if matches!(argument.kind, Kind::Instance(Proto::Promise)) {
                        if !ignore
                            && (self
                                .changes
                                .blocks(argument.root, &Key::Name(Cow::Borrowed("constructor")))
                                || self.changes.blocks(
                                    Some(Root::Prototype(Proto::Promise)),
                                    &Key::Name(Cow::Borrowed("constructor")),
                                ))
                        {
                            return Value::UNKNOWN;
                        }
                        return argument;
                    }
                }
            }
            return instance(Proto::Promise);
        }
        if matches!(
            name,
            "Object.keys"
                | "Object.values"
                | "Object.entries"
                | "Object.getOwnPropertyNames"
                | "Object.getOwnPropertySymbols"
                | "Reflect.ownKeys"
                | "Iterator.prototype.toArray"
        ) {
            return instance(Proto::Array);
        }
        if name.starts_with("Array.prototype.")
            && matches!(
                name.rsplit('.').next(),
                Some(
                    "map"
                        | "filter"
                        | "flat"
                        | "flatMap"
                        | "slice"
                        | "splice"
                        | "concat"
                        | "toReversed"
                        | "toSorted"
                        | "toSpliced"
                        | "with"
                )
            )
        {
            let species = matches!(
                name.rsplit('.').next(),
                Some("map" | "filter" | "flat" | "flatMap" | "slice" | "splice" | "concat")
            );
            if !ignore
                && species
                && (self.changes.blocks(
                    Some(Root::Prototype(Proto::Array)),
                    &Key::Name(Cow::Borrowed("constructor")),
                ) || self
                    .changes
                    .blocks(receiver.root, &Key::Name(Cow::Borrowed("constructor")))
                    || self
                        .changes
                        .blocks(Some(Root::Global("Array")), &Key::Symbol("species")))
            {
                return Value::UNKNOWN;
            }
            return instance(Proto::Array);
        }
        if matches!(name, "%TypedArray%.from" | "%TypedArray%.of")
            || name.starts_with("%TypedArray%.prototype.")
                && matches!(
                    name.rsplit('.').next(),
                    Some(
                        "map"
                            | "filter"
                            | "slice"
                            | "subarray"
                            | "toReversed"
                            | "toSorted"
                            | "with"
                    )
                )
        {
            return instance(Proto::TypedArray(None));
        }
        if matches!(
            name,
            "ArrayBuffer.prototype.slice"
                | "ArrayBuffer.prototype.transfer"
                | "ArrayBuffer.prototype.transferToFixedLength"
        ) {
            return instance(Proto::ArrayBuffer);
        }
        if name == "SharedArrayBuffer.prototype.slice" {
            return instance(Proto::SharedArrayBuffer);
        }
        if name == "Map.groupBy" {
            return instance(Proto::Map);
        }
        if name.starts_with("Set.prototype.")
            && matches!(
                name.rsplit('.').next(),
                Some("union" | "intersection" | "difference" | "symmetricDifference")
            )
        {
            return instance(Proto::Set);
        }
        if matches!(
            name,
            "Map.prototype.set"
                | "Set.prototype.add"
                | "WeakMap.prototype.set"
                | "WeakSet.prototype.add"
                | "Array.prototype.copyWithin"
                | "Array.prototype.fill"
                | "Array.prototype.reverse"
                | "Array.prototype.sort"
                | "%TypedArray%.prototype.copyWithin"
                | "%TypedArray%.prototype.fill"
                | "%TypedArray%.prototype.reverse"
                | "%TypedArray%.prototype.sort"
                | "Object.prototype.valueOf"
        ) {
            return receiver;
        }
        if name.starts_with("Math.") || matches!(name, "Number.parseFloat" | "Number.parseInt") {
            return instance(Proto::Number);
        }
        if name.starts_with("String.") && !name.starts_with("String.prototype.")
            || matches!(
                name,
                "Object.prototype.toString"
                    | "Function.prototype.toString"
                    | "Number.prototype.toString"
                    | "Number.prototype.toExponential"
                    | "Number.prototype.toFixed"
                    | "Number.prototype.toPrecision"
                    | "BigInt.prototype.toString"
                    | "Boolean.prototype.toString"
                    | "Symbol.prototype.toString"
                    | "String.prototype.toString"
                    | "Date.prototype.toString"
                    | "Date.prototype.toISOString"
                    | "Date.prototype.toUTCString"
                    | "RegExp.prototype.toString"
            )
        {
            return instance(Proto::String);
        }
        Value::UNKNOWN
    }
    fn evaluate(&self, id: usize, ignore: bool) -> Value {
        let node = self.nodes[id].node;
        let kind = node.kind();
        if let Some(kind) = source_function(node) {
            return Value::node(Kind::Function(kind), id);
        }
        match kind {
            "identifier" | "undefined" | "shorthand_property_identifier" => {
                self.identifier(id, ignore)
            }
            "array" => Value::node(Kind::Instance(Proto::Array), id),
            "object" => Value::node(Kind::Object, id),
            "string" | "template_string" => Value::node(Kind::Instance(Proto::String), id),
            "regex" => Value::node(Kind::Instance(Proto::RegExp), id),
            "number" => Value::node(
                Kind::Instance(if text(node, self.source).ends_with('n') {
                    Proto::BigInt
                } else {
                    Proto::Number
                }),
                id,
            ),
            "true" | "false" => Value::node(Kind::Instance(Proto::Boolean), id),
            "null" => Value::node(Kind::Null, id),
            "unary_expression"
                if node
                    .child_by_field_name("operator")
                    .is_some_and(|operator| operator.kind() == "void") =>
            {
                Value::node(Kind::Undefined, id)
            }
            "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression"
            | "non_null_expression"
            | "type_assertion"
            | "instantiation_expression" => crate::ecmascript::runtime_wrapper_operand(node)
                .map(|n| self.value(n))
                .unwrap_or(Value::UNKNOWN),
            "member_expression" | "subscript_expression" => {
                let Some(key) = self.member_key(node) else {
                    return Value::UNKNOWN;
                };
                self.lookup(self.child_value(node, "object"), &key, ignore, id)
            }
            "new_expression" | "call_expression" => {
                let construction = kind == "new_expression";
                let callee = self.child_value(
                    node,
                    if construction {
                        "constructor"
                    } else {
                        "function"
                    },
                );
                let args = self.arguments.get(&id).map(Vec::as_slice).unwrap_or(&[]);
                match callee.kind {
                    Kind::Builtin(api) => {
                        let receiver = node
                            .child_by_field_name(if construction {
                                "constructor"
                            } else {
                                "function"
                            })
                            .and_then(|n| n.child_by_field_name("object"))
                            .map(|n| self.value(n))
                            .unwrap_or(Value {
                                kind: Kind::Undefined,
                                root: None,
                            });
                        self.result(
                            api,
                            receiver,
                            args,
                            ResultSite {
                                id,
                                construct: construction,
                                depth: 0,
                                ignore,
                            },
                        )
                    }
                    Kind::Function(kind) if !construction => {
                        if !ignore
                            && callee.root.is_some_and(|root| {
                                if let Root::Node(index) = root {
                                    self.changes
                                        .all
                                        .contains_key(&Root::FunctionPrototype(index))
                                        || self
                                            .changes
                                            .keys
                                            .contains_key(&Root::FunctionPrototype(index))
                                } else {
                                    false
                                }
                            })
                        {
                            return Value::UNKNOWN;
                        }
                        match kind {
                            Function::Generator => {
                                Value::node(Kind::Instance(Proto::Generator), id)
                            }
                            Function::Async => Value::node(Kind::Instance(Proto::Promise), id),
                            Function::AsyncGenerator => {
                                Value::node(Kind::Instance(Proto::AsyncGenerator), id)
                            }
                            Function::Ordinary | Function::Arrow => {
                                self.constant_callable_return(id)
                            }
                            _ => Value::UNKNOWN,
                        }
                    }
                    _ if construction => Value::node(Kind::Unknown, id),
                    _ => Value::UNKNOWN,
                }
            }
            _ => Value::UNKNOWN,
        }
    }
    fn call_entry_abrupt(&self, at: usize) -> bool {
        let call = self.nodes[at].node;
        let callee = call.child_by_field_name(if call.kind() == "new_expression" {
            "constructor"
        } else {
            "function"
        });
        if callee.is_some_and(|callee| self.construction_operand(callee, at).is_err()) {
            return true;
        }
        self.arguments.get(&at).is_some_and(|arguments| {
            arguments.iter().any(|&id| {
                let node = self.nodes[id].node;
                let operand = if node.kind() == "spread_element" {
                    node.named_children(&mut node.walk())
                        .find(|child| child.kind() != "comment")
                } else {
                    Some(node)
                };
                operand.is_some_and(|operand| self.construction_operand(operand, at).is_err())
            })
        })
    }
    fn source_return_operand(&self, at: usize) -> Option<(usize, usize)> {
        let call = self.nodes[at].node;
        if call.kind() != "call_expression" {
            return None;
        }
        let callee = self.child_value(call, "function");
        let Kind::Function(kind @ (Function::Ordinary | Function::Arrow)) = callee.kind else {
            return None;
        };
        let Root::Node(function) = callee.root? else {
            return None;
        };
        // A bind call or deferred result root is not an actual source body.
        if source_function(self.nodes[function].node) != Some(kind) {
            return None;
        }
        let &GetterReturn::Value(returned) = self.getter_returns.get(&function)? else {
            return None;
        };
        simple_return_value(self.nodes[returned].node).then_some((function, returned))
    }
    fn constant_callable_return(&self, at: usize) -> Value {
        let Some((function, returned)) = self.source_return_operand(at) else {
            return Value::UNKNOWN;
        };
        let call = self.nodes[at].node;
        let Some(callee) = call
            .child_by_field_name("function")
            .and_then(|callee| self.node_id(callee))
        else {
            return Value::UNKNOWN;
        };
        let direct = crate::ecmascript_receivers::unparen(self.nodes[callee].node)
            == self.nodes[function].node;
        if (!direct && !self.constant_value_ready(callee, at))
            || self.call_entry_abrupt(at)
            || !self.constant_return_ready(returned, self.nodes[function].node.start_byte(), at)
        {
            return Value::UNKNOWN;
        }
        let value = self.values[returned];
        match (value.kind, value.root) {
            (Kind::Function(kind), Some(Root::Node(source)))
                if kind != Function::Class
                    && source_function(self.nodes[source].node) == Some(kind)
                    && self.nodes[source].execution_owner
                        != Some(self.nodes[function].node.start_byte()) =>
            {
                // A definition root identifies a stable preexisting callable,
                // not a fresh function object created by this factory entry.
                value
            }
            _ => Value::UNKNOWN,
        }
    }
    fn solve(&mut self, ignore: bool) -> bool {
        // Forwarded roots are not a finite-height monotone lattice. Bound each
        // node's revisions so cyclic aliases/slots cannot keep the worklist alive.
        // Exhaustion abandons this file's entire intrinsic proof, never exposes
        // a partial fixed point, and leaves ordinary source extraction intact.
        const MAX_REVISIONS: u8 = 64;
        let mut revisions = vec![0u8; self.nodes.len()];
        self.values.fill(Value::UNKNOWN);
        let mut queue: VecDeque<_> = (0..self.nodes.len()).rev().collect();
        let mut queued = vec![true; self.nodes.len()];
        while let Some(id) = queue.pop_front() {
            queued[id] = false;
            // A return producer can change without changing its function's
            // callable identity. Notify this actual invocation directly.
            if let Some((_, returned)) = self.source_return_operand(id)
                && self.return_dependencies.insert((returned, id))
            {
                self.dependents[returned].push(id);
            }
            let value = self.evaluate(id, ignore);
            if self.values[id] == value {
                continue;
            }
            if revisions[id] == MAX_REVISIONS {
                self.values.fill(Value::UNKNOWN);
                return false;
            }
            revisions[id] += 1;
            self.values[id] = value;
            for &next in &self.dependents[id] {
                if !queued[next] {
                    queued[next] = true;
                    queue.push_back(next);
                }
            }
        }
        true
    }
    fn store_descriptor(
        &self,
        slots: &mut Slots<'a>,
        key: Key<'a>,
        node: Node<'_>,
        value: usize,
        enumerable: Option<bool>,
    ) {
        if let Some(kind) = accessor_kind(node) {
            let (mut get, mut set) = match slots.known.get(&key) {
                Some(Descriptor::Accessor { get, set, .. }) => (*get, *set),
                _ => (None, None),
            };
            match kind {
                AccessorKind::Get => get = Some(value),
                AccessorKind::Set => set = Some(value),
            }
            slots.known.insert(
                key,
                Descriptor::Accessor {
                    get,
                    set,
                    yield_known: true,
                    enumerable,
                },
            );
        } else {
            slots.known.insert(key, Descriptor::Data(value, enumerable));
        }
    }
    fn build_slots(&mut self) {
        self.slots.clear();
        for (id, record) in self.nodes.iter().enumerate() {
            if let Some(items) = self.array_items.get(&id) {
                let mut slots = Slots::default();
                slots.known.insert(
                    Key::Name(Cow::Borrowed("length")),
                    Descriptor::Unsigned(items.len() as u64, Some(false)),
                );
                for (position, &item) in items.iter().enumerate() {
                    slots.known.insert(
                        Key::Name(Cow::Owned(position.to_string())),
                        Descriptor::Data(item, Some(true)),
                    );
                }
                self.slots.insert(Root::Node(id), slots);
                continue;
            }
            if record.node.kind() == "call_expression"
                && matches!(self.child_value(record.node, "function").kind, Kind::Builtin(api) if api.qualified_name() == "Object.create")
                && let Some(arguments) = self.arguments.get(&id)
                && let [prototype] = arguments.as_slice()
                && matches!(
                    self.values[*prototype].kind,
                    Kind::Object | Kind::Function(_) | Kind::Prototype(_)
                )
            {
                self.slots.insert(
                    Root::Node(id),
                    Slots {
                        prototype: Some(*prototype),
                        ..Slots::default()
                    },
                );
                continue;
            }
            if record.node.kind() != "object" {
                continue;
            }
            let mut slots = Slots::default();
            let mut cursor = record.node.walk();
            for child in record.node.named_children(&mut cursor) {
                if child.kind() == "comment" {
                    continue;
                }
                if child.kind() == "spread_element" {
                    slots.known.clear();
                    slots.opaque = true;
                    continue;
                }
                let shorthand = child.kind() == "shorthand_property_identifier";
                let key_node = child
                    .child_by_field_name("key")
                    .or_else(|| child.child_by_field_name("name"))
                    .or_else(|| shorthand.then_some(child));
                let value = child.child_by_field_name("value").or_else(|| {
                    (child.kind() == "method_definition" || shorthand).then_some(child)
                });
                if let (Some(key_node), Some(value)) = (key_node, value) {
                    if let Some(key) = self.static_key(key_node) {
                        if key.named("__proto__")
                            && key_node.kind() != "computed_property_name"
                            && child.kind() == "pair"
                        {
                            slots.prototype = self.node_id(value);
                        } else if let Some(index) = self.node_id(value) {
                            self.store_descriptor(&mut slots, key, child, index, Some(true));
                        }
                    } else {
                        slots.known.clear();
                        slots.opaque = true;
                    }
                } else {
                    slots.known.clear();
                    slots.opaque = true;
                }
            }
            self.slots.insert(Root::Node(id), slots);
        }
        for (id, record) in self.nodes.iter().enumerate() {
            if !matches!(
                record.node.kind(),
                "class" | "class_declaration" | "abstract_class_declaration"
            ) {
                continue;
            }
            let mut static_slots = Slots::default();
            let mut prototype_slots = Slots::default();
            let mut own_fields = Slots::default();
            prototype_slots.known.insert(
                Key::Name(Cow::Borrowed("constructor")),
                Descriptor::Data(id, Some(false)),
            );
            let mut cursor = record.node.walk();
            if let Some(heritage) = record
                .node
                .named_children(&mut cursor)
                .find(|node| node.kind() == "class_heritage")
            {
                let mut cursor = heritage.walk();
                let base = heritage
                    .named_children(&mut cursor)
                    .find(|node| node.kind() != "implements_clause")
                    .and_then(|base| {
                        if base.kind() == "extends_clause" {
                            base.child_by_field_name("value")
                                .or_else(|| base.named_child(0))
                        } else {
                            Some(base)
                        }
                    })
                    .and_then(|base| self.node_id(base));
                if let Some(base) = base.filter(|&base| {
                    matches!(
                        self.values[base],
                        Value {
                            kind: Kind::Function(Function::Class),
                            root: Some(Root::Node(_))
                        }
                    )
                }) {
                    // One source hierarchy for static/prototype descriptors and
                    // receiver eligibility. The link is an existing expression,
                    // never a fabricated Base.prototype source node.
                    static_slots.prototype = Some(base);
                    prototype_slots.prototype = Some(base);
                } else {
                    static_slots.opaque = true;
                    prototype_slots.opaque = true;
                }
            }
            if let Some(body) = record.node.child_by_field_name("body") {
                let mut cursor = body.walk();
                for member in body.named_children(&mut cursor) {
                    if !matches!(
                        member.kind(),
                        "method_definition" | "field_definition" | "public_field_definition"
                    ) {
                        continue;
                    }
                    let mut header = member.walk();
                    let static_ = member
                        .children(&mut header)
                        .any(|token| token.kind() == "static");
                    let slots = if static_ {
                        &mut static_slots
                    } else if member.kind() == "method_definition" {
                        &mut prototype_slots
                    } else {
                        &mut own_fields
                    };
                    if self.instance_constructor(member) {
                        continue;
                    }
                    let key = member
                        .child_by_field_name("name")
                        .or_else(|| member.child_by_field_name("property"));
                    let Some(key) = key.and_then(|key| self.static_key(key)) else {
                        slots.opaque = true;
                        slots.known.clear();
                        continue;
                    };
                    if member.kind() == "method_definition" {
                        if let Some(value) = self.node_id(member) {
                            self.store_descriptor(slots, key, member, value, Some(false));
                        }
                    } else if let Some(value) = member
                        .child_by_field_name("value")
                        .and_then(|value| self.node_id(value))
                    {
                        slots.known.insert(key, Descriptor::Data(value, Some(true)));
                    } else {
                        slots.known.insert(key, Descriptor::Unknown);
                    }
                }
            }
            self.slots.insert(Root::Node(id), static_slots);
            self.slots
                .insert(Root::FunctionPrototype(id), prototype_slots);
            self.slots.insert(Root::InstanceFields(id), own_fields);
        }
    }
    fn add_slot_dependencies(&mut self) {
        for id in 0..self.nodes.len() {
            let node = self.nodes[id].node;
            if !matches!(node.kind(), "member_expression" | "subscript_expression") {
                continue;
            }
            let Some(key) = self.member_key(node) else {
                continue;
            };
            let mut value = self.child_value(node, "object");
            for _ in 0..32 {
                if let Some(root) = value.root
                    && let Some(slots) = self.slots.get(&root)
                {
                    if let Some(descriptor) = slots.known.get(&key) {
                        let source = match descriptor {
                            Descriptor::Data(source, _) => Some(*source),
                            Descriptor::Accessor {
                                get: Some(getter), ..
                            } => match self.getter_returns.get(getter) {
                                Some(GetterReturn::Value(source)) => Some(*source),
                                _ => None,
                            },
                            _ => None,
                        };
                        if let Some(source) = source {
                            self.dependents[source].push(id);
                        }
                        break;
                    }
                    if let Some(source) = slots.prototype {
                        self.dependents[source].push(id);
                        value = self.values[source];
                        continue;
                    }
                }
                break;
            }
        }
    }
}
fn iterator_proto(proto: Proto) -> bool {
    matches!(
        proto,
        Proto::Iterator
            | Proto::ArrayIterator
            | Proto::StringIterator
            | Proto::MapIterator
            | Proto::SetIterator
            | Proto::RegExpIterator
            | Proto::IteratorHelper
            | Proto::IteratorWrapper
            | Proto::Generator
    )
}
impl<'a, 'v> Index<'a, 'v> {
    fn collect_changes(&mut self) {
        let mut array_call_taints = Vec::new();
        let mut aliases: HashMap<Span, Vec<Span>> = HashMap::new();
        let mut producers: HashMap<Span, Vec<usize>> = self
            .initializers
            .iter()
            .map(|(&s, &i)| (s, vec![i]))
            .collect();
        for (&binding, &initializer) in &self.initializers {
            let node = self.nodes[initializer].node;
            if matches!(node.kind(), "identifier" | "undefined")
                && let Some(other) = self
                    .visibility
                    .binding_at(text(node, self.source), node.start_byte())
                    .and_then(|b| b.identifier)
            {
                aliases.entry(binding).or_default().push(other);
                aliases.entry(other).or_default().push(binding);
            }
        }
        for record in &self.nodes {
            let node = record.node;
            let write = match node.kind() {
                "assignment_expression" | "augmented_assignment_expression" => {
                    node.child_by_field_name("left")
                }
                "update_expression" => node.child_by_field_name("argument"),
                "unary_expression" if node.child(0).is_some_and(|n| n.kind() == "delete") => {
                    node.child_by_field_name("argument")
                }
                _ => None,
            };
            if let Some(write) = write
                && matches!(write.kind(), "identifier" | "undefined")
            {
                if let Some(binding) = self
                    .visibility
                    .binding_at(text(write, self.source), write.start_byte())
                    .and_then(|b| b.identifier)
                {
                    self.changed_bindings.insert(binding);
                    if let Some(value) = node
                        .child_by_field_name("right")
                        .and_then(|n| self.node_id(n))
                    {
                        producers.entry(binding).or_default().push(value);
                        let rhs = self.nodes[value].node;
                        if matches!(rhs.kind(), "identifier" | "undefined")
                            && let Some(other) = self
                                .visibility
                                .binding_at(text(rhs, self.source), rhs.start_byte())
                                .and_then(|b| b.identifier)
                        {
                            aliases.entry(binding).or_default().push(other);
                            aliases.entry(other).or_default().push(binding);
                        }
                    }
                } else if let Some(name) =
                    identifier_name(text(write, self.source)).and_then(|actual| {
                        GLOBAL_CTORS
                            .iter()
                            .chain(GLOBAL_FUNCTIONS)
                            .chain(GLOBAL_NUMBERS)
                            .copied()
                            .chain(["Math", "Reflect", "JSON", "Atomics", "globalThis"])
                            .find(|name| *name == actual.as_ref())
                    })
                {
                    self.changes.globals.insert(name);
                }
            }
        }
        let mut groups: HashMap<Span, Vec<Root>> = HashMap::new();
        let mut seen = HashSet::new();
        for &start in producers.keys() {
            if seen.contains(&start) {
                continue;
            }
            let mut pending = vec![start];
            let mut members = Vec::new();
            let mut roots = HashSet::new();
            while let Some(binding) = pending.pop() {
                if !seen.insert(binding) {
                    continue;
                }
                members.push(binding);
                for &value in producers.get(&binding).into_iter().flatten() {
                    if let Some(root) = self.values[value].root {
                        roots.insert(root);
                    }
                }
                for &other in aliases.get(&binding).into_iter().flatten() {
                    pending.push(other);
                }
            }
            let roots: Vec<_> = roots.into_iter().collect();
            for member in members {
                groups.insert(member, roots.clone());
            }
        }
        for record in &self.nodes {
            let node = record.node;
            let mutation_site = self.node_id(node);
            let write = match node.kind() {
                "assignment_expression" | "augmented_assignment_expression" => {
                    node.child_by_field_name("left")
                }
                "update_expression" => node.child_by_field_name("argument"),
                "unary_expression" if node.child(0).is_some_and(|n| n.kind() == "delete") => {
                    node.child_by_field_name("argument")
                }
                _ => None,
            };
            if let Some(write) = write
                && matches!(write.kind(), "member_expression" | "subscript_expression")
                && let Some(object) = write.child_by_field_name("object")
            {
                let key = self.member_key(write);
                if matches!(
                    node.kind(),
                    "assignment_expression"
                        | "augmented_assignment_expression"
                        | "update_expression"
                ) && let Some(key) = key.as_ref()
                    && let PropertyLookup::Known(Descriptor::Accessor { set, .. }) = self.property(
                        self.value(object),
                        key,
                        self.node_id(node).unwrap_or(0),
                        true,
                    )
                {
                    if let Some(setter) = set
                        && let Some(root) = self.value(object).root
                        && self.nodes[setter]
                            .node
                            .child_by_field_name("body")
                            .is_none_or(|body| {
                                let mut cursor = body.walk();
                                body.named_children(&mut cursor)
                                    .any(|statement| statement.kind() != "comment")
                            })
                    {
                        self.accessor_uncertain.insert(root);
                    }
                    continue;
                }
                if let (Some(root), Some(key), Some(value), Some(site)) = (
                    self.value(object).root,
                    key.clone(),
                    node.child_by_field_name("right")
                        .and_then(|value| self.node_id(value)),
                    self.node_id(node),
                ) && node.kind() == "assignment_expression"
                {
                    let enumerable = self.slots.get(&root).and_then(|slots| {
                        slots
                            .known
                            .get(&key)
                            .map(|descriptor| descriptor.enumerable())
                            .unwrap_or(None)
                    });
                    self.property_writes
                        .entry((root, key.clone()))
                        .or_default()
                        .push(PropertyWrite {
                            property: Descriptor::Data(value, enumerable),
                            site,
                            definition: None,
                        });
                }
                if node.kind() != "assignment_expression"
                    && let (Some(root), Some(key)) = (self.value(object).root, key.clone())
                {
                    self.property_other_writes.insert((root, key));
                }
                self.changes
                    .write(self.value(object).root, key.clone(), mutation_site);
                if matches!(object.kind(), "identifier" | "undefined")
                    && let Some(binding) = self
                        .visibility
                        .binding_at(text(object, self.source), object.start_byte())
                        .and_then(|b| b.identifier)
                {
                    for &root in groups.get(&binding).into_iter().flatten() {
                        self.changes.write(Some(root), key.clone(), mutation_site);
                    }
                }
            }
            if node.kind() == "call_expression" {
                let id = match self.node_id(node) {
                    Some(id) => id,
                    None => continue,
                };
                let args = self.arguments.get(&id).map(Vec::as_slice).unwrap_or(&[]);
                let callee = self.child_value(node, "function");
                if let Some(receiver) = node
                    .child_by_field_name("function")
                    .map(crate::ecmascript_receivers::unparen)
                    .and_then(|callee| callee.child_by_field_name("object"))
                    .map(|receiver| self.value(receiver))
                    && let Some(root @ Root::Node(array)) = receiver.root
                    && self.array_items.contains_key(&array)
                {
                    array_call_taints.push((root, mutation_site));
                }
                if let Kind::Builtin(api) = callee.kind {
                    let name = api.qualified_name();
                    let precise_property_effect = matches!(
                        name,
                        "Object.setPrototypeOf"
                            | "Reflect.setPrototypeOf"
                            | "Object.freeze"
                            | "Object.seal"
                            | "Object.preventExtensions"
                            | "Reflect.preventExtensions"
                            | "Object.defineProperty"
                            | "Reflect.defineProperty"
                            | "Reflect.set"
                            | "Reflect.deleteProperty"
                            | "Object.assign"
                            | "Object.defineProperties"
                    );
                    for (position, &argument) in args.iter().enumerate() {
                        // Existing property operations already describe their
                        // target writes. Other array actuals may escape, even
                        // through adapters; do not guess effective positions.
                        if precise_property_effect && position == 0 {
                            continue;
                        }
                        if let Some(root @ Root::Node(array)) = self.values[argument].root
                            && self.array_items.contains_key(&array)
                        {
                            array_call_taints.push((root, mutation_site));
                        }
                    }
                    if matches!(
                        name,
                        "Object.setPrototypeOf"
                            | "Reflect.setPrototypeOf"
                            | "Object.freeze"
                            | "Object.seal"
                            | "Object.preventExtensions"
                            | "Reflect.preventExtensions"
                    ) {
                        self.changes
                            .write(self.argument(args, 0).root, None, mutation_site);
                    } else if matches!(
                        name,
                        "Object.defineProperty"
                            | "Reflect.defineProperty"
                            | "Reflect.set"
                            | "Reflect.deleteProperty"
                    ) {
                        let key = args
                            .get(1)
                            .and_then(|i| self.expression_key(self.nodes[*i].node));
                        let definition =
                            if matches!(name, "Object.defineProperty" | "Reflect.defineProperty") {
                                args.get(2).and_then(|&descriptor| {
                                    self.defined_property(
                                        self.argument(args, 0).root,
                                        key.as_ref(),
                                        descriptor,
                                    )
                                })
                            } else {
                                None
                            };
                        if let (Some(root), Some(key), Some((property, definition))) =
                            (self.argument(args, 0).root, key.clone(), definition)
                        {
                            self.property_writes.entry((root, key)).or_default().push(
                                PropertyWrite {
                                    property,
                                    site: id,
                                    definition: Some(definition),
                                },
                            );
                        } else if let Some(root) = self.argument(args, 0).root {
                            record_mutation(&mut self.property_call_mutations, root, mutation_site);
                        }
                        self.changes
                            .write(self.argument(args, 0).root, key.clone(), mutation_site);
                        if name == "Reflect.set" && args.len() > 3 {
                            self.changes
                                .write(self.argument(args, 3).root, key, mutation_site);
                        }
                    } else if matches!(name, "Object.assign" | "Object.defineProperties") {
                        if let Some(root) = self.argument(args, 0).root {
                            record_mutation(&mut self.property_call_mutations, root, mutation_site);
                        }
                        for &source in args.iter().skip(1) {
                            let value = self.values[source];
                            if let Some(Root::Node(root)) = value.root
                                && let Some(slots) = self.slots.get(&Root::Node(root))
                            {
                                for key in slots.known.keys() {
                                    self.changes.write(
                                        self.argument(args, 0).root,
                                        Some(key.clone()),
                                        mutation_site,
                                    );
                                }
                                if slots.opaque {
                                    self.changes.write(
                                        self.argument(args, 0).root,
                                        None,
                                        mutation_site,
                                    );
                                }
                            } else {
                                self.changes.write(
                                    self.argument(args, 0).root,
                                    None,
                                    mutation_site,
                                );
                            }
                        }
                    }
                } else {
                    for &argument in args {
                        let value = self.values[argument];
                        if value.root.is_some() {
                            self.changes.write(value.root, None, mutation_site);
                        }
                    }
                }
            }
            if node.kind() == "return_statement"
                && let Some(value) = node.named_child(0).map(|n| self.value(n))
                && matches!(
                    value.kind,
                    Kind::Prototype(_) | Kind::Namespace(_) | Kind::Builtin(_)
                )
            {
                self.changes.write(value.root, None, mutation_site);
            }
        }
        for (root, site) in array_call_taints {
            // Qualify data/length without invalidating canonical method lookup.
            self.changes
                .write(Some(root), Some(Key::Name(Cow::Borrowed("length"))), site);
        }
        let mut extensions = Vec::new();
        for (&root, keys) in &self.changes.keys {
            let Root::Node(array) = root else {
                continue;
            };
            let Some(items) = self.array_items.get(&array) else {
                continue;
            };
            if keys.contains_key(&Key::Name(Cow::Borrowed("length"))) {
                // Array length assignments/definitions perform their own
                // conversion/validation. Do not pretend the RHS is stored as-is.
                self.property_other_writes
                    .insert((root, Key::Name(Cow::Borrowed("length"))));
            }
            for (key, mutation) in keys {
                if canonical_index_key(key)
                    .is_some_and(|index| index < u32::MAX as u64 && index >= items.len() as u64)
                {
                    extensions.push((root, *mutation));
                }
            }
        }
        for (root, mutation) in extensions {
            self.changes.write(
                Some(root),
                Some(Key::Name(Cow::Borrowed("length"))),
                match mutation {
                    Mutation::Only(site) => Some(site),
                    Mutation::MultipleOrUnknown => None,
                },
            );
            self.property_other_writes
                .insert((root, Key::Name(Cow::Borrowed("length"))));
        }
    }
}
fn dense_array(node: Node<'_>) -> bool {
    if node.kind() != "array" || node.has_error() {
        return false;
    }
    let mut value = true;
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "[" | "]" | "comment" => {}
            "," => {
                if value {
                    return false;
                }
                value = true
            }
            "spread_element" => return false,
            _ => {
                if !child.is_named() || !value || child.is_missing() {
                    return false;
                }
                value = false
            }
        }
    }
    true
}
impl<'a, 'v> SourceFacts<'a, 'v> {
    pub(crate) fn new(
        root: Node<'a>,
        source: &'a [u8],
        visibility: &'v BindingVisibility<'a>,
        symbols: &[Symbol],
    ) -> Self {
        let mut nodes = Vec::new();
        let mut ids = HashMap::new();
        let mut pending = vec![(root, 0usize, false, false, None, None, None, None, false)];
        let mut incomplete = false;
        while let Some((
            node,
            depth,
            in_function,
            in_class,
            dynamic_scope,
            function_owner,
            execution_owner,
            class_execution,
            repeated,
        )) = pending.pop()
        {
            if erased_type(node) {
                continue;
            }
            if depth > MAX_DEPTH {
                incomplete = true;
                continue;
            }
            let id = nodes.len();
            ids.insert(node.id(), id);
            nodes.push(Record {
                node,
                in_function,
                in_class,
                dynamic_scope,
                function_owner,
                execution_owner,
                repeated,
            });
            let nested =
                in_function || source_function(node).is_some_and(|kind| kind != Function::Class);
            let class = in_class
                || matches!(
                    node.kind(),
                    "class" | "class_declaration" | "abstract_class_declaration"
                );
            let class_execution = if source_function(node) == Some(Function::Class) {
                Some(ClassExecution {
                    owner: node.start_byte(),
                    evaluation_owner: execution_owner,
                })
            } else {
                class_execution
            };
            let member_name = node
                .child_by_field_name("name")
                .or_else(|| node.child_by_field_name("property"));
            let field_value = matches!(
                node.kind(),
                "field_definition" | "public_field_definition" | "property_definition"
            )
            .then(|| node.child_by_field_name("value"))
            .flatten();
            let static_field = field_value.is_some()
                && node
                    .children(&mut node.walk())
                    .any(|token| token.kind() == "static");
            let body = node.child_by_field_name("body");
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                let dynamic = if node.kind() == "with_statement"
                    && body.is_some_and(|body| body.id() == child.id())
                {
                    Some(child.start_byte())
                } else {
                    dynamic_scope
                };
                let child_execution_owner = if source_function(node)
                    .is_some_and(|kind| kind != Function::Class)
                {
                    if node.kind() == "method_definition"
                        && (member_name.is_some_and(|name| name.id() == child.id())
                            || child.kind() == "decorator")
                    {
                        if node
                            .parent()
                            .is_some_and(|parent| parent.kind() == "class_body")
                        {
                            class_execution.map_or(execution_owner, |class| class.evaluation_owner)
                        } else {
                            // Object method keys evaluate where the object
                            // is created, including inside a class body or
                            // deferred field initializer.
                            execution_owner
                        }
                    } else {
                        Some(node.start_byte())
                    }
                } else if field_value.is_some_and(|value| value.id() == child.id()) {
                    class_execution.map_or(execution_owner, |class| {
                        if static_field {
                            class.evaluation_owner
                        } else {
                            Some(class.owner)
                        }
                    })
                } else {
                    execution_owner
                };
                pending.push((
                    child,
                    depth + 1,
                    nested,
                    class,
                    dynamic,
                    if source_function(node).is_some_and(|kind| kind != Function::Class) {
                        Some(node.start_byte())
                    } else {
                        function_owner
                    },
                    child_execution_owner,
                    class_execution,
                    // A fresh callable/initializer owner has a fresh local
                    // activation; computed keys retaining the outer owner do
                    // retain its loop qualification. No runtime loop is run.
                    child_execution_owner == execution_owner
                        && (repeated
                            || matches!(
                                node.kind(),
                                "for_statement"
                                    | "for_in_statement"
                                    | "while_statement"
                                    | "do_statement"
                            )),
                ));
            }
        }
        if incomplete
            || !visibility.has_name_normalizer()
                && nodes.iter().any(|record| {
                    matches!(record.node.kind(), "identifier" | "property_identifier")
                        && text(record.node, source).contains('\\')
                })
        {
            return Self::default();
        }
        let len = nodes.len();
        let mut index = Index {
            source,
            visibility,
            nodes,
            ids,
            initializers: HashMap::new(),
            functions: HashMap::new(),
            slots: HashMap::new(),
            values: vec![Value::UNKNOWN; len],
            changed_bindings: HashSet::new(),
            changes: Changes::default(),
            dependents: vec![Vec::new(); len],
            return_dependencies: HashSet::new(),
            arguments: HashMap::new(),
            array_items: HashMap::new(),
            property_writes: HashMap::new(),
            getter_returns: HashMap::new(),
            property_other_writes: HashSet::new(),
            property_call_mutations: HashMap::new(),
            early_invocations: HashMap::new(),
            accessor_uncertain: HashSet::new(),
            indexed_keys: HashMap::new(),
        };
        for (id, record) in index.nodes.iter().enumerate() {
            let node = record.node;
            if let Some(kind) = source_function(node) {
                index.functions.insert(span(node), (kind, id));
            }
            if source_function(node).is_some() {
                let mut result = GetterReturn::Unknown;
                let mut local_names = HashSet::new();
                let simple_parameters = simple_return_parameters(node, source, &mut local_names);
                if let Some(body) = node.child_by_field_name("body") {
                    let mut cursor = body.walk();
                    let mut statements = body
                        .named_children(&mut cursor)
                        .filter(|n| n.kind() != "comment");
                    let mut first = statements.next();
                    while first.is_some_and(|statement| {
                        primitive_local_declaration(statement, source, &mut local_names)
                    }) {
                        first = statements.next();
                    }
                    if statements.next().is_none() {
                        result = match first {
                            None => GetterReturn::Undefined,
                            Some(statement)
                                if statement.kind() == "throw_statement"
                                    && matches!(
                                        source_function(node),
                                        Some(Function::Ordinary | Function::Arrow)
                                    ) =>
                            {
                                GetterReturn::Abrupt
                            }
                            Some(statement) if statement.kind() == "return_statement" => {
                                match statement.named_child(0) {
                                    None => GetterReturn::Undefined,
                                    Some(value)
                                        if simple_return_value(value)
                                            || accessor_kind(node) == Some(AccessorKind::Get)
                                                && value.kind() == "member_expression" =>
                                    {
                                        index
                                            .node_id(value)
                                            .map(GetterReturn::Value)
                                            .unwrap_or(GetterReturn::Unknown)
                                    }
                                    _ => GetterReturn::Unknown,
                                }
                            }
                            _ => GetterReturn::Unknown,
                        };
                    }
                }
                if node.kind() == "arrow_function"
                    && let Some(body) = node.child_by_field_name("body")
                    && body.kind() != "statement_block"
                {
                    result = index
                        .node_id(body)
                        .map(GetterReturn::Value)
                        .unwrap_or(GetterReturn::Unknown);
                }
                if !simple_parameters || node.has_error() {
                    result = GetterReturn::Unknown;
                }
                index.getter_returns.insert(id, result);
            }
            if node.kind() == "variable_declarator"
                && node.parent().is_some_and(|n| {
                    matches!(n.kind(), "lexical_declaration" | "variable_declaration")
                })
                && let (Some(name), Some(value)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("value"),
                )
                && name.kind() == "identifier"
                && let Some(value) = index.node_id(value)
            {
                index.initializers.insert(span(name), value);
            }
            if matches!(node.kind(), "call_expression" | "new_expression")
                && let Some(args) = node.child_by_field_name("arguments")
            {
                let mut c = args.walk();
                index.arguments.insert(
                    id,
                    args.named_children(&mut c)
                        .filter(|n| n.kind() != "comment")
                        .filter_map(|n| index.node_id(n))
                        .collect(),
                );
            }
            if dense_array(node) {
                let mut c = node.walk();
                index.array_items.insert(
                    id,
                    node.named_children(&mut c)
                        .filter(|n| n.kind() != "comment")
                        .filter_map(|n| index.node_id(n))
                        .collect(),
                );
            }
            let mut c = node.walk();
            for child in node.named_children(&mut c) {
                if let Some(child) = index.node_id(child) {
                    index.dependents[child].push(id);
                }
            }
        }
        for id in 0..len {
            let node = index.nodes[id].node;
            if matches!(
                node.kind(),
                "identifier" | "undefined" | "shorthand_property_identifier"
            ) && let Some(binding) = visibility.binding_at(text(node, source), node.start_byte())
                && let Some(initializer) = binding
                    .identifier
                    .and_then(|id| index.initializers.get(&id))
            {
                index.dependents[*initializer].push(id);
            }
        }
        index.build_slots();
        if !index.solve(true) {
            return Self::default();
        }
        index.build_slots();
        index.add_slot_dependencies();
        if !index.solve(true) {
            return Self::default();
        }
        for record in &index.nodes {
            let call = record.node;
            if record.execution_owner.is_none()
                && matches!(call.kind(), "call_expression" | "new_expression")
            {
                let mut candidates = Vec::new();
                if let Some(callee) = call
                    .child_by_field_name("function")
                    .or_else(|| call.child_by_field_name("constructor"))
                {
                    candidates.push(index.value(callee));
                    if let Some(receiver) = callee.child_by_field_name("object") {
                        candidates.push(index.value(receiver));
                    }
                }
                if let Some(id) = index.node_id(call) {
                    for &argument in index.arguments.get(&id).into_iter().flatten() {
                        candidates.push(index.values[argument]);
                    }
                }
                for value in candidates {
                    if matches!(value.kind, Kind::Function(kind) if kind != Function::Class)
                        && let Some(Root::Node(function)) = value.root
                    {
                        index
                            .early_invocations
                            .entry(index.nodes[function].node.start_byte())
                            .and_modify(|at| *at = (*at).min(call.start_byte()))
                            .or_insert(call.start_byte());
                    }
                }
            }
        }
        index.collect_changes();
        if !index.solve(false) {
            return Self::default();
        }
        index.build_slots();
        if !index.solve(false) {
            return Self::default();
        }
        // Index candidate keys once; descriptor/mutation proof is rechecked at
        // each use. Indexed writes can introduce keys absent from declarations.
        for (&root, slots) in &index.slots {
            for key in slots.known.keys() {
                if let Some(position) = canonical_index_key(key) {
                    index
                        .indexed_keys
                        .entry(root)
                        .or_default()
                        .push((position, key.clone()));
                }
            }
        }
        for (root, key) in index.property_writes.keys() {
            if let Some(position) = canonical_index_key(key) {
                index
                    .indexed_keys
                    .entry(*root)
                    .or_default()
                    .push((position, key.clone()));
            }
        }
        for keys in index.indexed_keys.values_mut() {
            keys.sort_by_key(|(position, _)| *position);
            keys.dedup_by_key(|(position, _)| *position);
        }
        let owners: HashMap<_, _> = symbols
            .iter()
            .filter(|s| matches!(s.symbol_type, SymbolType::Function | SymbolType::Method))
            .filter_map(|s| {
                Some((
                    usize::try_from(s.start_byte?).ok()?,
                    Owner {
                        from: s.qualified_name.as_ref().unwrap_or(&s.name).clone(),
                        file: s.location.file.clone(),
                        language: s.language.clone(),
                        discriminator: s.identity_discriminator.clone(),
                    },
                ))
            })
            .collect();
        let mut sites = HashMap::new();
        let mut module_sites = Vec::new();
        for record in &index.nodes {
            let node = record.node;
            let construction = node.kind() == "new_expression";
            if !construction && node.kind() != "call_expression" {
                continue;
            }
            let value = index.child_value(
                node,
                if construction {
                    "constructor"
                } else {
                    "function"
                },
            );
            if let Kind::Builtin(api) = value.kind {
                if !construction || constructor(api.qualified_name()) {
                    sites.insert(
                        node.id(),
                        Site {
                            api,
                            construction,
                            owner: record.function_owner,
                        },
                    );
                    if !record.in_function && !record.in_class {
                        module_sites.push(node);
                    }
                }
            }
        }
        module_sites.sort_by_key(|n| n.start_byte());
        let projection = BuiltinCalls {
            sites,
            module_sites,
            owners,
        };
        let owners = index
            .nodes
            .iter()
            .filter(|record| source_function(record.node).is_some())
            .map(|record| (record.node.start_byte(), record.node))
            .collect();
        let mut result = Self {
            index: Some(index),
            projection,
            effects: Vec::new(),
            reference_effects: Vec::new(),
            owners,
        };
        result.collect_accessor_effects();
        result.collect_reference_effects();
        result
    }
}

impl<'a> BuiltinCalls<'a> {
    pub fn new(
        root: Node<'a>,
        source: &'a [u8],
        visibility: &BindingVisibility<'a>,
        symbols: &[Symbol],
    ) -> Self {
        SourceFacts::new(root, source, visibility, symbols).projection
    }
    fn select(relation: &mut Relation, api: StandardCallable, role: StandardCallRole, start: u32) {
        relation.to = api.qualified_name().into();
        relation.standard_call = Some(Box::new(StandardCall {
            callable: api,
            role,
            invocation_start_byte: start,
        }));
        relation.indirect_call = false;
        relation.exact_callable_resolution = false;
        relation.to_qualified_hint = None;
        relation.to_qualified_hint_origin = Default::default();
        relation.to_identity_discriminator = None;
        relation.to_type_hint = None;
        relation.import_call = None;
        relation.dispatch = None;
        relation.receiver_type_lookup = None;
        relation.receiver_type_constraints = None;
        relation.extension_receiver_type = None;
        relation.call_binding = CallBinding::Qualified;
    }
    pub fn annotate(
        &self,
        node: Node<'_>,
        relations: &mut [Relation],
        additional: &mut Vec<Relation>,
    ) {
        let Some(site) = self.sites.get(&node.id()) else {
            return;
        };
        let Ok(start) = u32::try_from(node.start_byte()) else {
            return;
        };
        if relations.iter().any(|r| r.standard_call.is_some()) {
            return;
        }
        if relations.is_empty()
            && let Some(owner) = site.owner.and_then(|id| self.owners.get(&id))
        {
            // Some frontends emit no name-based relation for a computed callee.
            // A proven intrinsic still has its real lexical source owner/site.
            let mut relation = Relation {
                from: owner.from.clone(),
                from_identity_discriminator: owner.discriminator.clone(),
                language: owner.language.clone(),
                relation_type: RelationType::Calls,
                location: crate::node_to_location(node, &owner.file),
                call_site_start_byte: Some(start),
                call_site_byte_len: u16::try_from(node.byte_range().len()).ok(),
                ..Default::default()
            };
            Self::select(&mut relation, site.api, StandardCallRole::Invocation, start);
            additional.push(relation.clone());
            if site.construction {
                relation.relation_type = RelationType::Instantiates;
                Self::select(
                    &mut relation,
                    site.api,
                    StandardCallRole::Construction,
                    start,
                );
                additional.push(relation);
            }
            return;
        }
        let mut invoked = false;
        let mut template = None;
        for relation in relations {
            if relation.relation_type == RelationType::Calls {
                Self::select(relation, site.api, StandardCallRole::Invocation, start);
                invoked = true;
            } else if site.construction && relation.relation_type == RelationType::Instantiates {
                Self::select(relation, site.api, StandardCallRole::Construction, start);
                template = Some(relation.clone());
            }
        }
        if site.construction
            && !invoked
            && let Some(mut relation) = template
        {
            relation.relation_type = RelationType::Calls;
            Self::select(&mut relation, site.api, StandardCallRole::Invocation, start);
            additional.push(relation);
        }
    }
    pub fn module_invocations(
        &self,
        file: &std::path::Path,
        language: &'static str,
        out: &mut Vec<Relation>,
    ) {
        for &node in &self.module_sites {
            let Some(site) = self.sites.get(&node.id()) else {
                continue;
            };
            let Ok(start) = u32::try_from(node.start_byte()) else {
                continue;
            };
            let path = file.to_string_lossy();
            let mut relation = Relation {
                from: path.to_string(),
                language: Some(rgctl_plugin_api::intern_language_cow(language)),
                relation_type: RelationType::Calls,
                location: crate::node_to_location(node, &path),
                call_site_start_byte: Some(start),
                call_site_byte_len: u16::try_from(node.byte_range().len()).ok(),
                ..Default::default()
            };
            Self::select(&mut relation, site.api, StandardCallRole::Invocation, start);
            out.push(relation.clone());
            if site.construction {
                relation.relation_type = RelationType::Instantiates;
                Self::select(
                    &mut relation,
                    site.api,
                    StandardCallRole::Construction,
                    start,
                );
                out.push(relation);
            }
        }
    }
}

impl<'a, 'v> Index<'a, 'v> {
    fn descriptor_value(&self, descriptor: Descriptor) -> Value {
        match descriptor {
            Descriptor::Data(value, _) => self.values[value],
            Descriptor::Unsigned(value, _) => Value {
                kind: Kind::Unsigned(value),
                root: None,
            },
            Descriptor::Unknown => Value::UNKNOWN,
            Descriptor::Accessor {
                yield_known: false, ..
            } => Value::UNKNOWN,
            Descriptor::Accessor { get: None, .. } => Value {
                kind: Kind::Undefined,
                root: None,
            },
            Descriptor::Accessor {
                get: Some(getter), ..
            } if matches!(
                source_function(self.nodes[getter].node),
                Some(
                    Function::Async
                        | Function::Generator
                        | Function::AsyncGenerator
                        | Function::Class
                )
            ) =>
            {
                Value::UNKNOWN
            }
            Descriptor::Accessor {
                get: Some(getter), ..
            } => match self.getter_returns.get(&getter) {
                Some(GetterReturn::Value(value)) => {
                    let returned = self.values[*value];
                    if self.nodes[*value].node.kind() == "member_expression"
                        && (!matches!(
                            returned.kind,
                            Kind::Builtin(_)
                                | Kind::Namespace(_)
                                | Kind::Symbol(_)
                                | Kind::UniqueSymbol(_)
                        ) || self
                            .construction_operand(self.nodes[*value].node, *value)
                            .ok()
                            != Some(returned))
                    {
                        Value::UNKNOWN
                    } else {
                        returned
                    }
                }
                Some(GetterReturn::Undefined) => Value {
                    kind: Kind::Undefined,
                    root: None,
                },
                _ => Value::UNKNOWN,
            },
        }
    }

    fn replacement(
        &self,
        root: Root,
        key: &Key<'a>,
        at: usize,
        except: Option<usize>,
    ) -> Option<Descriptor> {
        if self
            .changes
            .all
            .get(&root)
            .is_some_and(|change| change.applies(except))
            || self
                .property_call_mutations
                .get(&root)
                .is_some_and(|change| change.applies(except))
            || self.property_other_writes.contains(&(root, key.clone()))
        {
            return None;
        }
        let writes = self.property_writes.get(&(root, key.clone()))?;
        let [write] = writes.as_slice() else {
            return None;
        };
        if let Some(descriptor) = write.definition
            && (self.changes.all.contains_key(&descriptor)
                || self.changes.keys.contains_key(&descriptor)
                || [
                    "get",
                    "set",
                    "value",
                    "writable",
                    "enumerable",
                    "configurable",
                ]
                .iter()
                .any(|name| {
                    self.changes.blocks(
                        Some(Root::Prototype(Proto::Object)),
                        &Key::Name(Cow::Borrowed(name)),
                    )
                }))
        {
            return None;
        }
        let record = &self.nodes[write.site];
        let statement = record.node.parent()?;
        if record.function_owner.is_some()
            || record.in_class
            || statement.kind() != "expression_statement"
            || statement.parent()?.kind() != "program"
            || record.node.end_byte() > self.nodes[at].node.start_byte()
        {
            return None;
        }
        if let Some(owner) = self.nodes[at].function_owner
            && self
                .early_invocations
                .get(&owner)
                .is_some_and(|start| *start < record.node.end_byte())
        {
            return None;
        }
        Some(write.property)
    }

    fn property(&self, value: Value, key: &Key<'a>, at: usize, ignore: bool) -> PropertyLookup {
        self.property_except(value, key, at, ignore, None)
    }
    fn own_property(
        &self,
        value: Value,
        key: &Key<'a>,
        at: usize,
        ignore: bool,
        except: Option<usize>,
    ) -> PropertyLookup {
        // A receiver call may mutate an array only after evaluating its callee.
        // Reuse the indexed single-site mutation proof; do not suppress prior,
        // mixed, argument-evaluation or other-owner effects.
        let except = except.or_else(|| {
            let root @ Root::Node(array) = value.root? else {
                return None;
            };
            if !self.array_items.contains_key(&array) {
                return None;
            }
            let Mutation::Only(call) = *self
                .changes
                .keys
                .get(&root)?
                .get(&Key::Name(Cow::Borrowed("length")))?
            else {
                return None;
            };
            let record = self.nodes.get(call)?;
            let callee = record.node.child_by_field_name("function")?;
            let use_site = self.nodes.get(at)?;
            (record.node.kind() == "call_expression"
                && record.execution_owner == use_site.execution_owner
                && callee.start_byte() <= use_site.node.start_byte()
                && use_site.node.end_byte() <= callee.end_byte())
            .then_some(call)
        });
        if !ignore
            && value.root.is_some_and(|root| {
                let Root::Node(array) = root else {
                    return false;
                };
                self.array_items.contains_key(&array)
                    && self.nodes[array].execution_owner.is_none()
                    && self.nodes[at].execution_owner.is_some_and(|owner| {
                        self.early_invocations
                            .get(&owner)
                            .is_some_and(|entry| *entry < self.nodes[array].node.end_byte())
                    })
            })
        {
            // A known entry before module initialization cannot observe this
            // literal's initial own properties. Keep the existing lifetime
            // policy; do not turn an uninitialized captured binding into data.
            return PropertyLookup::Unknown;
        }
        if !ignore
            && canonical_index_key(key).is_some_and(|key| key < u32::MAX as u64)
            && value.root.is_some_and(
                |root| matches!(root, Root::Node(id) if self.array_items.contains_key(&id)),
            )
            && self
                .changes
                .blocks_except(value.root, &Key::Name(Cow::Borrowed("length")), except)
        {
            // Length updates may remove initial indexed properties. Updated
            // array shapes require another proof; never reuse a stale element.
            return PropertyLookup::Unknown;
        }
        if !ignore && self.changes.blocks_except(value.root, key, except) {
            return value
                .root
                .and_then(|root| self.replacement(root, key, at, except))
                .map(PropertyLookup::Known)
                .unwrap_or(PropertyLookup::Unknown);
        }
        if let Some(root) = value.root
            && let Some(slots) = self.slots.get(&root)
        {
            if let Some(&descriptor) = slots.known.get(key) {
                return if !ignore && self.accessor_uncertain.contains(&root) {
                    match descriptor {
                        Descriptor::Accessor {
                            get,
                            set,
                            enumerable,
                            ..
                        } => PropertyLookup::Known(Descriptor::Accessor {
                            get,
                            set,
                            yield_known: false,
                            enumerable,
                        }),
                        Descriptor::Data(_, _)
                        | Descriptor::Unsigned(_, _)
                        | Descriptor::Unknown => PropertyLookup::Unknown,
                    }
                } else {
                    PropertyLookup::Known(descriptor)
                };
            }
            if !ignore && self.accessor_uncertain.contains(&root) {
                return PropertyLookup::Unknown;
            }
            if slots.opaque {
                return PropertyLookup::Unknown;
            }
        }
        PropertyLookup::Fallback(value)
    }
    fn property_except(
        &self,
        mut value: Value,
        key: &Key<'a>,
        at: usize,
        ignore: bool,
        except: Option<usize>,
    ) -> PropertyLookup {
        // Source writes through a proxy are internal operations, not ordinary
        // descriptor definitions on the proxy constructor's source root.
        for _ in 0..32 {
            // Recheck every prototype boundary: a proxy appearing later in an
            // ordinary object's chain still has exotic internal operations.
            if value.kind == Kind::Proxy {
                return PropertyLookup::Unknown;
            }
            match self.own_property(value, key, at, ignore, except) {
                PropertyLookup::Fallback(_) => {}
                property => return property,
            }
            if let Some(slots) = value.root.and_then(|root| self.slots.get(&root)) {
                if let Some(prototype) = slots.prototype {
                    if matches!(value.root, Some(Root::FunctionPrototype(class) | Root::Node(class)) if source_function(self.nodes[class].node) == Some(Function::Class))
                        && matches!(key, Key::Private(_))
                    {
                        return PropertyLookup::Unknown;
                    }
                    let next = self.slot_prototype(value, prototype);
                    if matches!(next.kind, Kind::Null | Kind::Undefined | Kind::Unknown) {
                        return PropertyLookup::Unknown;
                    }
                    value = next;
                    continue;
                }
            }
            return PropertyLookup::Fallback(value);
        }
        PropertyLookup::Unknown
    }
}

impl<'a, 'v> SourceFacts<'a, 'v> {
    pub(crate) fn standard_values(
        &self,
    ) -> impl Iterator<Item = (Node<'a>, StandardCallable)> + '_ {
        self.index.iter().flat_map(|index| {
            index
                .nodes
                .iter()
                .zip(&index.values)
                .filter_map(|(record, value)| {
                    let Kind::Builtin(callable) = value.kind else {
                        return None;
                    };
                    runtime_value(record.node).then_some((record.node, callable))
                })
        })
    }
    pub(crate) fn nodes(&self) -> impl Iterator<Item = Node<'a>> + '_ {
        self.index
            .iter()
            .flat_map(|index| index.nodes.iter().map(|record| record.node))
    }
    pub(crate) fn initializer(&self, binding: Span) -> Option<Node<'a>> {
        let index = self.index.as_ref()?;
        index
            .initializers
            .get(&binding)
            .map(|id| index.nodes[*id].node)
    }
    pub(crate) fn origin(&self, expression: Node<'_>) -> Option<Node<'a>> {
        let index = self.index.as_ref()?;
        match index.value(expression).root {
            Some(Root::Node(id)) => Some(index.nodes[id].node),
            _ => None,
        }
    }
    // None means unavailable proof; Some(None) proves source/module evaluation.
    // A missing file index must never be interpreted as a module-owned site.
    pub(crate) fn site_owner(&self, expression: Node<'_>) -> Option<Option<Node<'a>>> {
        let index = self.index.as_ref()?;
        match index.nodes[index.node_id(expression)?].execution_owner {
            Some(owner) => self.owners.get(&owner).copied().map(Some),
            None => Some(None),
        }
    }
    /// Known abrupt evaluation of an actual callee or written argument prevents
    /// entry to the API. Unknown effects stay qualified; this does not execute
    /// calls, expand spreads, or suppress independent evaluation-prefix edges.
    pub(crate) fn call_entry_abrupt(&self, call: Node<'a>) -> bool {
        self.index.as_ref().is_some_and(|index| {
            index
                .node_id(call)
                .is_some_and(|at| index.call_entry_abrupt(at))
        })
    }
    pub(crate) fn unreported_invocation(&self, expression: Node<'_>) -> bool {
        self.index
            .as_ref()
            .and_then(|index| index.node_id(expression).map(|id| &index.nodes[id]))
            // Frontends already report calls inside a syntactic function, even
            // when a computed method name or field needs a different owner.
            .is_some_and(|record| !record.in_function)
    }
    pub(crate) fn binding_mutated(&self, binding: Span) -> bool {
        self.index
            .as_ref()
            .is_none_or(|index| index.changed_bindings.contains(&binding))
    }
    pub(crate) fn property_mutated(&self, receiver: Node<'_>, property: Option<&str>) -> bool {
        self.index.as_ref().is_none_or(|index| {
            let root = index.value(receiver).root;
            root.is_none_or(|root| {
                index.changes.all.contains_key(&root)
                    || match property {
                        Some(property) => index
                            .changes
                            .blocks(Some(root), &Key::Name(Cow::Borrowed(property))),
                        None => index.changes.keys.contains_key(&root),
                    }
            })
        })
    }
    pub(crate) fn prototype_mutated(&self, declaration: Node<'_>, property: Option<&str>) -> bool {
        self.index.as_ref().is_none_or(|index| {
            index.node_id(declaration).is_none_or(|id| {
                let root = Root::FunctionPrototype(id);
                index.changes.all.contains_key(&root)
                    || match property {
                        Some(property) => index
                            .changes
                            .blocks(Some(root), &Key::Name(Cow::Borrowed(property))),
                        None => index.changes.keys.contains_key(&root),
                    }
            })
        })
    }
    pub(crate) fn callee(&self, expression: Node<'_>) -> CallableProof<'a> {
        self.index
            .as_ref()
            .map(|index| self.callable_value(index.value(expression), 0))
            .unwrap_or(CallableProof::Unknown)
    }
    pub(crate) fn source_target(&self, expression: Node<'_>) -> CallableProof<'a> {
        self.callee(expression)
    }
    fn callable_value(&self, value: Value, depth: usize) -> CallableProof<'a> {
        if depth > 32 {
            return CallableProof::Unknown;
        }
        let Some(index) = self.index.as_ref() else {
            return CallableProof::Unknown;
        };
        match value.kind {
            Kind::Builtin(api) => CallableProof::Intrinsic(api),
            Kind::Function(kind) => {
                let Some(Root::Node(id)) = value.root else {
                    return CallableProof::Unknown;
                };
                let node = index.nodes[id].node;
                if let Some(function) = source_function(node) {
                    return CallableProof::Source {
                        declaration: node,
                        constructible: match source_constructible(node) {
                            Some(constructible) => constructible,
                            None => return CallableProof::Unknown,
                        },
                        is_class: function == Function::Class,
                        bound: false,
                    };
                }
                if node.kind() == "call_expression"
                    && let Some(callee) = node.child_by_field_name("function")
                    && index.value(callee).kind == Kind::Builtin(StandardCallable::EcmaFunctionBind)
                    && let Some(receiver) = callee.child_by_field_name("object")
                    && let CallableProof::Source {
                        declaration,
                        constructible,
                        is_class,
                        ..
                    } = self.callable_value(index.value(receiver), depth + 1)
                {
                    return CallableProof::Source {
                        declaration,
                        constructible,
                        is_class,
                        bound: true,
                    };
                }
                let _ = kind;
                CallableProof::Unknown
            }
            Kind::Null
            | Kind::Undefined
            | Kind::Unsigned(_)
            | Kind::Object
            | Kind::Proxy
            | Kind::Instance(_)
            | Kind::Namespace(_)
            | Kind::Symbol(_)
            | Kind::UniqueSymbol(_) => CallableProof::NonCallable,
            _ => CallableProof::Unknown,
        }
    }
    pub(crate) fn accessor_effects(&self) -> &[AccessorEffect<'a>] {
        &self.effects
    }
    pub(crate) fn reference_effects(&self) -> &[ReferenceEffect<'a>] {
        &self.reference_effects
    }
    /// One source-visible Get composition shared by protocol/library consumers.
    /// Ordinary descriptors stay ordinary; a proved Proxy routes through its
    /// actual handler GetMethod rather than exposing intercepted source writes.
    fn source_property_get(
        &self,
        receiver: Value,
        key: &Key<'a>,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        self.source_property_get_at(receiver, key, (at, None), class, masks, targets)
    }
    fn source_property_get_at(
        &self,
        receiver: Value,
        key: &Key<'a>,
        site: (usize, Option<usize>),
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        let (at, _) = site;
        let Some(index) = self.index.as_ref() else {
            return (Value::UNKNOWN, false);
        };
        if receiver.kind == Kind::Proxy {
            return self.proxy_property_get(receiver, Some(key), at, targets);
        }
        if let PropertyLookup::Known(Descriptor::Accessor {
            get: Some(getter), ..
        }) = index.source_property_descriptor_at(receiver, key, site, class, masks)
            && matches!(
                self.callable_value(index.values[getter], 0),
                CallableProof::Source { is_class: true, .. }
            )
        {
            return (Value::UNKNOWN, true);
        }
        index.ordinary_source_property_get_at(receiver, key, site, class, masks, targets)
    }
    fn proxy_property_get(
        &self,
        proxy: Value,
        key: Option<&Key<'a>>,
        at: usize,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        let Some(index) = self.index.as_ref() else {
            return (Value::UNKNOWN, false);
        };
        let Some((target, handler)) = index.proxy_operands(proxy) else {
            return (Value::UNKNOWN, false);
        };
        let trap_key = Key::Name(Cow::Borrowed("get"));
        // Supported proxy construction already excludes another Proxy handler.
        // This is the same descriptor/readiness proof as any ordinary Get.
        let (trap, abrupt) = self.source_property_get(handler, &trap_key, at, None, None, targets);
        if abrupt {
            return (Value::UNKNOWN, true);
        }
        let missing = trap.kind.is_nullish()
            || trap.kind == Kind::Unknown
                && index.lookup_with_absence(handler, &trap_key, false, at).1;
        if missing {
            return key
                .map(|key| index.ordinary_source_property_get(target, key, at, None, None, targets))
                .unwrap_or((Value::UNKNOWN, false));
        }
        self.source_method_result(trap, at, targets)
    }
    /// Existing bounded normal-return proof shared by source implicit methods.
    /// It records the actual source invocation but never unwraps bound/deferred
    /// returns or certifies normal completion for an unsupported body.
    fn source_method_result(
        &self,
        method: Value,
        at: usize,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        let Some(index) = self.index.as_ref() else {
            return (Value::UNKNOWN, false);
        };
        match self.callable_value(method, 0) {
            CallableProof::Source {
                declaration,
                is_class: false,
                bound,
                ..
            } => {
                // The real trap is invoked even if its return later violates
                // a protocol requirement. Do not unwrap deferred/bound calls.
                targets.push(declaration);
                if bound
                    || !matches!(
                        source_function(declaration),
                        Some(Function::Ordinary | Function::Arrow)
                    )
                {
                    return (Value::UNKNOWN, false);
                }
                match index
                    .node_id(declaration)
                    .and_then(|id| index.getter_returns.get(&id))
                {
                    Some(GetterReturn::Undefined) => (
                        Value {
                            kind: Kind::Undefined,
                            root: None,
                        },
                        false,
                    ),
                    Some(GetterReturn::Abrupt) => (Value::UNKNOWN, true),
                    Some(GetterReturn::Value(value))
                        if index.constant_return_ready(*value, declaration.start_byte(), at) =>
                    {
                        (index.values[*value], false)
                    }
                    _ => (Value::UNKNOWN, false),
                }
            }
            CallableProof::NonCallable | CallableProof::Source { is_class: true, .. } => {
                (Value::UNKNOWN, true)
            }
            CallableProof::Intrinsic(_) | CallableProof::Unknown => (Value::UNKNOWN, false),
        }
    }
    fn source_property_has(
        &self,
        receiver: Value,
        key: Option<&Key<'a>>,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Option<bool>, bool) {
        let Some(index) = self.index.as_ref() else {
            return (None, false);
        };
        if receiver.kind == Kind::Proxy {
            let Some((target, handler)) = index.proxy_operands(receiver) else {
                return (None, false);
            };
            let trap_key = Key::Name(Cow::Borrowed("has"));
            let (method, abrupt) =
                self.source_property_get(handler, &trap_key, at, None, None, targets);
            if abrupt {
                return (None, true);
            }
            let missing = method.kind.is_nullish()
                || method.kind == Kind::Unknown
                    && index.lookup_with_absence(handler, &trap_key, false, at).1;
            if missing {
                // Constructor proof excludes another Proxy target. Ordinary
                // HasProperty tests descriptors without invoking their getters.
                return self.source_property_has(target, key, at, None, None, targets);
            }
            let (returned, abrupt) = self.source_method_result(method, at, targets);
            return (index.literal_truthiness(returned), abrupt);
        }
        let Some(key) = key else {
            return (None, false);
        };
        let present = match index.source_property_descriptor(receiver, key, at, class, masks) {
            PropertyLookup::Known(_) => Some(true),
            PropertyLookup::Fallback(value) => {
                let (value, absent) = index.lookup_with_absence(value, key, false, at);
                if absent {
                    Some(false)
                } else if value.kind != Kind::Unknown {
                    Some(true)
                } else {
                    None
                }
            }
            // Class masks may deliberately withhold a descriptor; a generic
            // prototype lookup must not override that uncertainty.
            PropertyLookup::Unknown
                if class.is_none() && index.lookup_with_absence(receiver, key, false, at).1 =>
            {
                Some(false)
            }
            PropertyLookup::Unknown => None,
        };
        (present, false)
    }
    /// Binary effects use the actual key (Has) or receiver (HasInstance) for
    /// the common class/mask authority. No second source selection is performed.
    pub(crate) fn reference_effect_operand(effect: ReferenceEffect<'a>) -> Option<Node<'a>> {
        effect.site.child_by_field_name(match effect.operation {
            ReferenceOperation::Has => "left",
            ReferenceOperation::HasInstance => "right",
            _ => return None,
        })
    }
    pub(crate) fn binary_reference_targets(
        &self,
        effect: ReferenceEffect<'a>,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(effect.site) else {
            return Vec::new();
        };
        let Some(right) = effect.site.child_by_field_name("right") else {
            return Vec::new();
        };
        let receiver = index.value(right);
        // Both binary protocols require an Object RHS before their implicit
        // key conversion/GetMethod. Unknown object capability stays unresolved.
        if index.coercion_value_return(receiver) != CoercionReturn::Object {
            return Vec::new();
        }
        let mut targets = Vec::new();
        let (method, abrupt) = match effect.operation {
            ReferenceOperation::Has => {
                let Some(key) = effect.site.child_by_field_name("left") else {
                    return targets;
                };
                if key.kind() == "private_property_identifier" {
                    return targets;
                }
                let (conversions, outcome) =
                    self.primitive_effects(index.value(key), at, true, class);
                targets.extend(conversions);
                // ToPropertyKey accepts Symbol. Only proven failure prevents
                // HasProperty; an unknown conversion retains possible hooks.
                if outcome == CoercionReturn::Abrupt {
                    return targets;
                }
                let key = index.expression_key(key);
                self.source_property_has(receiver, key.as_ref(), at, None, None, &mut targets);
                // The common Has operation already records its actual method.
                (Value::UNKNOWN, false)
            }
            ReferenceOperation::HasInstance => {
                let masks = class.and_then(|(_, masks)| masks);
                let class = class.and_then(|(class, _)| index.node_id(class));
                self.source_property_get(
                    receiver,
                    &Key::Symbol("hasInstance"),
                    at,
                    class,
                    masks,
                    &mut targets,
                )
            }
            _ => return targets,
        };
        if !abrupt
            && let CallableProof::Source {
                declaration,
                is_class: false,
                ..
            } = self.callable_value(method, 0)
        {
            targets.push(declaration);
        }
        // Absent/nullish Has delegates to ordinary HasProperty, which does not
        // invoke target getters. Default @@hasInstance does not call a source
        // constructor. Invalid/unknown methods establish neither delegation.
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    fn collect_reference_effects(&mut self) {
        let Some(index) = self.index.as_ref() else {
            return;
        };
        for (at, record) in index.nodes.iter().enumerate() {
            let site = record.node;
            if site.kind() == "binary_expression" && !site.has_error() {
                let operation = site.child_by_field_name("operator").and_then(|operator| {
                    match operator.kind() {
                        "in" if site
                            .child_by_field_name("left")
                            .is_some_and(|left| left.kind() != "private_property_identifier") =>
                        {
                            Some(ReferenceOperation::Has)
                        }
                        "instanceof" => Some(ReferenceOperation::HasInstance),
                        _ => None,
                    }
                });
                if let Some(operation) = operation {
                    self.reference_effects.push(ReferenceEffect {
                        site,
                        target: None,
                        operation,
                    });
                }
                continue;
            }
            if !matches!(site.kind(), "member_expression" | "subscript_expression")
                || site.has_error()
            {
                continue;
            }
            let mut parent = site.parent();
            // Use the common transparent-wrapper authority to find the actual
            // reference consumer. In particular, (proxy.key) is still the LHS
            // of assignment/delete rather than a separate property Get.
            for _ in 0..64 {
                let Some(wrapper) = parent else {
                    break;
                };
                let inner = crate::ecmascript_receivers::unparen(wrapper);
                if inner.id() == wrapper.id() {
                    break;
                }
                if inner.id() != site.id() {
                    parent = None;
                    break;
                }
                parent = wrapper.parent();
            }
            if parent.is_none()
                || parent.is_some_and(|node| {
                    crate::ecmascript_receivers::unparen(node).id() != node.id()
                })
            {
                continue;
            }
            let left = parent.is_some_and(|parent| {
                parent.child_by_field_name("left").is_some_and(|left| {
                    crate::ecmascript_receivers::unparen(left).id() == site.id()
                })
            });
            let assignment_lhs =
                left && parent.is_some_and(|parent| parent.kind() == "assignment_expression");
            // A member appearing in a pattern or a loop LHS is a write
            // reference, not a Get. This batch leaves those conditional stores
            // unresolved. Default RHSs and computed pattern keys remain reads.
            if parent.is_some_and(|parent| {
                matches!(parent.kind(), "array_pattern" | "rest_pattern")
                    || parent.kind() == "pair_pattern"
                        && parent.child_by_field_name("value").is_some_and(|value| {
                            crate::ecmascript_receivers::unparen(value).id() == site.id()
                        })
                    || left
                        && matches!(
                            parent.kind(),
                            "for_in_statement" | "assignment_pattern" | "object_assignment_pattern"
                        )
            }) {
                continue;
            }

            // Native builtin *value* projection excludes an assignment LHS;
            // this inventory records the reference operation itself instead.
            if !runtime_value(site) && !assignment_lhs {
                continue;
            }
            let Some(object) = site.child_by_field_name("object") else {
                continue;
            };
            let proxy = index.value(object);
            let Some((target, handler)) = index.proxy_operands(proxy) else {
                continue;
            };
            // Compound/update completion requires a separate Get/coercion/Set
            // proof. Do not pretend that its Set necessarily follows the Get.
            if left
                && parent.is_some_and(|parent| parent.kind() == "augmented_assignment_expression")
                || parent.is_some_and(|parent| parent.kind() == "update_expression")
            {
                continue;
            }
            let operation = if parent.is_some_and(|parent| {
                parent.kind() == "unary_expression"
                    && parent
                        .child(0)
                        .is_some_and(|token| token.kind() == "delete")
            }) {
                ReferenceOperation::Delete
            } else if left && parent.is_some_and(|parent| parent.kind() == "assignment_expression")
            {
                ReferenceOperation::Set
            } else {
                ReferenceOperation::Get
            };
            let mut targets = Vec::new();
            if operation == ReferenceOperation::Get {
                let key = index.member_key(site);
                self.proxy_property_get(proxy, key.as_ref(), at, &mut targets);
            } else {
                let trap_key = Key::Name(Cow::Borrowed(match operation {
                    ReferenceOperation::Get => "get",
                    ReferenceOperation::Set => "set",
                    ReferenceOperation::Delete => "deleteProperty",
                    ReferenceOperation::Has | ReferenceOperation::HasInstance => continue,
                }));
                let (trap, abrupt) =
                    self.source_property_get(handler, &trap_key, at, None, None, &mut targets);
                let missing = trap.kind.is_nullish()
                    || trap.kind == Kind::Unknown
                        && index.lookup_with_absence(handler, &trap_key, false, at).1;
                if !abrupt {
                    if missing {
                        // Ordinary deletion invokes neither getter nor setter.
                        // The target is not another proxy in this bounded subset.
                        if operation != ReferenceOperation::Delete
                            && let Some(key) = index.member_key(site)
                            && let PropertyLookup::Known(Descriptor::Accessor { get, set, .. }) =
                                index.property(target, &key, at, false)
                            && let Some(accessor) = match operation {
                                ReferenceOperation::Get => get,
                                ReferenceOperation::Set => set,
                                ReferenceOperation::Delete
                                | ReferenceOperation::Has
                                | ReferenceOperation::HasInstance => None,
                            }
                        {
                            self.source_accessor_target(accessor, &mut targets);
                        }
                    } else if let CallableProof::Source {
                        declaration,
                        is_class: false,
                        ..
                    } = self.callable_value(trap, 0)
                    {
                        targets.push(declaration);
                    }
                    // Unknown/noncallable traps do not establish delegation. An
                    // intrinsic trap has no source body endpoint in this inventory.
                }
            }
            targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
            targets.dedup_by_key(|node| node.id());
            self.reference_effects
                .extend(targets.into_iter().map(|target| ReferenceEffect {
                    site,
                    target: Some(target),
                    operation,
                }));
        }
        self.reference_effects.sort_by_key(|effect| {
            (
                effect.site.start_byte(),
                effect.operation,
                effect.target.map_or(0, |target| target.start_byte()),
            )
        });
    }
    fn collect_accessor_effects(&mut self) {
        let Some(index) = self.index.as_ref() else {
            return;
        };
        let mut seen = HashSet::new();
        for (at, record) in index.nodes.iter().enumerate() {
            let node = record.node;
            if !matches!(node.kind(), "member_expression" | "subscript_expression") {
                continue;
            }
            let (Some(object), Some(key)) =
                (node.child_by_field_name("object"), index.member_key(node))
            else {
                continue;
            };
            if let PropertyLookup::Known(Descriptor::Accessor { get, set, .. }) =
                index.property(index.value(object), &key, at, false)
            {
                let (read, write) = accessor_operations(node);
                for (kind, target) in [
                    (AccessorKind::Get, read.then_some(get).flatten()),
                    (AccessorKind::Set, write.then_some(set).flatten()),
                ] {
                    if let Some(target) = target
                        && seen.insert((node.id(), target, kind))
                    {
                        self.effects.push(AccessorEffect {
                            site: node,
                            target: index.nodes[target].node,
                            kind,
                        });
                    }
                }
            }
        }
        index.object_pattern_effects(&mut self.effects, &mut seen);
        self.effects.sort_by_key(|effect| {
            (
                effect.site.start_byte(),
                match effect.kind {
                    AccessorKind::Get => 0,
                    AccessorKind::Set => 1,
                },
                effect.target.start_byte(),
            )
        });
    }
}

impl<'a, 'v> Index<'a, 'v> {
    fn source_class_base(&self, class: usize) -> Option<usize> {
        let source = self.slots.get(&Root::Node(class))?.prototype?;
        match self.values[source] {
            Value {
                kind: Kind::Function(Function::Class),
                root: Some(Root::Node(base)),
            } => Some(base),
            _ => None,
        }
    }
    fn class_descriptor(
        &self,
        class: usize,
        key: &Key<'a>,
        static_: bool,
        at: usize,
    ) -> PropertyLookup {
        let root = if static_ {
            Root::Node(class)
        } else {
            let super_reference = self.nodes[at]
                .node
                .child_by_field_name("object")
                .is_some_and(|object| object.kind() == "super");
            if !super_reference {
                let mut owner = class;
                let mut visited = HashSet::new();
                for _ in 0..32 {
                    if !visited.insert(owner) {
                        return PropertyLookup::Unknown;
                    }
                    if let Some(fields) = self.slots.get(&Root::InstanceFields(owner)) {
                        if let Some(&descriptor) = fields.known.get(key) {
                            // Base instance fields can shadow derived prototype
                            // getters. Their initialized values additionally
                            // need constructor-flow proof, outside this lookup.
                            return if owner == class {
                                PropertyLookup::Known(descriptor)
                            } else {
                                PropertyLookup::Unknown
                            };
                        }
                        if fields.opaque {
                            return PropertyLookup::Unknown;
                        }
                    }
                    if matches!(key, Key::Private(_)) {
                        break;
                    }
                    let Some(base) = self.source_class_base(owner) else {
                        break;
                    };
                    owner = base;
                    if visited.len() == 32 {
                        return PropertyLookup::Unknown;
                    }
                }
            }
            Root::FunctionPrototype(class)
        };
        self.property(
            Value {
                kind: Kind::Unknown,
                root: Some(root),
            },
            key,
            at,
            false,
        )
    }
}

impl<'a, 'v> SourceFacts<'a, 'v> {
    pub(crate) fn source_class_base(&self, class: Node<'a>) -> Option<Node<'a>> {
        let index = self.index.as_ref()?;
        Some(index.nodes[index.source_class_base(index.node_id(class)?)?].node)
    }
    pub(crate) fn public_property_name(&self, member: Node<'a>) -> Option<Cow<'a, str>> {
        match self.index.as_ref()?.member_key(member)? {
            Key::Name(name) => Some(name),
            Key::Private(_) | Key::Symbol(_) | Key::UniqueSymbol(_) => None,
        }
    }
    pub(crate) fn field_write_name(&self, member: Node<'a>) -> Option<Cow<'a, str>> {
        match self.index.as_ref()?.member_key(member)? {
            Key::Name(name) | Key::Private(name) => Some(name),
            Key::Symbol(_) | Key::UniqueSymbol(_) => None,
        }
    }
    pub(crate) fn class_property(
        &self,
        class: Node<'_>,
        property: &str,
        static_: bool,
        site: Node<'_>,
    ) -> CallableProof<'a> {
        let Some(index) = self.index.as_ref() else {
            return CallableProof::Unknown;
        };
        let (Some(class), Some(at)) = (index.node_id(class), index.node_id(site)) else {
            return CallableProof::Unknown;
        };
        let key = Key::Name(Cow::Borrowed(property));
        match index.class_descriptor(class, &key, static_, at) {
            PropertyLookup::Known(descriptor) => {
                self.callable_value(index.descriptor_value(descriptor), 0)
            }
            PropertyLookup::Fallback(mut value) => {
                // A proved source class prototype is an ordinary object (the
                // same fallback used by coercion Get). Private keys do not
                // become public names merely because their spelling matches.
                if matches!(value.root, Some(Root::FunctionPrototype(_))) {
                    value.kind = Kind::Object;
                } else if static_ && let Some(Root::Node(owner)) = value.root {
                    value = index.values[owner];
                }
                let (value, absent) = index.lookup_with_absence(value, &key, false, at);
                if absent {
                    CallableProof::NonCallable
                } else {
                    self.callable_value(value, 0)
                }
            }
            PropertyLookup::Unknown => CallableProof::Unknown,
        }
    }
    pub(crate) fn function_property(
        &self,
        declaration: Node<'_>,
        property: &str,
        site: Node<'_>,
    ) -> CallableProof<'a> {
        let Some(index) = self.index.as_ref() else {
            return CallableProof::Unknown;
        };
        let Some(at) = index.node_id(site) else {
            return CallableProof::Unknown;
        };
        let value = index.lookup(
            index.value(declaration),
            &Key::Name(Cow::Borrowed(property)),
            false,
            at,
        );
        self.callable_value(value, 0)
    }
    pub(crate) fn class_accessor_effects(
        &self,
        class: Node<'_>,
        reference: Node<'a>,
        static_: bool,
        masks: Option<&HashMap<String, FieldMask>>,
    ) -> impl Iterator<Item = AccessorEffect<'a>> {
        let mut effects = [None, None];
        if let Some(index) = self.index.as_ref()
            && let (Some(class), Some(at), Some(key)) = (
                index.node_id(class),
                index.node_id(reference),
                index.member_key(reference),
            )
            && let PropertyLookup::Known(Descriptor::Accessor { get, set, .. }) = if static_
                || reference
                    .child_by_field_name("object")
                    .is_some_and(|object| object.kind() == "super")
            {
                index.class_descriptor(class, &key, static_, at)
            } else {
                let (_, write) = accessor_operations(reference);
                // The current store has not defined an own data property
                // before an inherited setter is selected. Keep class masks,
                // without consuming that store's speculative own-data write.
                let receiver = if write {
                    Value::UNKNOWN
                } else {
                    index.child_value(reference, "object")
                };
                index.coercion_property(receiver, &key, at, Some(class), masks)
            }
        {
            let (read, write) = accessor_operations(reference);
            if read && let Some(getter) = get {
                effects[0] = Some(AccessorEffect {
                    site: reference,
                    target: index.nodes[getter].node,
                    kind: AccessorKind::Get,
                });
            }
            if write && let Some(setter) = set {
                effects[1] = Some(AccessorEffect {
                    site: reference,
                    target: index.nodes[setter].node,
                    kind: AccessorKind::Set,
                });
            }
        }
        effects.into_iter().flatten()
    }
}

impl<'a, 'v> Index<'a, 'v> {
    /// Object binding/assignment patterns perform ordinary public property Gets.
    /// Reuse the canonical descriptor roots; unknown keys enumerate candidates,
    /// while a nested pattern requires an actually resolved component value.
    fn object_pattern_effects(
        &self,
        effects: &mut Vec<AccessorEffect<'a>>,
        seen: &mut HashSet<(usize, usize, AccessorKind)>,
    ) {
        for record in &self.nodes {
            let node = record.node;
            let (pattern, value) = match node.kind() {
                "variable_declarator" => (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("value"),
                ),
                "assignment_expression" => (
                    node.child_by_field_name("left"),
                    node.child_by_field_name("right"),
                ),
                _ => continue,
            };
            let (Some(pattern), Some(value)) = (pattern, value) else {
                continue;
            };
            if pattern.kind() != "object_pattern" {
                continue;
            }
            let mut pending = vec![(pattern, self.value(value), 0usize)];
            while let Some((pattern, receiver, depth)) = pending.pop() {
                if depth > MAX_DEPTH {
                    continue;
                }
                let mut cursor = pattern.walk();
                for entry in pattern.named_children(&mut cursor) {
                    let (key, mut target) = match entry.kind() {
                        "pair_pattern" => (
                            entry.child_by_field_name("key"),
                            entry.child_by_field_name("value"),
                        ),
                        "object_assignment_pattern" => (
                            entry.child_by_field_name("left"),
                            entry.child_by_field_name("left"),
                        ),
                        "shorthand_property_identifier_pattern" => (Some(entry), Some(entry)),
                        // Rest uses CopyDataProperties/own enumerable keys. It is
                        // deliberately not treated as an ordinary named Get.
                        _ => continue,
                    };
                    let Some(site) = key else {
                        continue;
                    };
                    let Some(at) = self.node_id(site) else {
                        continue;
                    };
                    let keys = self
                        .static_key(site)
                        .filter(|key| !matches!(key, Key::Private(_)));
                    let Some(key) = keys else {
                        for key in self.getter_keys(receiver) {
                            if let PropertyLookup::Known(Descriptor::Accessor {
                                get: Some(getter),
                                ..
                            }) = self.property(receiver, &key, at, false)
                                && seen.insert((site.id(), getter, AccessorKind::Get))
                            {
                                effects.push(AccessorEffect {
                                    site,
                                    target: self.nodes[getter].node,
                                    kind: AccessorKind::Get,
                                });
                            }
                        }
                        continue;
                    };
                    let PropertyLookup::Known(descriptor) =
                        self.property(receiver, &key, at, false)
                    else {
                        continue;
                    };
                    if let Descriptor::Accessor {
                        get: Some(getter), ..
                    } = descriptor
                        && seen.insert((site.id(), getter, AccessorKind::Get))
                    {
                        effects.push(AccessorEffect {
                            site,
                            target: self.nodes[getter].node,
                            kind: AccessorKind::Get,
                        });
                    }
                    for _ in 0..32 {
                        if let Some(wrapper) = target.filter(|node| {
                            matches!(
                                node.kind(),
                                "assignment_pattern" | "object_assignment_pattern"
                            )
                        }) {
                            target = wrapper.child_by_field_name("left");
                        } else {
                            break;
                        }
                    }
                    if let Some(target) = target.filter(|target| target.kind() == "object_pattern")
                    {
                        pending.push((target, self.descriptor_value(descriptor), depth + 1));
                    }
                }
            }
        }
    }

    fn getter_keys(&self, mut value: Value) -> Vec<Key<'a>> {
        let mut keys = HashSet::new();
        let mut visited = HashSet::new();
        for _ in 0..32 {
            let Some(root) = value.root else {
                break;
            };
            if !visited.insert(root) {
                break;
            }
            let Some(slots) = self.slots.get(&root) else {
                break;
            };
            keys.extend(
                slots
                    .known
                    .iter()
                    .filter(|(key, descriptor)| {
                        !matches!(key, Key::Private(_))
                            && matches!(descriptor, Descriptor::Accessor { get: Some(_), .. })
                    })
                    .map(|(key, _)| key.clone()),
            );
            let Some(prototype) = slots.prototype else {
                break;
            };
            value = self.values[prototype];
        }
        keys.into_iter().collect()
    }
}

#[derive(Clone, Copy)]
enum ReceiverStringApi {
    ObjectTag,
    ObjectLocale,
    ArrayString,
}
fn receiver_string_api(api: StandardCallable) -> Option<ReceiverStringApi> {
    static POLICIES: OnceLock<HashMap<StandardCallable, ReceiverStringApi>> = OnceLock::new();
    POLICIES
        .get_or_init(|| {
            [
                ("Object.prototype.toString", ReceiverStringApi::ObjectTag),
                (
                    "Object.prototype.toLocaleString",
                    ReceiverStringApi::ObjectLocale,
                ),
                ("Array.prototype.toString", ReceiverStringApi::ArrayString),
            ]
            .into_iter()
            .filter_map(|(name, policy)| {
                StandardCallable::from_qualified_name(name).map(|api| (api, policy))
            })
            .collect()
        })
        .get(&api)
        .copied()
}

#[derive(Clone, Copy)]
enum NumericApi {
    ViewSet { bigint: bool },
    Notify,
    Wait,
}
#[derive(Clone, Copy)]
enum NumericConversion {
    Index,
    Number,
    BigInt,
    EitherNumeric,
}
fn numeric_api(api: StandardCallable) -> Option<NumericApi> {
    static POLICIES: OnceLock<HashMap<StandardCallable, NumericApi>> = OnceLock::new();
    POLICIES
        .get_or_init(|| {
            let mut policies = HashMap::new();
            for name in [
                "DataView.prototype.setInt8",
                "DataView.prototype.setUint8",
                "DataView.prototype.setInt16",
                "DataView.prototype.setUint16",
                "DataView.prototype.setInt32",
                "DataView.prototype.setUint32",
                "DataView.prototype.setFloat16",
                "DataView.prototype.setFloat32",
                "DataView.prototype.setFloat64",
            ] {
                if let Some(api) = StandardCallable::from_qualified_name(name) {
                    policies.insert(api, NumericApi::ViewSet { bigint: false });
                }
            }
            for name in [
                "DataView.prototype.setBigInt64",
                "DataView.prototype.setBigUint64",
            ] {
                if let Some(api) = StandardCallable::from_qualified_name(name) {
                    policies.insert(api, NumericApi::ViewSet { bigint: true });
                }
            }
            for (name, policy) in [
                ("Atomics.notify", NumericApi::Notify),
                ("Atomics.wait", NumericApi::Wait),
                ("Atomics.waitAsync", NumericApi::Wait),
            ] {
                if let Some(api) = StandardCallable::from_qualified_name(name) {
                    policies.insert(api, policy);
                }
            }
            policies
        })
        .get(&api)
        .copied()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CoercionReturn {
    /// Preserve a ready actual primitive for consumers that branch on its
    /// value. None retains the existing coarse primitive proof.
    Primitive(Option<Value>),
    Symbol(Option<Value>),
    Object,
    Unknown,
    Abrupt,
}
impl<'a, 'v> SourceFacts<'a, 'v> {
    /// Potential source calls selected by the intrinsic's implicit conversion.
    /// Return categories only prune impossible later hooks; no runtime value or
    /// successful completion is synthesized for an unknown source body.
    pub(crate) fn instance_constructor(&self, node: Node<'a>) -> bool {
        self.index
            .as_ref()
            .is_some_and(|index| index.instance_constructor(node))
    }
    pub(crate) fn coercion_receiver(
        &self,
        api: StandardCallable,
        call: Node<'a>,
    ) -> Option<Node<'a>> {
        if api.qualified_name() == "Object.groupBy" {
            return self.grouping_key_return(api, call);
        }
        if api.qualified_name() == "Date.prototype.toJSON" {
            return call
                .child_by_field_name("function")
                .map(crate::ecmascript_receivers::unparen)
                .and_then(|callee| callee.child_by_field_name("object"));
        }
        let index = self.index.as_ref()?;
        let arguments = index.arguments.get(&index.node_id(call)?)?;
        let argument = if matches!(
            api.qualified_name(),
            "Reflect.getOwnPropertyDescriptor" | "Reflect.defineProperty"
        ) {
            // The key is the conversion receiver; the Proxy target's class
            // cannot describe the key's implicit methods. A spread before it
            // leaves its effective position unresolved.
            if arguments
                .iter()
                .take(2)
                .any(|&argument| index.nodes[argument].node.kind() == "spread_element")
            {
                return None;
            }
            *arguments.get(1)?
        } else {
            *arguments.first()?
        };
        Some(index.nodes[argument].node)
    }
    /// The attributes operand has its own descriptor/getter class context;
    /// it is distinct from both the converted property key and Proxy handler.
    pub(crate) fn property_descriptor_receiver(
        &self,
        api: StandardCallable,
        call: Node<'a>,
    ) -> Option<Node<'a>> {
        if api.qualified_name() != "Reflect.defineProperty" {
            return None;
        }
        let index = self.index.as_ref()?;
        let args = index.arguments.get(&index.node_id(call)?)?;
        if args
            .iter()
            .take(3)
            .any(|&argument| index.nodes[argument].node.kind() == "spread_element")
        {
            return None;
        }
        Some(index.nodes[*args.get(2)?].node)
    }
    fn grouping_key_return(&self, api: StandardCallable, call: Node<'a>) -> Option<Node<'a>> {
        let callback = crate::ecmascript_standard_calls::callback_reference(api, call)?;
        let CallableProof::Source {
            declaration,
            is_class: false,
            bound: false,
            ..
        } = self.source_target(callback)
        else {
            return None;
        };
        if !matches!(
            source_function(declaration),
            Some(Function::Ordinary | Function::Arrow)
        ) {
            return None;
        }
        let index = self.index.as_ref()?;
        let &GetterReturn::Value(returned) =
            index.getter_returns.get(&index.node_id(declaration)?)?
        else {
            return None;
        };
        let at = index.node_id(call)?;
        index
            .constant_return_ready(returned, declaration.start_byte(), at)
            .then_some(index.nodes[returned].node)
    }
    /// Hooks of an actual builtin callback, separate from the written adapter's
    /// invocation and actuals. The selector supplies its proven target identity.
    pub(crate) fn builtin_callback_targets(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        receiver: Node<'a>,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        static ERROR_STRING: OnceLock<StandardCallable> = OnceLock::new();
        if api
            != *ERROR_STRING.get_or_init(|| {
                StandardCallable::from_qualified_name("Error.prototype.toString")
                    .expect("fixed ECMAScript catalog identity")
            })
        {
            return Vec::new();
        }
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(call) else {
            return Vec::new();
        };
        let receiver = index.value(receiver);
        let masks = class.and_then(|(_, masks)| masks);
        let class = class.and_then(|(class, _)| index.node_id(class));
        // Error.prototype.toString requires an Object before reading name;
        // this distinguishes a primitive Number from a boxed Number.
        if index.coercion_value_return(receiver) != CoercionReturn::Object {
            return Vec::new();
        }
        let mut targets = Vec::new();
        for name in ["name", "message"] {
            let (value, abrupt) = self.source_property_get(
                receiver,
                &Key::Name(Cow::Borrowed(name)),
                at,
                class,
                masks,
                &mut targets,
            );
            if abrupt {
                break;
            }
            // Undefined selects the specified default. Other primitive values
            // have no source conversion hook; null shares that hook-free path.
            if value.kind.is_nullish() {
                continue;
            }
            let (conversions, outcome) = self.primitive_effects(value, at, true, None);
            targets.extend(conversions);
            if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                break;
            }
            // Unknown completion retains possible later hooks; it is never a
            // proof of normal completion or of a default property value.
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    /// Source trap endpoints of Reflect internal operations on a proved
    /// noncallable Proxy. This does not model trap-result validation or native
    /// argument/result transfers.
    pub(crate) fn proxy_introspection_targets(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
        descriptor_class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let trap_name = match api.qualified_name() {
            "Reflect.getOwnPropertyDescriptor" => "getOwnPropertyDescriptor",
            "Reflect.getPrototypeOf" => "getPrototypeOf",
            "Reflect.isExtensible" => "isExtensible",
            "Reflect.ownKeys" => "ownKeys",
            "Reflect.defineProperty" => "defineProperty",
            "Reflect.setPrototypeOf" => "setPrototypeOf",
            "Reflect.preventExtensions" => "preventExtensions",
            _ => return Vec::new(),
        };
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(call) else {
            return Vec::new();
        };
        let args = index.arguments.get(&at).map(Vec::as_slice).unwrap_or(&[]);
        let definite = args
            .iter()
            .position(|&argument| index.nodes[argument].node.kind() == "spread_element")
            .unwrap_or(args.len());
        let required = match api.qualified_name() {
            "Reflect.defineProperty"
            | "Reflect.getOwnPropertyDescriptor"
            | "Reflect.setPrototypeOf" => 2,
            _ => 1,
        };
        if definite < args.len() && definite < required {
            // A spread at the key position does not prove either an effective
            // key or its absence. Do not invent its conversion or later hooks.
            return Vec::new();
        }
        // Trailing argument expansion cannot change already established
        // target/key positions. The unresolved suffix is not an expanded vector
        // or a normal-completion proof, and supplies no guessed operands.
        let unknown_attributes = api.qualified_name() == "Reflect.defineProperty"
            && definite < args.len()
            && definite < 3;
        let args = &args[..definite];
        let mutating = matches!(
            api.qualified_name(),
            "Reflect.defineProperty" | "Reflect.setPrototypeOf" | "Reflect.preventExtensions"
        );
        // The current selected operation's own conservative mutation cannot
        // invalidate its prerequisite Proxy identity. Other/merged mutations
        // remain active; no table entry is removed or rewritten.
        let Some((_, handler)) =
            index.proxy_operands_except(index.argument(args, 0), mutating.then_some(at))
        else {
            // The target must pass the Object prerequisite before key
            // conversion. Unknown/callable/revocable proxies remain unresolved.
            return Vec::new();
        };
        let mut targets = Vec::new();
        if matches!(
            api.qualified_name(),
            "Reflect.getOwnPropertyDescriptor" | "Reflect.defineProperty"
        ) {
            let (conversions, outcome) =
                self.primitive_effects(index.argument(args, 1), at, true, class);
            targets.extend(conversions);
            // ToPropertyKey accepts a Symbol primitive. Only a proved abrupt
            // conversion prevents the subsequent handler GetMethod.
            if outcome == CoercionReturn::Abrupt {
                return targets;
            }
        }
        // A known key still converts before ToPropertyDescriptor, even when
        // a spread leaves attributes unresolved. It is not a missing argument.
        if unknown_attributes {
            return targets;
        }
        if api.qualified_name() == "Reflect.setPrototypeOf" {
            let prototype = index.argument(args, 1);
            if prototype.kind != Kind::Null
                && matches!(
                    index.coercion_value_return(prototype),
                    CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_)
                )
            {
                return targets;
            }
        }
        if api.qualified_name() == "Reflect.defineProperty"
            && self.property_descriptor_abrupt(
                index.argument(args, 2),
                at,
                descriptor_class,
                &mut targets,
            )
        {
            return targets;
        }
        let (trap, abrupt) = self.source_property_get(
            handler,
            &Key::Name(Cow::Borrowed(trap_name)),
            at,
            None,
            None,
            &mut targets,
        );
        if !abrupt {
            if let CallableProof::Source {
                declaration,
                is_class: false,
                ..
            } = self.callable_value(trap, 0)
            {
                targets.push(declaration);
            }
            // Missing/nullish traps delegate to a nonproxy target's ordinary
            // internal operation, which invokes no source accessors here.
            // Invalid/unknown traps never establish that delegation. A trap's
            // later invalid result does not erase its potential invocation.
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    fn property_descriptor_abrupt(
        &self,
        attributes: Value,
        at: usize,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
        targets: &mut Vec<Node<'a>>,
    ) -> bool {
        let Some(index) = self.index.as_ref() else {
            return false;
        };
        if matches!(
            index.coercion_value_return(attributes),
            CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_)
        ) {
            return true;
        }
        let masks = class.and_then(|(_, masks)| masks);
        let class = class.and_then(|(class, _)| index.node_id(class));
        let mut data = false;
        let mut accessor = false;
        for name in [
            "enumerable",
            "configurable",
            "value",
            "writable",
            "get",
            "set",
        ] {
            let key = Key::Name(Cow::Borrowed(name));
            let (present, abrupt) =
                self.source_property_has(attributes, Some(&key), at, class, masks, targets);
            if abrupt {
                return true;
            }
            if present == Some(false) {
                continue;
            }
            let (value, abrupt) =
                self.source_property_get(attributes, &key, at, class, masks, targets);
            if abrupt {
                if present == Some(true) {
                    return true;
                }
                continue;
            }
            match name {
                "value" | "writable" => data |= present == Some(true),
                "get" | "set" => {
                    accessor |= present == Some(true);
                    if value.kind != Kind::Undefined
                        && matches!(self.callable_value(value, 0), CallableProof::NonCallable)
                    {
                        if present == Some(true) {
                            return true;
                        }
                        continue;
                    }
                    // A class function or intrinsic is callable for descriptor
                    // validation; this operation does not invoke that value.
                }
                _ => {}
            }
            // Enumerable/configurable/writable use ToBoolean, which invokes
            // no conversion methods, even for object-valued fields.
        }
        // Mixed descriptors throw only after all applicable field reads.
        data && accessor
    }
    pub(crate) fn coercion_targets(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(id) = index.node_id(call) else {
            return Vec::new();
        };
        if api.qualified_name() == "String.raw" {
            return self.string_raw_targets(id);
        }
        if api.qualified_name() == "Date.prototype.toJSON" {
            return self.date_json_targets(api, call, id, class);
        }
        if api.qualified_name() == "Object.groupBy" {
            return self
                .grouping_key_return(api, call)
                .map(|key| self.primitive_targets(index.value(key), id, true, class))
                .unwrap_or_default();
        }
        self.scalar_coercion_targets(api, call, 0, |_| class)
    }
    /// The existing first-argument scalar conversion policy, also used at a
    /// proved Function.call adapter's actual argument offset.
    pub(crate) fn scalar_coercion_targets<'m>(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        offset: usize,
        mut class_for: impl FnMut(
            Node<'a>,
        ) -> Option<(Node<'a>, Option<&'m HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(id) = index.node_id(call) else {
            return Vec::new();
        };
        let arguments = index.arguments.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        let arguments = arguments.get(offset..).unwrap_or(&[]);
        let string_hint = match api.qualified_name() {
            "parseInt" | "parseFloat" | "encodeURI" | "Error" | "String" => true,
            "escape" if call.kind() != "new_expression" => true,
            "isFinite" | "Number" | "Math.abs" => false,
            "Date" if call.kind() == "new_expression" && arguments.len() == 1 => false,
            _ => return Vec::new(),
        };
        let Some(&argument) = arguments.first() else {
            return Vec::new();
        };
        if index.nodes[argument].node.kind() == "spread_element" {
            return Vec::new();
        }
        let class = class_for(index.nodes[argument].node);
        let receiver = index.values[argument];
        // Date's single-argument constructor copies a Date internal slot before
        // considering ToPrimitive, even when its public hooks are replaced.
        if api.qualified_name() == "Date"
            && let Some(Root::Node(root)) = receiver.root
            && index.nodes[root].node.kind() == "new_expression"
            && index.nodes[root]
                .node
                .child_by_field_name("constructor")
                .is_some_and(|constructor| {
                    matches!(index.value(constructor).kind, Kind::Builtin(api) if api.qualified_name() == "Date")
                })
        {
            return Vec::new();
        }
        self.primitive_targets(receiver, id, string_hint, class)
    }
    /// Operator operand roles share the existing per-file inventory. Each
    /// returned site is the real operator expression, not a synthetic call.
    pub(crate) fn operator_coercion_operands(
        &self,
    ) -> impl Iterator<Item = (Node<'a>, Node<'a>)> + '_ {
        self.nodes()
            .filter(|node| match node.kind() {
                "unary_expression" => node
                    .child_by_field_name("operator")
                    .is_some_and(|operator| operator.kind() == "+"),
                "binary_expression" => node
                    .child_by_field_name("operator")
                    .is_some_and(|operator| matches!(operator.kind(), "+" | "==" | "!=")),
                "template_substitution" => node.parent().is_some_and(|template| {
                    // Tagged templates receive the actual substitution values;
                    // only untagged templates perform this implicit ToString.
                    template.kind() == "template_string"
                        && !template.parent().is_some_and(|parent| {
                            parent.kind() == "call_expression"
                                && parent
                                    .child_by_field_name("arguments")
                                    .is_some_and(|arguments| arguments.id() == template.id())
                        })
                }),
                _ => false,
            })
            .flat_map(|operator| {
                let operands = match operator.kind() {
                    "unary_expression" => [operator.child_by_field_name("argument"), None],
                    "template_substitution" => {
                        let mut cursor = operator.walk();
                        [
                            operator
                                .named_children(&mut cursor)
                                .find(|child| child.kind() != "comment"),
                            None,
                        ]
                    }
                    _ => [
                        operator.child_by_field_name("left"),
                        operator.child_by_field_name("right"),
                    ],
                };
                operands
                    .into_iter()
                    .flatten()
                    .map(move |operand| (operator, operand))
            })
    }
    pub(crate) fn operator_coercion_targets(
        &self,
        operator: Node<'a>,
        operand: Node<'a>,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(operator) else {
            return Vec::new();
        };
        if operator.kind() == "binary_expression"
            && operator
                .child_by_field_name("operator")
                .is_some_and(|operator| matches!(operator.kind(), "==" | "!="))
        {
            let other = ["left", "right"]
                .into_iter()
                .filter_map(|field| operator.child_by_field_name(field))
                .find(|other| other.id() != operand.id())
                .map(|other| index.value(other));
            // Abstract equality only converts an object against a nonnullish
            // primitive. An unknown opposite value may be such a primitive;
            // known object identity and nullish comparisons invoke no hooks.
            if other.is_none_or(|other| {
                other.kind.is_nullish()
                    || index.coercion_value_return(other) == CoercionReturn::Object
            }) {
                return Vec::new();
            }
        }
        // Unary plus uses the number hint. Addition and abstract equality use
        // the default hint; supported ordinary objects have the same fallback
        // order. Templates instead require the string hint. No concrete hint
        // value or successful completion is synthesized here.
        self.primitive_targets(
            index.value(operand),
            at,
            operator.kind() == "template_substitution",
            class,
        )
    }
    fn string_raw_targets(&self, at: usize) -> Vec<Node<'a>> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let args = index.arguments.get(&at).map(Vec::as_slice).unwrap_or(&[]);
        // Written arguments after a spread have no proved effective position.
        // Keep the definite prefix; raw-segment reads remain independent of the
        // unresolved substitution vector. No guessed slot or absence follows.
        let definite = args
            .iter()
            .position(|&argument| index.nodes[argument].node.kind() == "spread_element")
            .unwrap_or(args.len());
        let args = &args[..definite];
        let template = index.argument(args, 0);
        if template.kind.is_nullish() {
            return Vec::new();
        }
        let mut targets = Vec::new();
        let (raw, abrupt) = self.source_property_get(
            template,
            &Key::Name(Cow::Borrowed("raw")),
            at,
            None,
            None,
            &mut targets,
        );
        if abrupt || raw.kind.is_nullish() {
            return targets;
        }
        let (length, abrupt) = self.source_property_get(
            raw,
            &Key::Name(Cow::Borrowed("length")),
            at,
            None,
            None,
            &mut targets,
        );
        if abrupt {
            return targets;
        }
        let (conversions, outcome) = self.primitive_effects(length, at, false, None);
        targets.extend(conversions);
        if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
            return targets;
        }
        let Some(count) = index.raw_length(length) else {
            return targets;
        };
        if count == 0 {
            return targets;
        }
        let mut positions = index.finite_index_candidates(raw, count, None);
        // Only actual substitutions can expose source conversion hooks. Their
        // preceding raw read still happens even if its key has no source slot.
        positions.extend(
            args.iter()
                .skip(1)
                .enumerate()
                .map(|(position, _)| position as u64)
                .take_while(|position| *position < count - 1),
        );
        positions.sort_unstable();
        positions.dedup();
        for position in positions {
            let key = Key::Name(Cow::Owned(position.to_string()));
            let (segment, abrupt) =
                self.source_property_get(raw, &key, at, None, None, &mut targets);
            if abrupt {
                break;
            }
            let (conversions, outcome) = self.primitive_effects(segment, at, true, None);
            targets.extend(conversions);
            if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                break;
            }
            if position < count - 1
                && let Ok(argument) = usize::try_from(position + 1)
                && let Some(&argument) = args.get(argument)
            {
                let (conversions, outcome) =
                    self.primitive_effects(index.values[argument], at, true, None);
                targets.extend(conversions);
                if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                    break;
                }
            }
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    /// Date.toJSON is generic. Its Number-only nonfinite branch precedes
    /// even the Get of toISOString; other primitive types are not ToNumber'd.
    fn date_json_targets(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        at: usize,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(receiver) = self.coercion_receiver(api, call) else {
            return Vec::new();
        };
        let receiver = index.value(receiver);
        if receiver.kind.is_nullish() {
            return Vec::new();
        }
        let (mut targets, outcome) = self.primitive_effects(receiver, at, false, class);
        if outcome == CoercionReturn::Abrupt
            || matches!(outcome, CoercionReturn::Primitive(Some(value)) if index.number_nonfinite(value) == Some(true))
        {
            return targets;
        }
        let masks = class.and_then(|(_, masks)| masks);
        let class = class.and_then(|(class, _)| index.node_id(class));
        let (method, abrupt) = self.source_property_get(
            receiver,
            &Key::Name(Cow::Borrowed("toISOString")),
            at,
            class,
            masks,
            &mut targets,
        );
        if !abrupt {
            self.source_method_result(method, at, &mut targets);
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    /// Property delegation of these three receiver protocols shares actual Get
    /// and callable proof. It does not traverse array elements or coerce a
    /// delegated method's returned value merely because the API name is stringy.
    pub(crate) fn receiver_string_targets<'m>(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        adapted_receiver: Option<Node<'a>>,
        mut class_for: impl FnMut(
            Node<'a>,
        ) -> Option<(Node<'a>, Option<&'m HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let Some(policy) = receiver_string_api(api) else {
            return Vec::new();
        };
        if call.kind() == "new_expression" {
            return Vec::new();
        }
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(call) else {
            return Vec::new();
        };
        let receiver_node = adapted_receiver.or_else(|| {
            call.child_by_field_name("function")
                .map(crate::ecmascript_receivers::unparen)
                .and_then(|callee| callee.child_by_field_name("object"))
        });
        let receiver = receiver_node
            .map(|node| index.value(node))
            .unwrap_or(Value {
                kind: Kind::Undefined,
                root: None,
            });
        let class = receiver_node.and_then(&mut class_for);
        let class_id = class.and_then(|(class, _)| index.node_id(class));
        let masks = class.and_then(|(_, masks)| masks);
        let mut targets = Vec::new();
        self.receiver_string_result(policy, receiver, at, class_id, masks, &mut targets);
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    fn receiver_string_result(
        &self,
        mut policy: ReceiverStringApi,
        receiver: Value,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        let mut visited = 0u8;
        let mut unknown_call_path = false;
        loop {
            let bit = 1u8 << policy as u8;
            if visited & bit != 0 {
                return (Value::UNKNOWN, false);
            }
            visited |= bit;
            match policy {
                ReceiverStringApi::ObjectTag => {
                    let Some(tag) =
                        StandardCallable::from_qualified_name("Object.prototype.toString")
                    else {
                        return (Value::UNKNOWN, false);
                    };
                    let outcome =
                        self.coercion_intrinsic_return(tag, receiver, at, class, masks, targets);
                    return (
                        Value::UNKNOWN,
                        outcome == CoercionReturn::Abrupt && !unknown_call_path,
                    );
                }
                ReceiverStringApi::ObjectLocale | ReceiverStringApi::ArrayString => {
                    if receiver.kind.is_nullish() {
                        return (Value::UNKNOWN, !unknown_call_path);
                    }
                    let array = matches!(policy, ReceiverStringApi::ArrayString);
                    let key = Key::Name(Cow::Borrowed(if array { "join" } else { "toString" }));
                    let (method, abrupt) =
                        self.source_property_get(receiver, &key, at, class, masks, targets);
                    if abrupt {
                        return (Value::UNKNOWN, !unknown_call_path);
                    }
                    match self.callable_value(method, 0) {
                        CallableProof::Intrinsic(target) => {
                            let Some(next) = receiver_string_api(target) else {
                                return (Value::UNKNOWN, false);
                            };
                            policy = next;
                        }
                        CallableProof::Source { is_class: true, .. } => {
                            return (Value::UNKNOWN, !unknown_call_path);
                        }
                        CallableProof::NonCallable => {
                            if !array {
                                return (Value::UNKNOWN, !unknown_call_path);
                            }
                            policy = ReceiverStringApi::ObjectTag;
                        }
                        CallableProof::Unknown => {
                            if !array {
                                return (Value::UNKNOWN, false);
                            }
                            unknown_call_path = true;
                            policy = ReceiverStringApi::ObjectTag;
                        }
                        CallableProof::Source { .. } => {
                            return self.source_method_result(method, at, targets);
                        }
                    }
                }
            }
        }
    }
    /// Ordered source hooks over finite indexed source candidates, never a
    /// runtime-length traversal or a concatenated/result value model.
    pub(crate) fn array_element_string_targets<'m>(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        adapted_receiver: Option<Node<'a>>,
        offset: usize,
        mut class_for: impl FnMut(
            Node<'a>,
        ) -> Option<(Node<'a>, Option<&'m HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let locale = match api.qualified_name() {
            "Array.prototype.join" => false,
            "Array.prototype.toLocaleString" => true,
            _ => return Vec::new(),
        };
        if call.kind() == "new_expression" {
            return Vec::new();
        }
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(call) else {
            return Vec::new();
        };
        let receiver_node = adapted_receiver.or_else(|| {
            call.child_by_field_name("function")
                .map(crate::ecmascript_receivers::unparen)
                .and_then(|callee| callee.child_by_field_name("object"))
        });
        let receiver = receiver_node
            .map(|node| index.value(node))
            .unwrap_or(Value {
                kind: Kind::Undefined,
                root: None,
            });
        if receiver.kind.is_nullish() {
            return Vec::new();
        }
        let mut context = |value: Value| match value.root {
            Some(Root::Node(id)) => class_for(index.nodes[id].node),
            _ => None,
        };
        let class = context(receiver);
        let class_id = class.and_then(|(class, _)| index.node_id(class));
        let masks = class.and_then(|(_, masks)| masks);
        let mut targets = Vec::new();
        let (length, abrupt) = self.source_property_get_at(
            receiver,
            &Key::Name(Cow::Borrowed("length")),
            (at, Some(at)),
            class_id,
            masks,
            &mut targets,
        );
        if abrupt {
            return targets;
        }
        let (effects, outcome) = self.primitive_effects(length, at, false, context(length));
        targets.extend(effects);
        if index.numeric_conversion_abrupt(outcome, NumericConversion::Number) {
            return targets;
        }
        let count = match outcome {
            CoercionReturn::Primitive(Some(value)) => index.raw_length(value),
            _ => index.raw_length(length),
        };
        if !locale {
            let arguments = index.arguments.get(&at).map(Vec::as_slice).unwrap_or(&[]);
            let arguments = arguments.get(offset..).unwrap_or(&[]);
            if let Some(&argument) = arguments
                .first()
                .filter(|&&id| index.nodes[id].node.kind() != "spread_element")
            {
                let separator = index.values[argument];
                if separator.kind != Kind::Undefined {
                    let (effects, outcome) =
                        self.primitive_effects(separator, at, true, context(separator));
                    targets.extend(effects);
                    if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                        return targets;
                    }
                }
            }
        }
        let Some(count) = count else {
            return targets;
        };
        let mut positions = index.finite_index_candidates(receiver, count, class_id);
        positions.sort_unstable();
        positions.dedup();
        for position in positions {
            let (element, abrupt) = self.source_property_get_at(
                receiver,
                &Key::Name(Cow::Owned(position.to_string())),
                (at, Some(at)),
                class_id,
                masks,
                &mut targets,
            );
            if abrupt {
                break;
            }
            if element.kind.is_nullish() {
                continue;
            }
            let mut converted = element;
            if locale {
                let class = context(element);
                let element_class = class.and_then(|(class, _)| index.node_id(class));
                let element_masks = class.and_then(|(_, masks)| masks);
                let (method, abrupt) = self.source_property_get(
                    element,
                    &Key::Name(Cow::Borrowed("toLocaleString")),
                    at,
                    element_class,
                    element_masks,
                    &mut targets,
                );
                if abrupt {
                    break;
                }
                let (result, abrupt) =
                    if let CallableProof::Intrinsic(target) = self.callable_value(method, 0) {
                        if let Some(policy) = receiver_string_api(target) {
                            self.receiver_string_result(
                                policy,
                                element,
                                at,
                                element_class,
                                element_masks,
                                &mut targets,
                            )
                        } else {
                            let outcome = self.coercion_intrinsic_return(
                                target,
                                element,
                                at,
                                element_class,
                                element_masks,
                                &mut targets,
                            );
                            let result = if target.qualified_name() == "Object.prototype.valueOf"
                                && index.coercion_value_return(element) == CoercionReturn::Object
                            {
                                element
                            } else {
                                Value::UNKNOWN
                            };
                            (result, outcome == CoercionReturn::Abrupt)
                        }
                    } else {
                        self.source_method_result(method, at, &mut targets)
                    };
                if abrupt {
                    break;
                }
                converted = result;
            }
            let (effects, outcome) =
                self.primitive_effects(converted, at, true, context(converted));
            targets.extend(effects);
            if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                break;
            }
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    /// RegExp recognition and construction reuse the shared Get/conversion
    /// proofs. These are potential source hooks, not matching/runtime results.
    pub(crate) fn regexp_coercion_targets<'m>(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        adapted_receiver: Option<Node<'a>>,
        argument_offset: usize,
        mut class_for: impl FnMut(
            Node<'a>,
        ) -> Option<(Node<'a>, Option<&'m HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let name = api.qualified_name();
        let construction = name == "RegExp";
        let delegate = match name {
            "String.prototype.match" => Some("match"),
            "String.prototype.search" => Some("search"),
            "String.prototype.split" => Some("split"),
            "String.prototype.matchAll" => Some("matchAll"),
            _ => None,
        };
        let regexp_string = name == "RegExp.prototype.toString";
        if !construction
            && delegate.is_none()
            && !regexp_string
            && !matches!(
                name,
                "String.prototype.includes"
                    | "String.prototype.startsWith"
                    | "String.prototype.endsWith"
            )
        {
            return Vec::new();
        }
        if !construction && call.kind() == "new_expression" {
            return Vec::new();
        }
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(call) else {
            return Vec::new();
        };
        let arguments = index.arguments.get(&at).map(Vec::as_slice).unwrap_or(&[]);
        let arguments = arguments.get(argument_offset..).unwrap_or(&[]);
        let definite = arguments
            .iter()
            .position(|&id| index.nodes[id].node.kind() == "spread_element")
            .unwrap_or(arguments.len());
        let argument = |position| {
            if position < definite {
                index.argument(arguments, position)
            } else if definite == arguments.len() {
                Value {
                    kind: Kind::Undefined,
                    root: None,
                }
            } else {
                Value::UNKNOWN
            }
        };
        let mut context = |value: Value| match value.root {
            Some(Root::Node(id)) => class_for(index.nodes[id].node),
            _ => None,
        };
        let mut targets = Vec::new();
        if delegate.is_some() || regexp_string {
            let receiver = adapted_receiver.or_else(|| {
                call.child_by_field_name("function")
                    .map(crate::ecmascript_receivers::unparen)
                    .and_then(|callee| callee.child_by_field_name("object"))
            });
            let receiver = receiver
                .map(|receiver| index.value(receiver))
                .unwrap_or(Value {
                    kind: Kind::Undefined,
                    root: None,
                });
            if receiver.kind.is_nullish() {
                return targets;
            }
            if regexp_string {
                if matches!(
                    index.coercion_value_return(receiver),
                    CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_)
                ) {
                    return targets;
                }
                let class = context(receiver);
                for property in ["source", "flags"] {
                    let (value, abrupt) = self.source_property_get(
                        receiver,
                        &Key::Name(Cow::Borrowed(property)),
                        at,
                        class.and_then(|(class, _)| index.node_id(class)),
                        class.and_then(|(_, masks)| masks),
                        &mut targets,
                    );
                    if abrupt {
                        break;
                    }
                    let (effects, outcome) =
                        self.primitive_effects(value, at, true, context(value));
                    targets.extend(effects);
                    // Unlike construction, source conversion precedes flags Get.
                    if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                        break;
                    }
                }
            } else if let Some(symbol) = delegate {
                let pattern = argument(0);
                let class = context(pattern);
                let class_id = class.and_then(|(class, _)| index.node_id(class));
                let masks = class.and_then(|(_, masks)| masks);
                if symbol == "matchAll" && !pattern.kind.is_nullish() {
                    let (regexp, abrupt) = self.is_regexp(pattern, at, class, &mut targets);
                    if abrupt {
                        return targets;
                    }
                    if regexp != Some(false) {
                        let valid = if let Some(global) = index.literal_regexp_global(pattern, at) {
                            Some(global)
                        } else {
                            let (flags, abrupt) = self.source_property_get(
                                pattern,
                                &Key::Name(Cow::Borrowed("flags")),
                                at,
                                class_id,
                                masks,
                                &mut targets,
                            );
                            if abrupt || flags.kind.is_nullish() {
                                Some(false)
                            } else {
                                let (effects, outcome) =
                                    self.primitive_effects(flags, at, true, context(flags));
                                targets.extend(effects);
                                match outcome {
                                    CoercionReturn::Abrupt | CoercionReturn::Symbol(_) => {
                                        Some(false)
                                    }
                                    CoercionReturn::Primitive(Some(value)) => {
                                        index.string_contains_global(value)
                                    }
                                    _ => None,
                                }
                            }
                        };
                        // Failed validation only eliminates the IsRegExp=true
                        // path; an unknown matcher retains its false alternative.
                        if regexp == Some(true) && valid == Some(false) {
                            return targets;
                        }
                    }
                }
                let mut fallback = true;
                if !pattern.kind.is_nullish() {
                    let key = Key::Symbol(symbol);
                    let (method, abrupt) =
                        self.source_property_get(pattern, &key, at, class_id, masks, &mut targets);
                    if abrupt {
                        return targets;
                    }
                    if !method.kind.is_nullish() {
                        match self.callable_value(method, 0) {
                            CallableProof::Unknown => {}
                            _ => {
                                self.source_method_result(method, at, &mut targets);
                                fallback = false;
                            }
                        }
                    }
                }
                if fallback {
                    let (effects, outcome) =
                        self.primitive_effects(receiver, at, true, context(receiver));
                    targets.extend(effects);
                    if !matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                        let mut convert_pattern = true;
                        if symbol == "split" && (definite > 1 || definite == arguments.len()) {
                            let limit = argument(1);
                            let (effects, outcome) =
                                self.primitive_effects(limit, at, false, context(limit));
                            targets.extend(effects);
                            convert_pattern = !index
                                .numeric_conversion_abrupt(outcome, NumericConversion::Number);
                        }
                        if convert_pattern {
                            let (effects, _) =
                                self.primitive_effects(pattern, at, true, context(pattern));
                            targets.extend(effects);
                        }
                    }
                }
            }
            targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
            targets.dedup_by_key(|node| node.id());
            return targets;
        }

        if !construction {
            let receiver = adapted_receiver.or_else(|| {
                call.child_by_field_name("function")
                    .map(crate::ecmascript_receivers::unparen)
                    .and_then(|callee| callee.child_by_field_name("object"))
            });
            let receiver = receiver
                .map(|receiver| index.value(receiver))
                .unwrap_or(Value {
                    kind: Kind::Undefined,
                    root: None,
                });
            if receiver.kind.is_nullish() {
                return targets;
            }
            let (effects, outcome) = self.primitive_effects(receiver, at, true, context(receiver));
            targets.extend(effects);
            if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                return targets;
            }
        }
        // A spread at argument zero supplies no definite search/pattern operand.
        if definite == 0 && !arguments.is_empty() {
            return targets;
        }
        let pattern = argument(0);
        let (regexp, abrupt) = self.is_regexp(pattern, at, context(pattern), &mut targets);
        if abrupt {
            return targets;
        }
        if !construction {
            if regexp == Some(true) {
                return targets;
            }
            let (effects, outcome) = self.primitive_effects(pattern, at, true, context(pattern));
            targets.extend(effects);
            if !matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_))
                && (definite > 1 || definite == arguments.len())
            {
                let position = argument(1);
                let (effects, _) = self.primitive_effects(position, at, false, context(position));
                targets.extend(effects);
            }
        } else {
            let flags = argument(1);
            let flags_undefined = flags.kind == Kind::Undefined;
            let flags_unknown = flags.kind == Kind::Unknown;
            let mut regexlike_possible = regexp != Some(false);
            let mut pattern_flags_possible = flags_undefined || flags_unknown;
            if call.kind() != "new_expression"
                && regexp != Some(false)
                && (flags_undefined || flags_unknown)
            {
                let class = context(pattern);
                let (constructor, abrupt) = self.source_property_get(
                    pattern,
                    &Key::Name(Cow::Borrowed("constructor")),
                    at,
                    class.and_then(|(class, _)| index.node_id(class)),
                    class.and_then(|(_, masks)| masks),
                    &mut targets,
                );
                let closes_undefined =
                    abrupt || matches!(constructor.kind, Kind::Builtin(target) if target == api);
                if closes_undefined {
                    // Under undefined flags the true IsRegExp path either
                    // returns the input or throws before source/flags Gets.
                    pattern_flags_possible = false;
                    if flags_undefined {
                        regexlike_possible = false;
                        if regexp == Some(true) {
                            return targets;
                        }
                    }
                }
            }
            // Real RegExp internal slots are copied directly. Public source and
            // flags properties are only read from the ordinary regex-like path.
            let brand = index.regexp_brand(pattern);
            let mut branches = Vec::with_capacity(3);
            if brand == Some(true) {
                branches.push((
                    Value::UNKNOWN,
                    if flags_undefined {
                        Value::UNKNOWN
                    } else {
                        flags
                    },
                ));
            } else {
                if regexlike_possible {
                    let class = context(pattern);
                    let (source, abrupt) = self.source_property_get(
                        pattern,
                        &Key::Name(Cow::Borrowed("source")),
                        at,
                        class.and_then(|(class, _)| index.node_id(class)),
                        class.and_then(|(_, masks)| masks),
                        &mut targets,
                    );
                    if !abrupt {
                        // Unknown supplied flags have distinct defined and
                        // undefined paths. An abrupt pattern.flags Get only
                        // removes the latter, never the former's conversions.
                        if !flags_undefined {
                            branches.push((source, flags));
                        }
                        if pattern_flags_possible {
                            let (selected_flags, abrupt) = self.source_property_get(
                                pattern,
                                &Key::Name(Cow::Borrowed("flags")),
                                at,
                                class.and_then(|(class, _)| index.node_id(class)),
                                class.and_then(|(_, masks)| masks),
                                &mut targets,
                            );
                            if !abrupt {
                                branches.push((source, selected_flags));
                            }
                        }
                    }
                }
                if regexp != Some(true) {
                    branches.push((pattern, flags));
                }
            }
            for (source, flags) in branches {
                // Both property Gets precede RegExpInitialize's conversions.
                let (effects, outcome) = self.primitive_effects(source, at, true, context(source));
                targets.extend(effects);
                if matches!(outcome, CoercionReturn::Abrupt | CoercionReturn::Symbol(_)) {
                    continue;
                }
                let (effects, _) = self.primitive_effects(flags, at, true, context(flags));
                targets.extend(effects);
            }
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    fn is_regexp(
        &self,
        value: Value,
        at: usize,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Option<bool>, bool) {
        let Some(index) = self.index.as_ref() else {
            return (None, false);
        };
        if matches!(
            index.coercion_value_return(value),
            CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_)
        ) {
            return (Some(false), false);
        }
        let key = Key::Symbol("match");
        let class_id = class.and_then(|(class, _)| index.node_id(class));
        let masks = class.and_then(|(_, masks)| masks);
        let (matcher, abrupt) = self.source_property_get(value, &key, at, class_id, masks, targets);
        if abrupt {
            return (None, true);
        }
        let absent = matcher.kind == Kind::Unknown
            && value.kind != Kind::Proxy
            && matches!(index.source_property_descriptor(value, &key, at, class_id, masks), PropertyLookup::Fallback(fallback) if index.lookup_with_absence(fallback, &key, false, at).1);
        if matcher.kind == Kind::Undefined || absent {
            (index.regexp_brand(value), false)
        } else {
            (index.literal_truthiness(matcher), false)
        }
    }
    /// Ordered scalar conversions share the existing ToPrimitive authority.
    /// The caller supplies class proof for each actual operand independently.
    /// An adapter supplies its proved receiver and argument prefix offset;
    /// neither target identity nor expansion is inferred from source spelling.
    pub(crate) fn numeric_coercion_targets<'m>(
        &self,
        api: StandardCallable,
        call: Node<'a>,
        adapted_receiver: Option<Node<'a>>,
        argument_offset: usize,
        mut class_for: impl FnMut(
            Node<'a>,
        ) -> Option<(Node<'a>, Option<&'m HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        let Some(policy) = numeric_api(api) else {
            return Vec::new();
        };
        // These canonical methods have no [[Construct]] entry point.
        if call.kind() == "new_expression" {
            return Vec::new();
        }
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(call) else {
            return Vec::new();
        };
        let arguments = index.arguments.get(&at).map(Vec::as_slice).unwrap_or(&[]);
        let arguments = arguments.get(argument_offset..).unwrap_or(&[]);
        let definite = arguments
            .iter()
            .position(|&argument| index.nodes[argument].node.kind() == "spread_element")
            .unwrap_or(arguments.len());
        let argument = |position| {
            if position < definite {
                index.argument(arguments, position)
            } else if definite == arguments.len() {
                Value {
                    kind: Kind::Undefined,
                    root: None,
                }
            } else {
                Value::UNKNOWN
            }
        };
        let mut steps = [(0, NumericConversion::Number); 3];
        let step_count = match policy {
            NumericApi::ViewSet { bigint } => {
                let receiver = adapted_receiver.or_else(|| {
                    call.child_by_field_name("function")
                        .map(crate::ecmascript_receivers::unparen)
                        .and_then(|callee| callee.child_by_field_name("object"))
                });
                let receiver = match receiver {
                    Some(receiver) => match index.construction_operand(receiver, at) {
                        Ok(value) => value,
                        Err(()) => return Vec::new(),
                    },
                    None => Value {
                        kind: Kind::Undefined,
                        root: None,
                    },
                };
                if index.internal_brand(receiver, Proto::DataView) == Some(false) {
                    return Vec::new();
                }
                steps[0] = (0, NumericConversion::Index);
                steps[1] = (
                    1,
                    if bigint {
                        NumericConversion::BigInt
                    } else {
                        NumericConversion::Number
                    },
                );
                // littleEndian uses ToBoolean, with no primitive conversion.
                // Detachment/view bounds are checked only after these steps.
                2
            }
            NumericApi::Notify | NumericApi::Wait => {
                // A spread before the typed array does not identify later
                // argument positions; do not read through it by written index.
                if definite == 0 && !arguments.is_empty() {
                    return Vec::new();
                }
                let array = match arguments.first() {
                    Some(&array) => match index.construction_operand(index.nodes[array].node, at) {
                        Ok(value) => value,
                        Err(()) => return Vec::new(),
                    },
                    None => argument(0),
                };
                let element = index.waitable_array(array);
                if element == Some(None) {
                    return Vec::new();
                }
                if matches!(policy, NumericApi::Wait)
                    && index.typed_array_shared(array) == Some(false)
                {
                    return Vec::new();
                }
                steps[0] = (1, NumericConversion::Index);
                if matches!(policy, NumericApi::Notify) {
                    // Nonshared backing returns zero only AFTER count coercion.
                    steps[1] = (2, NumericConversion::Number);
                    2
                } else {
                    steps[1] = (
                        2,
                        match element {
                            Some(Some(true)) => NumericConversion::BigInt,
                            Some(Some(false)) => NumericConversion::Number,
                            _ => NumericConversion::EitherNumeric,
                        },
                    );
                    steps[2] = (3, NumericConversion::Number);
                    3
                }
            }
        };
        let mut targets = Vec::new();
        for &(position, conversion) in &steps[..step_count] {
            if position >= definite && definite < arguments.len() {
                break;
            }
            let node = arguments.get(position).map(|&id| index.nodes[id].node);
            let mut value = argument(position);
            // Future/opaque scalar aliases cannot establish a TypeError or
            // range failure at this call. Reuse the common readiness proof.
            if let Some(node) = node
                && matches!(
                    crate::ecmascript_receivers::unparen(node).kind(),
                    "identifier" | "undefined"
                )
                && matches!(
                    index.coercion_value_return(value),
                    CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_)
                )
                && !index.constant_value_ready(arguments[position], at)
            {
                value = Value::UNKNOWN;
            }
            let class = node.and_then(&mut class_for);
            let (effects, outcome) = self.primitive_effects(value, at, false, class);
            targets.extend(effects);
            if index.numeric_conversion_abrupt(outcome, conversion) {
                break;
            }
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    fn primitive_targets(
        &self,
        receiver: Value,
        at: usize,
        string_hint: bool,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
    ) -> Vec<Node<'a>> {
        self.primitive_effects(receiver, at, string_hint, class).0
    }
    fn primitive_effects(
        &self,
        receiver: Value,
        at: usize,
        string_hint: bool,
        class: Option<(Node<'a>, Option<&HashMap<String, FieldMask>>)>,
    ) -> (Vec<Node<'a>>, CoercionReturn) {
        let Some(index) = self.index.as_ref() else {
            return (Vec::new(), CoercionReturn::Unknown);
        };
        let direct = index.coercion_value_return(receiver);
        if matches!(
            direct,
            CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_)
        ) {
            // Symbol is a successful ToPrimitive result. The actual consumer
            // decides whether it accepts that primitive (e.g. ToPropertyKey)
            // or throws (e.g. String.raw's ToString).
            return (Vec::new(), direct);
        }
        let mut targets = Vec::new();
        let masks = class.and_then(|(_, masks)| masks);
        let class = class.and_then(|(class, _)| index.node_id(class));
        let (exotic, absent) = index.coercion_get(
            receiver,
            &Key::Symbol("toPrimitive"),
            at,
            class,
            masks,
            &mut targets,
        );
        if index.known_getter_abrupt(receiver, &Key::Symbol("toPrimitive"), at, class, masks) {
            return (targets, CoercionReturn::Abrupt);
        }
        if !absent && !exotic.kind.is_nullish() {
            match self.callable_value(exotic, 0) {
                CallableProof::Source {
                    declaration,
                    is_class: false,
                    ..
                } => {
                    targets.push(declaration);
                    let returned = index.coercion_source_return(declaration, at);
                    return (
                        targets,
                        if returned == CoercionReturn::Object {
                            CoercionReturn::Abrupt
                        } else {
                            returned
                        },
                    );
                }
                CallableProof::Intrinsic(api) => {
                    let returned = self.coercion_intrinsic_return(
                        api,
                        receiver,
                        at,
                        class,
                        masks,
                        &mut targets,
                    );
                    return (
                        targets,
                        if returned == CoercionReturn::Object {
                            CoercionReturn::Abrupt
                        } else {
                            returned
                        },
                    );
                }
                CallableProof::NonCallable | CallableProof::Source { is_class: true, .. } => {
                    return (targets, CoercionReturn::Abrupt);
                }
                CallableProof::Unknown => {
                    // The unknown Get may produce undefined; ordinary hooks are
                    // only potential alternatives, never proof of completion.
                }
            }
        }
        let keys = if string_hint {
            ["toString", "valueOf"]
        } else {
            ["valueOf", "toString"]
        };
        let exotic_absent = absent || exotic.kind.is_nullish();
        // OrdinaryToPrimitive throws if every applicable method is known to
        // fail. An earlier unknown method may already have returned a valid
        // primitive; a later failure cannot exclude that normal alternative.
        let mut outcome = if exotic_absent {
            CoercionReturn::Abrupt
        } else {
            CoercionReturn::Unknown
        };
        let mut prior_can_succeed = false;
        for name in keys {
            let (method, _) = index.coercion_get(
                receiver,
                &Key::Name(Cow::Borrowed(name)),
                at,
                class,
                masks,
                &mut targets,
            );
            if index.known_getter_abrupt(
                receiver,
                &Key::Name(Cow::Borrowed(name)),
                at,
                class,
                masks,
            ) {
                outcome = if prior_can_succeed || !exotic_absent {
                    CoercionReturn::Unknown
                } else {
                    CoercionReturn::Abrupt
                };
                break;
            }
            let returned = match self.callable_value(method, 0) {
                CallableProof::Source {
                    declaration,
                    is_class: false,
                    bound: false,
                    ..
                } => {
                    targets.push(declaration);
                    index.coercion_source_return(declaration, at)
                }
                CallableProof::Source {
                    declaration,
                    is_class: false,
                    ..
                } => {
                    targets.push(declaration);
                    CoercionReturn::Unknown
                }
                // Calling a class throws instead of skipping to the next hook.
                CallableProof::Source { is_class: true, .. } => CoercionReturn::Abrupt,
                CallableProof::Intrinsic(api) => {
                    self.coercion_intrinsic_return(api, receiver, at, class, masks, &mut targets)
                }
                // A noncallable method is skipped and cannot itself complete
                // conversion. Object is the existing nonterminal category.
                CallableProof::NonCallable => CoercionReturn::Object,
                CallableProof::Unknown => CoercionReturn::Unknown,
            };
            if matches!(
                returned,
                CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_) | CoercionReturn::Abrupt
            ) {
                outcome = if prior_can_succeed || !exotic_absent {
                    CoercionReturn::Unknown
                } else {
                    returned
                };
                break;
            }
            prior_can_succeed |= returned == CoercionReturn::Unknown;
            if prior_can_succeed {
                outcome = CoercionReturn::Unknown;
            }
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        (targets, outcome)
    }
}
impl<'a, 'v> SourceFacts<'a, 'v> {
    // One return proof for an actually selected intrinsic conversion method,
    // shared by exotic and ordinary ToPrimitive. The caller supplies protocol
    // rules such as rejecting an object result from @@toPrimitive.
    fn coercion_intrinsic_return(
        &self,
        api: StandardCallable,
        receiver: Value,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> CoercionReturn {
        if self.index.is_none() {
            return CoercionReturn::Unknown;
        }
        match api.qualified_name() {
            "Object.prototype.valueOf" => CoercionReturn::Object,
            "Object.prototype.toString" => {
                if receiver.kind.is_nullish() {
                    return CoercionReturn::Primitive(None);
                }
                let (_, abrupt) = self.source_property_get(
                    receiver,
                    &Key::Symbol("toStringTag"),
                    at,
                    class,
                    masks,
                    targets,
                );
                if abrupt {
                    CoercionReturn::Abrupt
                } else {
                    CoercionReturn::Primitive(None)
                }
            }
            "Function.prototype.toString" => match self.callable_value(receiver, 0) {
                CallableProof::Source { .. } | CallableProof::Intrinsic(_) => {
                    CoercionReturn::Primitive(None)
                }
                CallableProof::NonCallable => CoercionReturn::Abrupt,
                CallableProof::Unknown => CoercionReturn::Unknown,
            },
            _ => CoercionReturn::Unknown,
        }
    }
}
impl<'a, 'v> Index<'a, 'v> {
    fn coercion_property(
        &self,
        receiver: Value,
        key: &Key<'a>,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
    ) -> PropertyLookup {
        self.coercion_property_at(receiver, key, (at, None), class, masks)
    }
    fn coercion_property_at(
        &self,
        receiver: Value,
        key: &Key<'a>,
        site: (usize, Option<usize>),
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
    ) -> PropertyLookup {
        let (at, except) = site;
        let mut property = self.property_except(receiver, key, at, false, except);
        if matches!(property, PropertyLookup::Fallback(_))
            && let Some(class) = class
        {
            let mask = masks.and_then(|masks| match key {
                Key::Name(name) => masks.get(name.as_ref()),
                Key::Symbol(name) => masks.get(&format!("[Symbol.{name}]")),
                Key::Private(_) | Key::UniqueSymbol(_) => None,
            });
            if matches!(mask, Some(FieldMask::Written))
                || mask.is_some()
                    && self
                        .slots
                        .get(&Root::InstanceFields(class))
                        .is_none_or(|fields| !fields.known.contains_key(key))
            {
                return PropertyLookup::Unknown;
            }
            property = self.class_descriptor(class, key, false, at);
        }
        property
    }
    fn source_property_descriptor(
        &self,
        receiver: Value,
        key: &Key<'a>,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
    ) -> PropertyLookup {
        self.source_property_descriptor_at(receiver, key, (at, None), class, masks)
    }
    fn source_property_descriptor_at(
        &self,
        receiver: Value,
        key: &Key<'a>,
        site: (usize, Option<usize>),
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
    ) -> PropertyLookup {
        let (at, except) = site;
        match self.coercion_property_at(receiver, key, site, class, masks) {
            PropertyLookup::Fallback(value) => self.ordinary_descriptor(value, key, at, except),
            property => property,
        }
    }
    fn coercion_get(
        &self,
        receiver: Value,
        key: &Key<'a>,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        self.coercion_get_at(receiver, key, (at, None), class, masks, targets)
    }
    fn coercion_get_at(
        &self,
        receiver: Value,
        key: &Key<'a>,
        site: (usize, Option<usize>),
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        let (at, _) = site;
        let property = self.coercion_property_at(receiver, key, site, class, masks);
        match property {
            PropertyLookup::Known(descriptor) => {
                if let Descriptor::Accessor {
                    get: Some(getter), ..
                } = descriptor
                {
                    targets.push(self.nodes[getter].node);
                }
                (self.descriptor_value(descriptor), false)
            }
            PropertyLookup::Unknown => (Value::UNKNOWN, false),
            PropertyLookup::Fallback(mut value) => {
                // A proved source class's prototype is an ordinary object;
                // opaque heritage has already been rejected by class_descriptor.
                if class.is_some() && matches!(value.root, Some(Root::FunctionPrototype(_))) {
                    value.kind = Kind::Object;
                }
                self.lookup_with_absence(value, key, false, at)
            }
        }
    }
    // Project only a constant return and its simple aliases. This is a per-site
    // initialization check, not a mutation of the shared function-return proof.
    fn constant_return_ready(&self, value: usize, callback: usize, at: usize) -> bool {
        self.constant_ready(value, Some(callback), at)
    }
    fn constant_value_ready(&self, value: usize, at: usize) -> bool {
        self.constant_ready(value, None, at)
    }
    fn constant_ready(&self, mut value: usize, callback: Option<usize>, at: usize) -> bool {
        for _ in 0..32 {
            let record = &self.nodes[value];
            let unwrapped = crate::ecmascript_receivers::unparen(record.node);
            if unwrapped.id() != record.node.id() {
                let Some(inner) = self.node_id(unwrapped) else {
                    return false;
                };
                value = inner;
                continue;
            }
            if matches!(record.node.kind(), "identifier" | "undefined") {
                if self.values[value] == Value::node(Kind::Undefined, value) {
                    return true;
                }
                let Some(binding) = self
                    .visibility
                    .binding_at(text(record.node, self.source), record.node.start_byte())
                else {
                    // Only the existing unshadowed/unmutated global resolver
                    // supplies these canonical identities; no captured alias or
                    // future initializer becomes ready through this branch.
                    return numeric_global(self.values[value]).is_some()
                        || matches!(
                            self.values[value].kind,
                            Kind::Builtin(_) | Kind::Namespace(_)
                        );
                };
                if binding
                    .identifier
                    .is_some_and(|identifier| self.changed_bindings.contains(&identifier))
                {
                    return false;
                }
                // Declaration instantiation initializes a hoisted function;
                // classes, variable initializers and arbitrary callable values
                // do not share that readiness rule. Reuse the lexical function
                // identity and the solved value proof, including dynamic scope.
                if let Some(&(kind, declaration)) = self.functions.get(&binding.declaration)
                    && matches!(
                        self.nodes[declaration].node.kind(),
                        "function_declaration" | "generator_function_declaration"
                    )
                    && self.values[value] == Value::node(Kind::Function(kind), declaration)
                {
                    return true;
                }
                if let Some(&(Function::Class, declaration)) =
                    self.functions.get(&binding.declaration)
                    && matches!(
                        self.nodes[declaration].node.kind(),
                        "class_declaration" | "abstract_class_declaration"
                    )
                    && self.values[value]
                        == Value::node(Kind::Function(Function::Class), declaration)
                    && self.return_initializer_ready(declaration, callback, at)
                    && !self.call_entry_abrupt(at)
                {
                    // Classes become ready after actual declaration evaluation,
                    // never through the hoisted-function rule above.
                    return true;
                }
                let Some(initializer) = binding
                    .identifier
                    .and_then(|identifier| self.initializers.get(&identifier))
                    .copied()
                else {
                    // A formal or imported value is not a constant return.
                    return false;
                };
                if !self.return_initializer_ready(initializer, callback, at) {
                    return false;
                }
                value = initializer;
                continue;
            }
            if record.node.kind() == "member_expression"
                && matches!(
                    self.values[value].kind,
                    Kind::Builtin(_) | Kind::Namespace(_) | Kind::Symbol(_) | Kind::UniqueSymbol(_)
                )
                && self.construction_operand(record.node, at).ok() == Some(self.values[value])
            {
                // Canonical metadata alone does not establish receiver lifetime.
                // Continue the same readiness proof at the actual callback/API
                // context, preserving captured and uninitialized alias guards.
                let Some(receiver) = record
                    .node
                    .child_by_field_name("object")
                    .and_then(|receiver| self.node_id(receiver))
                else {
                    return false;
                };
                value = receiver;
                continue;
            }
            if matches!(
                self.values[value].kind,
                Kind::Symbol(_) | Kind::UniqueSymbol(_)
            ) && record.node.kind() == "call_expression"
                && matches!(self.child_value(record.node, "function").kind, Kind::Builtin(api) if api.qualified_name() == "Symbol")
            {
                // A proved intrinsic Symbol creation establishes a Symbol on
                // its normal path; reuse actual initialization ordering.
                return self.return_initializer_ready(value, callback, at);
            }
            if record.node.kind() == "template_string" && self.string_key(record.node).is_some() {
                return self.return_initializer_ready(value, callback, at);
            }
            return matches!(
                record.node.kind(),
                "number"
                    | "string"
                    | "true"
                    | "false"
                    | "null"
                    | "object"
                    | "array"
                    | "function_expression"
                    | "arrow_function"
            ) && self.return_initializer_ready(value, callback, at);
        }
        false
    }
    fn return_initializer_ready(&self, value: usize, callback: Option<usize>, at: usize) -> bool {
        let value = &self.nodes[value];
        let site = &self.nodes[at];
        if callback.is_some_and(|callback| value.execution_owner == Some(callback)) {
            return true;
        }
        if value.execution_owner == site.execution_owner {
            return value.node.end_byte() <= site.node.start_byte();
        }
        if value.execution_owner.is_none() {
            // Captured module values may be used by a later-entered function.
            // A known earlier entry cannot establish their initialization.
            return site.execution_owner.is_some_and(|owner| {
                self.early_invocations
                    .get(&owner)
                    .is_none_or(|entry| *entry >= value.node.end_byte())
            });
        }
        // Other captured activation lifetimes require unavailable context.
        false
    }
    fn coercion_source_return(&self, declaration: Node<'_>, at: usize) -> CoercionReturn {
        if matches!(
            source_function(declaration),
            Some(Function::Async | Function::Generator | Function::AsyncGenerator)
        ) {
            return CoercionReturn::Object;
        }
        match self
            .node_id(declaration)
            .and_then(|id| self.getter_returns.get(&id))
        {
            Some(GetterReturn::Undefined) => CoercionReturn::Primitive(Some(Value {
                kind: Kind::Undefined,
                root: None,
            })),
            Some(GetterReturn::Abrupt) => CoercionReturn::Abrupt,
            Some(GetterReturn::Value(value)) => {
                let returned = self.coercion_value_return(self.values[*value]);
                match returned {
                    CoercionReturn::Primitive(_)
                        if !self.constant_return_ready(*value, declaration.start_byte(), at) =>
                    {
                        CoercionReturn::Primitive(None)
                    }
                    CoercionReturn::Symbol(_)
                        if !self.constant_return_ready(*value, declaration.start_byte(), at) =>
                    {
                        CoercionReturn::Symbol(None)
                    }
                    _ => returned,
                }
            }
            _ => CoercionReturn::Unknown,
        }
    }
    /// A bounded literal/constant proof in the existing source value authority;
    /// this does not evaluate arithmetic or classify opaque Number producers.
    fn number_nonfinite(&self, value: Value) -> Option<bool> {
        self.number_value(value).map(|number| !number.is_finite())
    }
    fn number_value(&self, value: Value) -> Option<f64> {
        if let Some(global) = numeric_global(value) {
            return Some(if global == "NaN" {
                f64::NAN
            } else {
                f64::INFINITY
            });
        }
        if let Kind::Unsigned(number) = value.kind {
            return Some(number as f64);
        }
        let Root::Node(id) = value.root? else {
            return None;
        };
        let node = self.nodes[id].node;
        if node.kind() != "number" || node.has_error() {
            return None;
        }
        let literal = text(node, self.source);
        if literal.ends_with('n') {
            return None;
        }
        // The existing exact integer-key proof covers common integral values.
        if let Some(number) = self
            .expression_key(node)
            .as_ref()
            .and_then(canonical_index_key)
        {
            return Some(number as f64);
        }
        // CST-valid decimal literals have the same finite/overflow boundary as
        // binary64 parsing. Radix spellings and unsupported syntax stay Unknown.
        if !literal.bytes().all(|byte| {
            byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-' | b'_')
        }) {
            return None;
        }
        let decimal = if literal.contains('_') {
            Cow::Owned(literal.replace('_', ""))
        } else {
            Cow::Borrowed(literal)
        };
        decimal.parse::<f64>().ok()
    }
    fn numeric_conversion_abrupt(
        &self,
        outcome: CoercionReturn,
        conversion: NumericConversion,
    ) -> bool {
        match outcome {
            CoercionReturn::Abrupt | CoercionReturn::Symbol(Some(_)) => true,
            CoercionReturn::Primitive(Some(value)) => match conversion {
                NumericConversion::BigInt => {
                    value.kind.is_nullish()
                        || matches!(
                            value.kind,
                            Kind::Unsigned(_) | Kind::Instance(Proto::Number)
                        )
                }
                NumericConversion::EitherNumeric => false,
                NumericConversion::Number | NumericConversion::Index => {
                    if value.kind == Kind::Instance(Proto::BigInt) {
                        return true;
                    }
                    matches!(conversion, NumericConversion::Index)
                        && self.number_value(value).is_some_and(|number| {
                            !number.is_nan()
                                && !(0.0..=9_007_199_254_740_991.0).contains(&number.trunc())
                        })
                }
            },
            _ => false,
        }
    }
    /// Read an actual construction operand through the existing lexical and
    /// initializer-order authority. Unavailable captured lifetimes stay unknown;
    /// straight-line var-before-initializer is undefined, whereas lexical TDZ
    /// throws. Repeated regions can retain a prior iteration's var value.
    fn construction_operand(&self, node: Node<'_>, mut at: usize) -> Result<Value, ()> {
        #[derive(Clone, Copy)]
        enum MemberContinuation {
            Call(usize),
            Receiver(usize),
            Key { member: usize, receiver: Value },
        }
        let Some(mut id) = self.node_id(crate::ecmascript_receivers::unparen(node)) else {
            return Ok(Value::UNKNOWN);
        };
        // Project only existing canonical metadata after acquiring its receiver.
        // A source descriptor/getter is not a constant builtin fallback.
        let property = |receiver: Value, key: &Key<'a>, member| {
            if !matches!(
                receiver.kind,
                Kind::Builtin(_) | Kind::Namespace(_) | Kind::Prototype(_)
            ) || !matches!(
                self.property(receiver, key, member, false),
                PropertyLookup::Fallback(_)
            ) {
                return Value::UNKNOWN;
            }
            let value = self.lookup(receiver, key, false, member);
            if matches!(
                value.kind,
                Kind::Builtin(_)
                    | Kind::Namespace(_)
                    | Kind::Prototype(_)
                    | Kind::Symbol(_)
                    | Kind::UniqueSymbol(_)
            ) || numeric_global(value).is_some()
            {
                value
            } else {
                Value::UNKNOWN
            }
        };
        let mut pending = Vec::new();
        let mut acquired = None;
        let mut remaining = 32usize;
        loop {
            // Every continuation was introduced by a budgeted member visit;
            // unwinding cannot add an unbounded recursive/property traversal.
            if let Some(value) = acquired.take() {
                let Some(continuation) = pending.pop() else {
                    return Ok(value);
                };
                match continuation {
                    MemberContinuation::Call(call) => {
                        // A proven Object.create call creates an ordinary object
                        // on every normal path, never the prototype's brand.
                        // Retain only that existing call-rooted result; opaque
                        // delegates must not expose eventual aliased receivers.
                        let result = self.values[call];
                        let ordinary_object = matches!(value.kind, Kind::Builtin(api) if api.qualified_name() == "Object.create")
                            && result.root == Some(Root::Node(call));
                        let symbol = matches!(value.kind, Kind::Builtin(api) if api.qualified_name() == "Symbol")
                            && matches!(result.kind, Kind::Symbol(_) | Kind::UniqueSymbol(_));
                        acquired = Some(if ordinary_object || symbol {
                            result
                        } else {
                            Value::UNKNOWN
                        });
                    }
                    MemberContinuation::Receiver(member) => {
                        if value.kind.is_nullish() {
                            return Err(());
                        }
                        let node = self.nodes[member].node;
                        if node.kind() == "subscript_expression" {
                            let Some(key) = node
                                .child_by_field_name("index")
                                .and_then(|key| self.node_id(key))
                            else {
                                return Ok(Value::UNKNOWN);
                            };
                            pending.push(MemberContinuation::Key {
                                member,
                                receiver: value,
                            });
                            id = key;
                            at = member;
                        } else {
                            let Some(key) = self.member_key(node) else {
                                return Ok(Value::UNKNOWN);
                            };
                            acquired = Some(property(value, &key, member));
                        }
                    }
                    MemberContinuation::Key { member, receiver } => {
                        // Reuse the immutable primitive/key proof, never a new
                        // ToPropertyKey interpreter for opaque object results.
                        let key = match value.kind {
                            Kind::Symbol(symbol) => Some(Key::Symbol(symbol)),
                            Kind::UniqueSymbol(symbol) => Some(Key::UniqueSymbol(symbol)),
                            _ => match value.root {
                                Some(Root::Node(producer))
                                    if matches!(
                                        self.nodes[producer].node.kind(),
                                        "string" | "template_string" | "number"
                                    ) =>
                                {
                                    self.expression_key(self.nodes[producer].node)
                                }
                                _ => None,
                            },
                        };
                        let Some(key) = key else {
                            return Ok(Value::UNKNOWN);
                        };
                        acquired = Some(property(receiver, &key, member));
                    }
                }
                continue;
            }
            if remaining == 0 {
                return Ok(Value::UNKNOWN);
            }
            remaining -= 1;
            let node = self.nodes[id].node;
            let unwrapped = crate::ecmascript_receivers::unparen(node);
            if unwrapped.id() != node.id() {
                let Some(inner) = self.node_id(unwrapped) else {
                    return Ok(Value::UNKNOWN);
                };
                id = inner;
                continue;
            }
            if matches!(node.kind(), "member_expression" | "subscript_expression") {
                let Some(receiver) = node
                    .child_by_field_name("object")
                    .and_then(|receiver| self.node_id(receiver))
                else {
                    return Ok(Value::UNKNOWN);
                };
                pending.push(MemberContinuation::Receiver(id));
                at = id;
                id = receiver;
                continue;
            }
            if node.kind() == "call_expression" {
                let Some(callee) = node
                    .child_by_field_name("function")
                    .and_then(|callee| self.node_id(callee))
                else {
                    return Ok(Value::UNKNOWN);
                };
                pending.push(MemberContinuation::Call(id));
                at = id;
                id = callee;
                continue;
            }
            if !matches!(node.kind(), "identifier" | "undefined") {
                acquired = Some(self.values[id]);
                continue;
            }
            let Some(binding) = self
                .visibility
                .binding_at(text(node, self.source), node.start_byte())
            else {
                acquired = Some(self.values[id]);
                continue;
            };
            if self.nodes[id]
                .dynamic_scope
                .is_some_and(|start| binding.visibility.0 < start)
                || binding
                    .identifier
                    .is_some_and(|identifier| self.changed_bindings.contains(&identifier))
            {
                return Ok(Value::UNKNOWN);
            }
            let Some(initializer) = binding
                .identifier
                .and_then(|identifier| self.initializers.get(&identifier))
                .copied()
            else {
                acquired = Some(self.values[id]);
                continue;
            };
            if self.return_initializer_ready(initializer, None, at) {
                id = initializer;
                at = initializer;
                continue;
            }
            let value = &self.nodes[initializer];
            if value.execution_owner != self.nodes[at].execution_owner {
                return Ok(Value::UNKNOWN);
            }
            let declaration = value
                .node
                .parent()
                .filter(|declarator| declarator.kind() == "variable_declarator")
                .and_then(|declarator| declarator.parent());
            acquired = Some(match declaration.map(|declaration| declaration.kind()) {
                Some("variable_declaration") if !self.nodes[at].repeated => {
                    Value::node(Kind::Undefined, id)
                }
                Some("variable_declaration") => Value::UNKNOWN,
                Some("lexical_declaration") => return Err(()),
                _ => Value::UNKNOWN,
            });
        }
    }
    /// Recognize actual canonical native constructions, not Object.create's
    /// prototype approximation or a nominal source annotation. Err is a proven
    /// abrupt construction; Ok(None) preserves an opaque possible constructor.
    fn native_constructor(&self, value: Value) -> Result<Option<(Proto, usize)>, ()> {
        let Some(Root::Node(id)) = value.root else {
            return Ok(None);
        };
        let node = self.nodes[id].node;
        if node.kind() != "new_expression" {
            return Ok(None);
        }
        let Some(constructor_node) = node.child_by_field_name("constructor") else {
            return Ok(None);
        };
        let callee = self.construction_operand(constructor_node, id)?;
        if matches!(
            self.coercion_value_return(callee),
            CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_)
        ) {
            return Err(());
        }
        // Argument evaluation precedes construction/brand publication. Retain
        // known TDZ failures without guessing effects through spread expansion.
        for &argument in self.arguments.get(&id).map(Vec::as_slice).unwrap_or(&[]) {
            if self.nodes[argument].node.kind() == "spread_element" {
                break;
            }
            self.construction_operand(self.nodes[argument].node, id)?;
        }
        let Kind::Builtin(api) = callee.kind else {
            return Ok(None);
        };
        Ok(prototype(api.qualified_name()).map(|brand| (brand, id)))
    }
    // A literal's public flags getter is source-free only while every actual
    // flag accessor and the flags property itself retain their intrinsic slots.
    fn literal_regexp_global(&self, value: Value, at: usize) -> Option<bool> {
        let Root::Node(id) = value.root? else {
            return None;
        };
        let node = self.nodes[id].node;
        if node.kind() != "regex" || node.has_error() {
            return None;
        }
        for property in [
            "flags",
            "hasIndices",
            "global",
            "ignoreCase",
            "multiline",
            "dotAll",
            "unicode",
            "unicodeSets",
            "sticky",
        ] {
            let key = Key::Name(Cow::Borrowed(property));
            if !matches!(self.property(value, &key, at, false), PropertyLookup::Fallback(fallback) if fallback == value)
                || !matches!(self.property(Value::proto(Proto::RegExp), &key, at, false), PropertyLookup::Fallback(fallback) if fallback == Value::proto(Proto::RegExp))
            {
                return None;
            }
        }
        let flags = node
            .child_by_field_name("flags")
            .map(|flags| text(flags, self.source))
            .unwrap_or("");
        (flags.len() <= 8 && flags.bytes().all(|flag| b"dgimsuvy".contains(&flag)))
            .then(|| flags.contains('g'))
    }
    fn string_contains_global(&self, value: Value) -> Option<bool> {
        if let Some(Root::Node(id)) = value.root {
            let node = self.nodes[id].node;
            if matches!(node.kind(), "string" | "template_string") {
                return self.string_key(node).map(|string| string.contains('g'));
            }
        }
        // ToString of a known non-string primitive never introduces 'g'.
        if value.kind.is_nullish()
            || numeric_global(value).is_some()
            || matches!(
                value.kind,
                Kind::Unsigned(_) | Kind::Instance(Proto::Number | Proto::BigInt | Proto::Boolean)
            )
        {
            return Some(false);
        }
        None
    }
    fn regexp_brand(&self, value: Value) -> Option<bool> {
        if matches!(value.root, Some(Root::Node(id)) if self.nodes[id].node.kind() == "regex") {
            return Some(true);
        }
        self.internal_brand(value, Proto::RegExp)
    }
    fn internal_brand(&self, value: Value, expected: Proto) -> Option<bool> {
        match self.native_constructor(value) {
            Ok(Some((brand, _))) => return Some(brand == expected),
            Err(()) => return Some(false),
            Ok(None) => {}
        }
        if matches!(
            self.coercion_value_return(value),
            CoercionReturn::Primitive(_) | CoercionReturn::Symbol(_)
        ) || matches!(
            value.kind,
            Kind::Proxy
                | Kind::Prototype(_)
                | Kind::Namespace(_)
                | Kind::Builtin(_)
                | Kind::Function(_)
        ) {
            return Some(false);
        }
        if let Some(Root::Node(id)) = value.root {
            let node = self.nodes[id].node;
            if matches!(node.kind(), "object" | "array") {
                return Some(false);
            }
            if node.kind() == "call_expression"
                && matches!(self.child_value(node, "function").kind, Kind::Builtin(api) if api.qualified_name() == "Object.create")
            {
                return Some(false);
            }
        }
        None
    }
    /// None is an unknown brand; Some(None) is a proven invalid waitable type;
    /// the inner bool selects BigInt64 versus Int32 value conversion.
    fn waitable_array(&self, value: Value) -> Option<Option<bool>> {
        match self.native_constructor(value) {
            Ok(Some((brand, _))) => {
                return Some(match brand {
                    Proto::TypedArray(Some("Int32Array")) => Some(false),
                    Proto::TypedArray(Some("BigInt64Array")) => Some(true),
                    _ => None,
                });
            }
            Err(()) => return Some(None),
            Ok(None) => {}
        }
        (self.internal_brand(value, Proto::TypedArray(None)) == Some(false)).then_some(None)
    }
    fn typed_array_shared(&self, value: Value) -> Option<bool> {
        let (Proto::TypedArray(_), id) = self.native_constructor(value).ok()?? else {
            return None;
        };
        let args = self.arguments.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        let Some(&first) = args.first() else {
            return Some(false);
        };
        if self.nodes[first].node.kind() == "spread_element" {
            return None;
        }
        let input = self.construction_operand(self.nodes[first].node, id).ok()?;
        match self.native_constructor(input) {
            Ok(Some((brand, _))) => {
                return match brand {
                    Proto::SharedArrayBuffer => Some(true),
                    Proto::ArrayBuffer | Proto::TypedArray(_) => Some(false),
                    _ => None,
                };
            }
            Err(()) => return Some(false),
            Ok(None) => {}
        }
        if self.internal_brand(input, Proto::ArrayBuffer) == Some(false)
            && self.internal_brand(input, Proto::SharedArrayBuffer) == Some(false)
        {
            return Some(false);
        }
        None
    }
    fn coercion_value_return(&self, value: Value) -> CoercionReturn {
        if matches!(value.kind, Kind::Unsigned(_)) || numeric_global(value).is_some() {
            return CoercionReturn::Primitive(Some(value));
        }
        if matches!(value.kind, Kind::Symbol(_) | Kind::UniqueSymbol(_)) {
            return CoercionReturn::Symbol(Some(value));
        }
        if value.kind.is_nullish() {
            return CoercionReturn::Primitive(Some(value));
        }
        if let Some(Root::Node(id)) = value.root {
            match self.nodes[id].node.kind() {
                "number" | "string" | "template_string" | "true" | "false" | "null" => {
                    return CoercionReturn::Primitive(Some(value));
                }
                "object" | "array" | "new_expression" => return CoercionReturn::Object,
                _ => {}
            }
        }
        if matches!(
            value.kind,
            Kind::Object
                | Kind::Proxy
                | Kind::Namespace(_)
                | Kind::Function(_)
                | Kind::Builtin(_)
                | Kind::Prototype(_)
        ) || matches!(
            value.kind,
            Kind::Instance(proto)
                if !matches!(
                    proto,
                    Proto::String | Proto::Boolean | Proto::Number | Proto::BigInt | Proto::Symbol
                )
        ) {
            CoercionReturn::Object
        } else {
            CoercionReturn::Unknown
        }
    }
}

impl Descriptor {
    fn enumerable(self) -> Option<bool> {
        match self {
            Self::Data(_, enumerable)
            | Self::Unsigned(_, enumerable)
            | Self::Accessor { enumerable, .. } => enumerable,
            Self::Unknown => None,
        }
    }
}
impl<'a, 'v> Index<'a, 'v> {
    fn accessor_definition(&self, value: usize) -> Option<Option<usize>> {
        let value = self.values[value];
        match value.kind {
            Kind::Undefined => Some(None),
            Kind::Null => None,
            Kind::Function(_) => match value.root {
                Some(Root::Node(root)) => Some(Some(root)),
                _ => None,
            },
            Kind::Builtin(_) => None,
            _ => None,
        }
    }
    fn defined_property(
        &self,
        target: Option<Root>,
        key: Option<&Key<'a>>,
        argument: usize,
    ) -> Option<(Descriptor, Root)> {
        let root = self.values[argument].root?;
        let Root::Node(node) = root else {
            return None;
        };
        let slots = self.slots.get(&root)?;
        if self.nodes[node].node.kind() != "object" || slots.opaque || slots.prototype.is_some() {
            return None;
        }
        for name in [
            "value",
            "get",
            "set",
            "writable",
            "enumerable",
            "configurable",
        ] {
            if matches!(
                slots.known.get(&Key::Name(Cow::Borrowed(name))),
                Some(Descriptor::Accessor { .. } | Descriptor::Unknown)
            ) {
                return None;
            }
        }
        let key = key?;
        let previous = target
            .and_then(|root| self.slots.get(&root))
            .and_then(|slots| slots.known.get(key))
            .copied();
        let enumerable = match slots.known.get(&Key::Name(Cow::Borrowed("enumerable"))) {
            Some(Descriptor::Data(value, _)) => match self.nodes[*value].node.kind() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            None => previous.and_then(Descriptor::enumerable).or_else(|| {
                target
                    .and_then(|root| self.slots.get(&root))
                    .filter(|slots| !slots.opaque && !slots.known.contains_key(key))
                    .map(|_| false)
            }),
            _ => None,
        };
        let get = slots.known.get(&Key::Name(Cow::Borrowed("get")));
        let set = slots.known.get(&Key::Name(Cow::Borrowed("set")));
        let property = if get.is_some() || set.is_some() {
            if slots.known.contains_key(&Key::Name(Cow::Borrowed("value")))
                || slots
                    .known
                    .contains_key(&Key::Name(Cow::Borrowed("writable")))
            {
                return None;
            }
            let (old_get, old_set) = match previous {
                Some(Descriptor::Accessor { get, set, .. }) => (get, set),
                _ => (None, None),
            };
            let get = match get {
                Some(Descriptor::Data(value, _)) => self.accessor_definition(*value)?,
                None => old_get,
                _ => return None,
            };
            let set = match set {
                Some(Descriptor::Data(value, _)) => self.accessor_definition(*value)?,
                None => old_set,
                _ => return None,
            };
            Descriptor::Accessor {
                get,
                set,
                yield_known: true,
                enumerable,
            }
        } else {
            match slots.known.get(&Key::Name(Cow::Borrowed("value"))) {
                Some(Descriptor::Data(value, _)) => Descriptor::Data(*value, enumerable),
                _ => return None,
            }
        };
        Some((property, root))
    }
}

impl<'a, 'v> SourceFacts<'a, 'v> {
    /// Ordinary own enumeration performs Gets; assignment then performs target
    /// Sets. The returned source identities do not claim execution/order/formals.
    pub(crate) fn object_enumeration_targets(
        &self,
        api: StandardCallable,
        call: Node<'a>,
    ) -> Vec<Node<'a>> {
        let name = api.qualified_name();
        if !matches!(name, "Object.values" | "Object.entries" | "Object.assign")
            || call.kind() != "call_expression"
        {
            return Vec::new();
        }
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(call) else {
            return Vec::new();
        };
        let arguments = index.arguments.get(&at).map(Vec::as_slice).unwrap_or(&[]);
        if arguments
            .iter()
            .any(|&argument| index.nodes[argument].node.kind() == "spread_element")
        {
            return Vec::new();
        }
        let assign = name == "Object.assign";
        let target = assign.then(|| index.argument(arguments, 0));
        if target.is_some_and(|target| target.kind.is_nullish()) {
            return Vec::new();
        }
        let sources = if assign {
            arguments.get(1..).unwrap_or(&[])
        } else {
            arguments.get(..1).unwrap_or(&[])
        };
        let mut targets = Vec::new();
        for &source in sources {
            let value = index.values[source];
            for (key, descriptor) in index.own_enumerable_properties(value, at, assign) {
                if let Descriptor::Accessor {
                    get: Some(getter), ..
                } = descriptor
                {
                    if matches!(
                        self.callable_value(index.values[getter], 0),
                        CallableProof::Source { is_class: true, .. }
                    ) {
                        continue;
                    }
                    self.source_accessor_target(getter, &mut targets);
                }
                if let Some(target) = target
                    && let PropertyLookup::Known(Descriptor::Accessor {
                        set: Some(setter), ..
                    }) = index.ordinary_descriptor(target, &key, at, Some(at))
                {
                    self.source_accessor_target(setter, &mut targets);
                }
            }
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    fn source_accessor_target(&self, accessor: usize, targets: &mut Vec<Node<'a>>) {
        let Some(index) = self.index.as_ref() else {
            return;
        };
        if let CallableProof::Source {
            declaration,
            is_class: false,
            ..
        } = self.callable_value(index.values[accessor], 0)
        {
            targets.push(declaration);
        }
    }
}
impl<'a, 'v> Index<'a, 'v> {
    fn own_enumerable_properties(
        &self,
        value: Value,
        at: usize,
        symbols: bool,
    ) -> Vec<(Key<'a>, Descriptor)> {
        let Some(root) = value.root else {
            return Vec::new();
        };
        let Some(slots) = self.slots.get(&root) else {
            return Vec::new();
        };
        if slots.opaque {
            return Vec::new();
        }
        let mut keys: HashSet<_> = slots.known.keys().cloned().collect();
        keys.extend(
            self.changes
                .keys
                .get(&root)
                .into_iter()
                .flat_map(|changes| changes.keys().cloned()),
        );
        let mut properties = Vec::new();
        for key in keys {
            if matches!(key, Key::Private(_)) || !symbols && !matches!(key, Key::Name(_)) {
                continue;
            }
            // Candidate keys come only from this root, never its prototype.
            if let PropertyLookup::Known(descriptor) =
                self.own_property(value, &key, at, false, symbols.then_some(at))
                && descriptor.enumerable() == Some(true)
            {
                properties.push((key, descriptor));
            }
        }
        properties
    }
    fn ordinary_descriptor(
        &self,
        mut value: Value,
        key: &Key<'a>,
        at: usize,
        except: Option<usize>,
    ) -> PropertyLookup {
        for _ in 0..32 {
            match self.property_except(value, key, at, false, except) {
                PropertyLookup::Fallback(next) => {
                    value = self.get_prototype(next);
                    if matches!(value.kind, Kind::Unknown | Kind::Null | Kind::Undefined) {
                        return PropertyLookup::Unknown;
                    }
                }
                property => return property,
            }
        }
        PropertyLookup::Unknown
    }
}

impl<'a, 'v> SourceFacts<'a, 'v> {
    /// Source-visible acquisition and stepping endpoints of synchronous consumers.
    /// No element, completion, close, or asynchronous adaptation is synthesized.
    pub(crate) fn sync_iterator_targets(
        &self,
        api: StandardCallable,
        call: Node<'a>,
    ) -> Vec<Node<'a>> {
        static CONSUMERS: OnceLock<[Option<StandardCallable>; 5]> = OnceLock::new();
        let consumers = CONSUMERS.get_or_init(|| {
            [
                "Promise.all",
                "Promise.allSettled",
                "Promise.any",
                "Promise.race",
                "AggregateError",
            ]
            .map(StandardCallable::from_qualified_name)
        });
        let Some(role) = consumers.iter().position(|consumer| *consumer == Some(api)) else {
            return Vec::new();
        };
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let Some(at) = index.node_id(call) else {
            return Vec::new();
        };
        let arguments = index.arguments.get(&at).map(Vec::as_slice).unwrap_or(&[]);
        if arguments
            .first()
            .is_some_and(|&argument| index.nodes[argument].node.kind() == "spread_element")
        {
            return Vec::new();
        }
        if role < 4 {
            // Promise combinators validate their constructor and resolve before
            // acquiring the iterable. Known abrupt prerequisites cannot step it.
            let receiver = call
                .child_by_field_name("function")
                .map(crate::ecmascript_receivers::unparen)
                .and_then(|callee| callee.child_by_field_name("object"))
                .map(|receiver| index.value(receiver))
                .unwrap_or(Value {
                    kind: Kind::Undefined,
                    root: None,
                });
            if match self.callable_value(receiver, 0) {
                CallableProof::NonCallable
                | CallableProof::Source {
                    constructible: false,
                    ..
                } => true,
                CallableProof::Intrinsic(api) => !constructor(api.qualified_name()),
                _ => false,
            } {
                return Vec::new();
            }
            let resolve = index.lookup(receiver, &Key::Name(Cow::Borrowed("resolve")), false, at);
            if matches!(
                self.callable_value(resolve, 0),
                CallableProof::NonCallable | CallableProof::Source { is_class: true, .. }
            ) {
                return Vec::new();
            }
        }
        self.iterator_targets(index.argument(arguments, 0), at, false)
    }

    /// The loop operation consumes values; ordinary for-in enumeration does not.
    pub(crate) fn loop_iterator_targets(&self, operation: Node<'a>) -> Vec<Node<'a>> {
        if operation.kind() != "for_in_statement"
            || !operation
                .child_by_field_name("operator")
                .is_some_and(|operator| operator.kind() == "of")
        {
            return Vec::new();
        }
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let (Some(at), Some(iterable)) = (
            index.node_id(operation),
            operation.child_by_field_name("right"),
        ) else {
            return Vec::new();
        };
        let asynchronous = operation
            .children(&mut operation.walk())
            .any(|token| token.kind() == "await");
        self.iterator_targets(index.value(iterable), at, asynchronous)
    }

    fn iterator_targets(&self, iterable: Value, at: usize, asynchronous: bool) -> Vec<Node<'a>> {
        let Some(index) = self.index.as_ref() else {
            return Vec::new();
        };
        let mut targets = Vec::new();
        let key = Key::Symbol(if asynchronous {
            "asyncIterator"
        } else {
            "iterator"
        });
        let (mut method, missing) = self.iterator_method(iterable, &key, at, &mut targets);
        if asynchronous && missing {
            method = self
                .iterator_method(iterable, &Key::Symbol("iterator"), at, &mut targets)
                .0;
        }
        if let CallableProof::Source {
            declaration,
            is_class: false,
            ..
        } = self.callable_value(method, 0)
        {
            targets.push(declaration);
            if let Some(iterator) = self.iterator_returned_object(method, at) {
                let next = self
                    .iterator_method(
                        iterator,
                        &Key::Name(Cow::Borrowed("next")),
                        at,
                        &mut targets,
                    )
                    .0;
                if let CallableProof::Source {
                    declaration,
                    is_class: false,
                    ..
                } = self.callable_value(next, 0)
                {
                    targets.push(declaration);
                    // Await adaptation is separate; do not interpret an async
                    // protocol result as the raw source function's return.
                    if !asynchronous && let Some(result) = self.iterator_returned_object(next, at) {
                        let done_key = Key::Name(Cow::Borrowed("done"));
                        let (done, missing) =
                            self.iterator_method(result, &done_key, at, &mut targets);
                        if (missing || index.literal_truthiness(done) == Some(false))
                            && index.iterator_done_ready(result, declaration.start_byte(), at)
                        {
                            self.iterator_method(
                                result,
                                &Key::Name(Cow::Borrowed("value")),
                                at,
                                &mut targets,
                            );
                        }
                    }
                }
            }
        }
        targets.sort_by_key(|node| (node.start_byte(), node.end_byte()));
        targets.dedup_by_key(|node| node.id());
        targets
    }
    fn iterator_returned_object(&self, method: Value, at: usize) -> Option<Value> {
        let index = self.index.as_ref()?;
        let CallableProof::Source {
            declaration,
            is_class: false,
            bound: false,
            ..
        } = self.callable_value(method, 0)
        else {
            return None;
        };
        if !matches!(
            source_function(declaration),
            Some(Function::Ordinary | Function::Arrow)
        ) {
            return None;
        }
        let &GetterReturn::Value(result) =
            index.getter_returns.get(&index.node_id(declaration)?)?
        else {
            return None;
        };
        let value = index.values[result];
        (index.coercion_value_return(value) == CoercionReturn::Object
            && index.constant_return_ready(result, declaration.start_byte(), at))
        .then_some(value)
    }
    fn iterator_method(
        &self,
        value: Value,
        key: &Key<'a>,
        at: usize,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        let Some(index) = self.index.as_ref() else {
            return (Value::UNKNOWN, false);
        };
        let PropertyLookup::Known(descriptor) = index.ordinary_descriptor(value, key, at, None)
        else {
            let (value, absent) = index.lookup_with_absence(value, key, false, at);
            return (value, absent || value.kind.is_nullish());
        };
        if let Descriptor::Accessor {
            get: Some(getter), ..
        } = descriptor
        {
            self.source_accessor_target(getter, targets);
        }
        let value = index.descriptor_value(descriptor);
        (value, value.kind.is_nullish())
    }
}

impl<'a> Index<'a, '_> {
    fn known_getter_abrupt(
        &self,
        receiver: Value,
        key: &Key<'a>,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
    ) -> bool {
        matches!(self.source_property_descriptor(receiver, key, at, class, masks),
            PropertyLookup::Known(Descriptor::Accessor {get: Some(getter), yield_known: true, ..})
                if matches!(self.getter_returns.get(&getter), Some(GetterReturn::Abrupt)))
    }
    fn ordinary_source_property_get(
        &self,
        receiver: Value,
        key: &Key<'a>,
        at: usize,
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        self.ordinary_source_property_get_at(receiver, key, (at, None), class, masks, targets)
    }
    fn ordinary_source_property_get_at(
        &self,
        receiver: Value,
        key: &Key<'a>,
        site: (usize, Option<usize>),
        class: Option<usize>,
        masks: Option<&HashMap<String, FieldMask>>,
        targets: &mut Vec<Node<'a>>,
    ) -> (Value, bool) {
        let (at, _) = site;
        if let PropertyLookup::Known(Descriptor::Accessor {
            get: Some(getter),
            yield_known: true,
            ..
        }) = self.source_property_descriptor_at(receiver, key, site, class, masks)
        {
            targets.push(self.nodes[getter].node);
            if matches!(
                source_function(self.nodes[getter].node),
                Some(Function::Ordinary | Function::Arrow)
            ) {
                match self.getter_returns.get(&getter) {
                    Some(GetterReturn::Abrupt) => return (Value::UNKNOWN, true),
                    Some(GetterReturn::Value(value))
                        if !self.constant_return_ready(
                            *value,
                            self.nodes[getter].node.start_byte(),
                            at,
                        ) =>
                    {
                        return (Value::UNKNOWN, false);
                    }
                    _ => {}
                }
            }
        }
        (
            self.coercion_get_at(receiver, key, site, class, masks, targets)
                .0,
            false,
        )
    }
    fn finite_index_candidates(&self, value: Value, count: u64, class: Option<usize>) -> Vec<u64> {
        let mut positions = Vec::new();
        let mut visited = HashSet::new();
        let roots = [
            Some(value),
            class.map(|class| Value {
                kind: Kind::Object,
                root: Some(Root::InstanceFields(class)),
            }),
            class.map(|class| Value {
                kind: Kind::Object,
                root: Some(Root::FunctionPrototype(class)),
            }),
        ];
        for mut current in roots.into_iter().flatten() {
            for _ in 0..32 {
                if let Some(root) = current.root {
                    if !visited.insert(root) {
                        break;
                    }
                    if let Some(keys) = self.indexed_keys.get(&root) {
                        positions.extend(
                            keys.iter()
                                .filter(|(position, _)| *position < count)
                                .map(|(position, _)| *position),
                        );
                    }
                }
                current = self.get_prototype(current);
                if matches!(current.kind, Kind::Unknown | Kind::Null | Kind::Undefined) {
                    break;
                }
            }
        }
        positions
    }
    fn raw_length(&self, value: Value) -> Option<u64> {
        if let Kind::Unsigned(length) = value.kind {
            return Some(length);
        }
        if value.kind.is_nullish() {
            return Some(0);
        }
        let Root::Node(id) = value.root? else {
            return None;
        };
        let node = self.nodes[id].node;
        match node.kind() {
            "true" => Some(1),
            "false" | "null" => Some(0),
            "number" => self
                .expression_key(node)
                .as_ref()
                .and_then(canonical_index_key),
            "string" | "template_string" => {
                let string = self.string_key(node)?;
                if string.is_empty() {
                    Some(0)
                } else {
                    canonical_index_key(&Key::Name(string))
                }
            }
            _ => None,
        }
    }
}
fn canonical_index_key(key: &Key<'_>) -> Option<u64> {
    let Key::Name(name) = key else { return None };
    if name.is_empty()
        || name.len() > 16
        || name.len() > 1 && name.starts_with('0')
        || !name.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    name.parse::<u64>()
        .ok()
        .filter(|value| *value <= 9_007_199_254_740_991)
}
impl Index<'_, '_> {
    // ToBoolean does not invoke conversion hooks. Unsupported scalar operations
    // remain unknown instead of adding a source expression evaluator.
    fn literal_truthiness(&self, value: Value) -> Option<bool> {
        if value.kind.is_nullish() {
            return Some(false);
        }
        if matches!(value.kind, Kind::Symbol(_) | Kind::UniqueSymbol(_))
            || self.coercion_value_return(value) == CoercionReturn::Object
        {
            return Some(true);
        }
        let Root::Node(id) = value.root? else {
            return None;
        };
        let node = self.nodes[id].node;
        match node.kind() {
            "true" => Some(true),
            "false" | "null" => Some(false),
            "string" | "template_string" => self.string_key(node).map(|text| !text.is_empty()),
            "number" => match self.expression_key(node) {
                Some(Key::Name(digits)) => Some(digits.as_ref() != "0"),
                _ => None,
            },
            _ => None,
        }
    }
    fn iterator_done_ready(&self, result: Value, callback: usize, at: usize) -> bool {
        let key = Key::Name(Cow::Borrowed("done"));
        let returned_ready = |value: usize, callback: usize| {
            self.constant_return_ready(value, callback, at)
                || self.values[value].kind.is_nullish()
                    && matches!(self.nodes[value].node.kind(), "identifier" | "undefined")
                    && self
                        .visibility
                        .binding_at(
                            text(self.nodes[value].node, self.source),
                            self.nodes[value].node.start_byte(),
                        )
                        .is_none()
        };
        match self.ordinary_descriptor(result, &key, at, None) {
            PropertyLookup::Known(Descriptor::Data(value, _)) => returned_ready(value, callback),
            PropertyLookup::Known(Descriptor::Accessor { get: None, .. }) => true,
            PropertyLookup::Known(Descriptor::Accessor {
                get: Some(getter),
                yield_known: true,
                ..
            }) => match self.getter_returns.get(&getter) {
                Some(GetterReturn::Undefined) => true,
                Some(GetterReturn::Value(value)) => {
                    returned_ready(*value, self.nodes[getter].node.start_byte())
                }
                _ => false,
            },
            _ => self.lookup_with_absence(result, &key, false, at).1,
        }
    }
}
