//! Source proof for simple, stable module-level values and re-exports.

use rgctl_plugin_api::{PythonModuleBinding, Symbol, SymbolType};
use rgctl_plugin_helpers::{python_source_location, record_symbol_spans};
use std::borrow::Cow;
use std::collections::HashMap;
use tree_sitter::Node;

enum Definition<'tree, 'src> {
    Declaration(usize),
    TypeClass(usize),
    AnnotationImport(usize),
    Function(usize, bool),
    Assignment {
        assignment: Node<'tree>,
        name: Node<'tree>,
        value: &'src str,
        construction: bool,
    },
}

struct Binding<'tree, 'src> {
    definition: Option<Definition<'tree, 'src>>,
    unambiguous: bool,
}

#[derive(Default)]
pub(crate) struct ModuleBindings<'tree, 'src> {
    definitions: HashMap<Cow<'src, str>, Binding<'tree, 'src>>,
    unknown: bool,
    class_methods: Vec<(usize, bool)>,
}

impl<'tree, 'src> ModuleBindings<'tree, 'src> {
    fn record(
        &mut self,
        name: impl Into<Cow<'src, str>>,
        definition: Option<Definition<'tree, 'src>>,
    ) {
        use std::collections::hash_map::Entry;
        match self.definitions.entry(name.into()) {
            Entry::Vacant(entry) => {
                entry.insert(Binding {
                    definition,
                    unambiguous: true,
                });
            }
            Entry::Occupied(mut entry) => {
                let previous = entry.get_mut();
                if previous.definition.is_none() {
                    previous.definition = definition;
                }
                previous.unambiguous = false;
            }
        }
    }

    pub(crate) fn declare(&mut self, node: Node<'tree>, source: &'src [u8], index: Option<usize>) {
        if let Some(name) = node
            .child_by_field_name("name")
            .and_then(|name| name.utf8_text(source).ok())
        {
            self.record(name, index.map(Definition::Declaration));
        }
    }

    pub(crate) fn declare_function(&mut self, node: Node<'tree>, source: &'src [u8], index: usize) {
        let direct = node
            .parent()
            .is_some_and(|parent| parent.kind() == "module");
        if let Some(name) = node
            .child_by_field_name("name")
            .and_then(|name| name.utf8_text(source).ok())
        {
            self.record(
                name,
                direct.then(|| Definition::Function(index, invokes_first_parameter(node, source))),
            );
        }
    }

    pub(crate) fn class_method(&mut self, function: Node<'tree>, source: &'src [u8], index: usize) {
        if crate::backend_calls::is_first_class_method(function, source) {
            self.class_methods.push((
                index,
                crate::backend_calls::awaits_wrapped_callback(function, source),
            ));
        }
    }

    pub(crate) fn declare_class(&mut self, node: Node<'tree>, source: &'src [u8], index: usize) {
        let explicit_metaclass = node
            .child_by_field_name("superclasses")
            .is_some_and(|bases| {
                let mut cursor = bases.walk();
                bases.named_children(&mut cursor).any(|base| {
                    base.kind() == "keyword_argument"
                        && base
                            .child_by_field_name("name")
                            .is_some_and(|name| name.utf8_text(source) == Ok("metaclass"))
                })
            });
        let direct = node
            .parent()
            .is_some_and(|parent| parent.kind() == "module");
        if direct && explicit_metaclass {
            if let Some(name) = node
                .child_by_field_name("name")
                .and_then(|name| name.utf8_text(source).ok())
            {
                self.record(name, Some(Definition::TypeClass(index)));
            }
        } else {
            self.declare(node, source, direct.then_some(index));
        }
    }

    pub(crate) fn imports(
        &mut self,
        statement: Node<'tree>,
        source: &[u8],
        first: usize,
        symbols: &[Symbol],
    ) {
        if statement.child_by_field_name("module_name").is_some()
            && symbols.iter().any(|symbol| symbol.import_binding.is_none())
        {
            self.unknown = true; // A wildcard import may replace any exported name.
        }
        let direct = statement
            .parent()
            .is_some_and(|parent| parent.kind() == "module");
        let annotation_only = statement.parent().is_some_and(|body| {
            body.kind() == "block"
                && body.parent().is_some_and(|guard| {
                    guard.kind() == "if_statement"
                        && guard
                            .parent()
                            .is_some_and(|parent| parent.kind() == "module")
                        && guard.child_by_field_name("consequence") == Some(body)
                        && guard
                            .child_by_field_name("condition")
                            .is_some_and(|condition| {
                                matches!(
                                    condition.utf8_text(source),
                                    Ok("TYPE_CHECKING" | "typing.TYPE_CHECKING")
                                )
                            })
                })
        });
        for (offset, symbol) in symbols.iter().enumerate() {
            let Some(binding) = &symbol.import_binding else {
                continue;
            };
            let stable = direct && !binding.type_only;
            self.record(
                binding.local.to_string(),
                if stable {
                    Some(Definition::Declaration(first + offset))
                } else {
                    annotation_only.then_some(Definition::AnnotationImport(first + offset))
                },
            );
        }
    }

    pub(crate) fn observe_write(&mut self, node: Node<'tree>, source: &'src [u8]) {
        match node.kind() {
            "global_statement" | "delete_statement" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    self.invalidate_target(child, source);
                }
            }
            "match_statement" => self.unknown = true,
            "assignment"
            | "augmented_assignment"
            | "named_expression"
            | "for_statement"
            | "as_pattern_target"
            | "type_alias_statement" => {
                let target = node
                    .child_by_field_name("left")
                    .or_else(|| node.child_by_field_name("name"))
                    .or_else(|| node.named_child(0));
                let Some(target) = target else { return };
                let direct = node.kind() == "assignment"
                    && node.parent().is_some_and(|parent| {
                        parent.kind() == "expression_statement"
                            && parent
                                .parent()
                                .is_some_and(|module| module.kind() == "module")
                    });
                if direct
                    && target.kind() == "identifier"
                    && let Ok(name) = target.utf8_text(source)
                    && let Some(value) = node.child_by_field_name("right")
                    && let Some(written) = (if value.kind() == "call" {
                        value.child_by_field_name("function")
                    } else {
                        Some(value)
                    })
                    .filter(|name| name.kind() == "identifier")
                    .and_then(|name| name.utf8_text(source).ok())
                {
                    self.record(
                        name,
                        Some(Definition::Assignment {
                            assignment: node,
                            name: target,
                            value: written,
                            construction: value.kind() == "call",
                        }),
                    );
                } else {
                    self.invalidate_target(target, source);
                }
            }
            _ => {}
        }
    }

    fn invalidate_target(&mut self, node: Node<'tree>, source: &'src [u8]) {
        let mut pending = vec![node];
        while let Some(node) = pending.pop() {
            match node.kind() {
                "identifier" => {
                    if let Ok(name) = node.utf8_text(source) {
                        self.record(name, None);
                    }
                }
                "attribute" | "subscript" => {
                    pending.extend(
                        node.child_by_field_name("object")
                            .or_else(|| node.child_by_field_name("value")),
                    );
                }
                "pattern_list" | "tuple_pattern" | "list_pattern" | "list_splat_pattern"
                | "as_pattern_target" | "expression_list" | "tuple" | "list" | "type" => {
                    let mut cursor = node.walk();
                    pending.extend(node.named_children(&mut cursor));
                }
                _ => {}
            }
        }
    }

    pub(crate) fn finish(self, symbols: &mut Vec<Symbol>, file: &str) {
        if !self.unknown && !self.definitions.contains_key("classmethod") {
            for (index, awaits_callback) in self.class_methods {
                symbols[index].python_class_method = true;
                symbols[index].python_awaits_callback = awaits_callback;
            }
        }
        // Keep append order stable even when the hash seed changes.
        let mut instances = Vec::new();
        for (name, binding) in self.definitions {
            let proven = binding.unambiguous && !self.unknown;
            match binding.definition {
                Some(Definition::Declaration(index)) => {
                    let symbol = &mut symbols[index];
                    let fact = if !proven {
                        PythonModuleBinding::Blocked
                    } else if symbol.symbol_type == SymbolType::Class {
                        PythonModuleBinding::Class
                    } else {
                        PythonModuleBinding::Import
                    };
                    symbol.python_module_binding = Some(Box::new(fact));
                }
                Some(Definition::TypeClass(index)) => {
                    symbols[index].python_module_binding = Some(Box::new(if proven {
                        PythonModuleBinding::TypeClass
                    } else {
                        PythonModuleBinding::Blocked
                    }));
                }
                Some(Definition::AnnotationImport(index)) => {
                    symbols[index].python_module_binding = Some(Box::new(if proven {
                        PythonModuleBinding::AnnotationImport
                    } else {
                        PythonModuleBinding::Blocked
                    }));
                }
                Some(Definition::Function(index, invokes_first_parameter)) => {
                    symbols[index].python_module_binding = Some(Box::new(if proven {
                        PythonModuleBinding::Function {
                            invokes_first_parameter,
                        }
                    } else {
                        PythonModuleBinding::Blocked
                    }));
                }
                Some(Definition::Assignment {
                    assignment,
                    name: token,
                    value,
                    construction,
                }) => {
                    let mut symbol = Symbol {
                        name: name.into_owned(),
                        symbol_type: SymbolType::Variable,
                        location: python_source_location(assignment, file),
                        language: Some("python".into()),
                        python_module_binding: Some(Box::new(if proven {
                            if construction {
                                PythonModuleBinding::Instance(value.into())
                            } else {
                                PythonModuleBinding::Alias(value.into())
                            }
                        } else {
                            PythonModuleBinding::Blocked
                        })),
                        ..Default::default()
                    };
                    record_symbol_spans(&mut symbol, assignment, Some(token));
                    instances.push(symbol);
                }
                None => {}
            }
        }
        instances.sort_unstable_by_key(|symbol| symbol.start_byte);
        symbols.extend(instances);
    }
}

// A synchronous, undecorated function that directly calls its first positional
// formal in its sole executable statement. Passing the value onward is not proof.
fn invokes_first_parameter(node: Node<'_>, source: &[u8]) -> bool {
    let mut cursor = node.walk();
    if node
        .children(&mut cursor)
        .any(|child| child.kind() == "async")
    {
        return false;
    }
    let Some(parameters) = node.child_by_field_name("parameters") else {
        return false;
    };
    if parameters.named_child_count() != 1 {
        return false;
    }
    let Some(first) = parameters.named_child(0) else {
        return false;
    };
    let parameter = if first.kind() == "identifier" {
        Some(first)
    } else if matches!(
        first.kind(),
        "typed_parameter" | "default_parameter" | "typed_default_parameter"
    ) {
        first
            .child_by_field_name("name")
            .or_else(|| first.named_child(0))
    } else {
        None
    };
    let Some(parameter) = parameter.filter(|name| name.kind() == "identifier") else {
        return false;
    };
    let Some(body) = node.child_by_field_name("body") else {
        return false;
    };
    let mut cursor = body.walk();
    let mut statements = body
        .named_children(&mut cursor)
        .filter(|statement| !statement.is_extra())
        .peekable();
    if statements.peek().is_some_and(|statement| {
        statement.kind() == "expression_statement"
            && statement
                .named_child(0)
                .is_some_and(|expr| expr.kind() == "string")
    }) {
        statements.next();
    }
    let Some(statement) = statements.next() else {
        return false;
    };
    if statements.next().is_some()
        || !matches!(
            statement.kind(),
            "expression_statement" | "return_statement"
        )
    {
        return false;
    }
    statement
        .named_child(0)
        .filter(|call| {
            call.kind() == "call"
                && call
                    .child_by_field_name("arguments")
                    .is_some_and(|args| args.named_child_count() == 0)
        })
        .and_then(|call| call.child_by_field_name("function"))
        .filter(|callee| callee.kind() == "identifier")
        .is_some_and(|callee| callee.utf8_text(source).ok() == parameter.utf8_text(source).ok())
}
