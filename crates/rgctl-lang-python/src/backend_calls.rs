//! Bind class receivers loaded by literal importlib calls and simple factories.

use rgctl_plugin_api::{
    BindingVisibility, ImportCall, ImportCallIndex, PythonImportedClass, Symbol,
};
use std::collections::HashMap;
use tree_sitter::Node;

struct Loader<'a> {
    import: ImportCall,
    prefix: &'a str,
    suffix: Option<&'a str>,
    export: &'a str,
}

struct Factory<'a> {
    at: u32,
    loader: Loader<'a>,
}

pub(crate) struct BackendCalls<'a> {
    factories: HashMap<&'a str, Factory<'a>>,
}

impl<'a> BackendCalls<'a> {
    pub(crate) fn new(root: Node<'_>, source: &'a [u8], imports: &ImportCallIndex<'_>) -> Self {
        let mut cursor = root.walk();
        let factories = root
            .named_children(&mut cursor)
            .filter(|node| node.kind() == "function_definition")
            .filter_map(|function| {
                let mut cursor = function.walk();
                if function
                    .children(&mut cursor)
                    .any(|child| child.kind() == "async")
                {
                    return None;
                }
                let name = function
                    .child_by_field_name("name")?
                    .utf8_text(source)
                    .ok()?;
                let parameters = function.child_by_field_name("parameters")?;
                let formal = only_child(parameters)?.utf8_text(source).ok()?;
                if only_child(parameters)?.kind() != "identifier" {
                    return None;
                }
                let body = only_child(function.child_by_field_name("body")?)?;
                let target = (body.kind() == "return_statement")
                    .then(|| only_child(body))
                    .flatten()?;
                let loader = loader(target, source, imports, Some(formal))?;
                loader.suffix?;
                Some((
                    name,
                    Factory {
                        at: function.start_byte() as u32,
                        loader,
                    },
                ))
            })
            .collect();
        Self { factories }
    }

    pub(crate) fn receiver(
        &self,
        root: Node<'_>,
        call: Node<'_>,
        source: &'a [u8],
        caller: &Symbol,
        imports: &ImportCallIndex<'_>,
        values: &BindingVisibility<'_>,
    ) -> Option<PythonImportedClass> {
        let function = call.child_by_field_name("function")?;
        let receiver = function.child_by_field_name("object")?;
        if function.kind() != "attribute" || receiver.kind() != "identifier" {
            return None;
        }
        let binding = values.binding_at(receiver.utf8_text(source).ok()?, call.start_byte())?;
        if binding.function.and_then(|at| u32::try_from(at).ok()) != caller.start_byte {
            return None;
        }
        let assignment =
            root.named_descendant_for_byte_range(binding.declaration.0, binding.declaration.1)?;
        // Only the straight-line binding observer starts a binding at the
        // assignment's end. A hoisted lexical declaration does not prove
        // which branch supplied the value.
        if assignment.kind() != "assignment"
            || binding.visibility.0 != assignment.end_byte()
            || assignment.end_byte() >= call.start_byte()
        {
            return None;
        }
        let rhs = assignment.child_by_field_name("right")?;
        let (loader, factory, module) = if rhs.kind() == "attribute" {
            let loader = loader(rhs, source, imports, None)?;
            if values
                .binding_at(&loader.import.local, rhs.start_byte())
                .is_some()
            {
                return None;
            }
            let module = loader.prefix.to_owned();
            (loader, None, module)
        } else {
            let callee = rhs.child_by_field_name("function")?;
            if rhs.kind() != "call" || callee.kind() != "identifier" {
                return None;
            }
            let name = callee.utf8_text(source).ok()?;
            if values.binding_at(name, rhs.start_byte()).is_some() {
                return None;
            }
            let factory = self.factories.get(name)?;
            if factory.at as usize >= rhs.start_byte() {
                return None;
            }
            let argument = only_child(rhs.child_by_field_name("arguments")?)?;
            let key = literal(argument, source)?;
            if !identifier(key) {
                return None;
            }
            let module = format!("{}{key}{}", factory.loader.prefix, factory.loader.suffix?);
            let loader = Loader {
                import: factory.loader.import.clone(),
                prefix: factory.loader.prefix,
                suffix: None,
                export: factory.loader.export,
            };
            (loader, Some((name.into(), factory.at)), module)
        };
        if !module.split('.').all(identifier) {
            return None;
        }
        Some(PythonImportedClass {
            loader: loader.import,
            factory,
            module: module.into(),
            export: loader.export.into(),
        })
    }
}

fn loader<'a>(
    attribute: Node<'_>,
    source: &'a [u8],
    imports: &ImportCallIndex<'_>,
    formal: Option<&str>,
) -> Option<Loader<'a>> {
    if attribute.kind() != "attribute" {
        return None;
    }
    let export = attribute
        .child_by_field_name("attribute")?
        .utf8_text(source)
        .ok()?;
    let call = attribute.child_by_field_name("object")?;
    if call.kind() != "call" {
        return None;
    }
    let callee = call.child_by_field_name("function")?;
    let (name, member) = match callee.kind() {
        "identifier" => (callee.utf8_text(source).ok()?, None),
        "attribute" => {
            let module = callee.child_by_field_name("object")?;
            let member = callee
                .child_by_field_name("attribute")?
                .utf8_text(source)
                .ok()?;
            if module.kind() != "identifier" || member != "import_module" {
                return None;
            }
            (module.utf8_text(source).ok()?, Some(member))
        }
        _ => return None,
    };
    let import = imports.select(name, member, callee.start_byte() as u32)?;
    if import.unresolved || formal == Some(name) {
        return None;
    }
    let argument = only_child(call.child_by_field_name("arguments")?)?;
    if let Some(formal) = formal {
        if argument.kind() != "string" {
            return None;
        }
        let text = argument.utf8_text(source).ok()?.strip_prefix('f')?;
        let text = unquoted(text)?;
        let (prefix, rest) = text.split_once('{')?;
        let (written, suffix) = rest.split_once('}')?;
        (written == formal).then_some(Loader {
            import,
            prefix,
            suffix: Some(suffix),
            export,
        })
    } else {
        Some(Loader {
            import,
            prefix: literal(argument, source)?,
            suffix: None,
            export,
        })
    }
}

pub(crate) fn only_child(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let mut children = node
        .named_children(&mut cursor)
        .filter(|child| !child.is_extra());
    let child = children.next()?;
    children.next().is_none().then_some(child)
}

fn literal<'a>(node: Node<'_>, source: &'a [u8]) -> Option<&'a str> {
    if node.kind() != "string" {
        return None;
    }
    unquoted(node.utf8_text(source).ok()?)
}

fn unquoted(text: &str) -> Option<&str> {
    let quote = text.chars().next()?;
    if !matches!(quote, '\'' | '"') {
        return None;
    }
    text.strip_prefix(quote)?.strip_suffix(quote)
}

fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// A class method with a single explicit callback, awaited by a local async
/// wrapper. The exact two-statement body proves that the wrapper is invoked.
pub(crate) fn awaits_wrapped_callback(function: Node<'_>, source: &[u8]) -> bool {
    fn async_function(function: Node<'_>) -> bool {
        let mut cursor = function.walk();
        function
            .children(&mut cursor)
            .any(|child| child.kind() == "async")
    }

    fn returned_awaited_name<'a>(statement: Node<'_>, source: &'a [u8]) -> Option<&'a str> {
        if statement.kind() != "return_statement" {
            return None;
        }
        let value = only_child(statement)?;
        if value.kind() != "await" {
            return None;
        }
        let call = only_child(value)?;
        let name = call.child_by_field_name("function")?;
        if call.kind() != "call"
            || name.kind() != "identifier"
            || call.child_by_field_name("arguments")?.named_child_count() != 0
        {
            return None;
        }
        name.utf8_text(source).ok()
    }

    let Some(parameters) = function.child_by_field_name("parameters") else {
        return false;
    };
    if !async_function(function)
        || parameters.named_child_count() != 2
        || parameters
            .named_child(0)
            .is_none_or(|name| name.kind() != "identifier")
    {
        return false;
    }
    let Some(callback) = parameters
        .named_child(1)
        .filter(|name| name.kind() == "identifier")
        .and_then(|name| name.utf8_text(source).ok())
    else {
        return false;
    };
    let Some(body) = function.child_by_field_name("body") else {
        return false;
    };
    let mut cursor = body.walk();
    let mut statements = body
        .named_children(&mut cursor)
        .filter(|node| !node.is_extra());
    let Some(wrapper) = statements
        .next()
        .filter(|node| node.kind() == "function_definition")
    else {
        return false;
    };
    let Some(wrapper_name) = wrapper
        .child_by_field_name("name")
        .and_then(|name| name.utf8_text(source).ok())
    else {
        return false;
    };
    if wrapper_name == callback
        || !async_function(wrapper)
        || !wrapper
            .child_by_field_name("parameters")
            .is_some_and(|params| params.named_child_count() == 0)
    {
        return false;
    }
    let awaited = wrapper
        .child_by_field_name("body")
        .and_then(only_child)
        .and_then(|statement| returned_awaited_name(statement, source));
    awaited == Some(callback)
        && statements
            .next()
            .and_then(|statement| returned_awaited_name(statement, source))
            == Some(wrapper_name)
        && statements.next().is_none()
}

pub(crate) fn is_first_class_method(function: Node<'_>, source: &[u8]) -> bool {
    let Some(decorated) = function
        .parent()
        .filter(|parent| parent.kind() == "decorated_definition")
    else {
        return false;
    };
    let Some(body) = decorated.parent().filter(|parent| parent.kind() == "block") else {
        return false;
    };
    if !body
        .parent()
        .is_some_and(|class| class.kind() == "class_definition")
    {
        return false;
    }
    let Some(name) = function
        .child_by_field_name("name")
        .and_then(|name| name.utf8_text(source).ok())
    else {
        return false;
    };
    let mut cursor = body.walk();
    let mut statements = body
        .named_children(&mut cursor)
        .filter(|node| !node.is_extra());
    if statements.next() != Some(decorated)
        || !statements.all(|statement| {
            let declaration = if statement.kind() == "decorated_definition" {
                statement.child_by_field_name("definition")
            } else {
                Some(statement)
            };
            declaration.is_some_and(|declaration| {
                declaration.kind() == "pass_statement"
                    || (declaration.kind() == "function_definition"
                        && declaration
                            .child_by_field_name("name")
                            .is_some_and(|other| {
                                other.utf8_text(source).is_ok_and(|other| other != name)
                            }))
            })
        })
    {
        return false;
    }
    let mut cursor = decorated.walk();
    let mut decorators = decorated
        .named_children(&mut cursor)
        .filter(|node| node.kind() == "decorator");
    decorators.next().and_then(only_child).is_some_and(|name| {
        name.kind() == "identifier" && name.utf8_text(source) == Ok("classmethod")
    }) && decorators.next().is_none()
}
