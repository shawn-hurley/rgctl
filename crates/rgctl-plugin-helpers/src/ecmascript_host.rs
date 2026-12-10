//! Source-proven module loading and CommonJS export bindings.
use super::ecmascript::{
    ecmascript_function_symbol_name, identifier_name, module_binding_symbol, module_string_value,
};
use rgctl_plugin_api::{BindingVisibility, LexicalCallTargets, Symbol};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use tree_sitter::Node;
fn text<'s>(node: Node<'_>, source: &'s [u8]) -> Option<&'s str> {
    node.utf8_text(source).ok()
}
fn unparen(mut node: Node<'_>) -> Node<'_> {
    for _ in 0..2048 {
        if node.kind() != "parenthesized_expression" {
            break;
        }
        let Some(inner) = node.named_child(0) else {
            break;
        };
        node = inner;
    }
    node
}
fn commonjs(root: Node<'_>, _source: &[u8], file: &str) -> bool {
    use super::ecmascript_module_resolution::{EcmaModuleResolver, HostProfile};
    let profile = EcmaModuleResolver::default().host_profile(file);
    match profile {
        HostProfile::Esm | HostProfile::Unknown => false,
        HostProfile::CommonJs
            if matches!(
                Path::new(file).extension().and_then(|e| e.to_str()),
                Some("cjs" | "cts")
            ) =>
        {
            true
        }
        HostProfile::CommonJs | HostProfile::Generic => !root
            .named_children(&mut root.walk())
            .any(|n| matches!(n.kind(), "import_statement" | "export_statement")),
    }
}
fn module_argument(call: Node<'_>, source: &[u8]) -> Option<String> {
    let args = call.child_by_field_name("arguments")?;
    let mut cursor = args.walk();
    let arg = args
        .named_children(&mut cursor)
        .find(|n| n.kind() != "comment")?;
    if arg.kind() != "string"
        && !(arg.kind() == "template_string" && {
            let mut cursor = arg.walk();
            !arg.named_children(&mut cursor)
                .any(|child| child.kind() == "template_substitution")
        })
    {
        return None;
    }
    module_string_value(text(arg, source)?)
}
fn target_name(node: Node<'_>, source: &[u8]) -> Option<String> {
    let node = unparen(node);
    if node.kind() == "identifier" {
        return text(node, source).map(str::to_owned);
    }
    ecmascript_function_symbol_name(node, source).or_else(|| {
        node.child_by_field_name("name")
            .and_then(|n| text(n, source))
            .map(str::to_owned)
    })
}
fn export_slot<'a>(
    node: Node<'a>,
    source: &[u8],
    values: &BindingVisibility<'_>,
) -> Option<(Option<String>, Node<'a>)> {
    let node = unparen(node);
    if node.kind() != "member_expression" {
        return None;
    }
    let object = node.child_by_field_name("object")?;
    let key = node.child_by_field_name("property")?;
    let property = text(key, source)?;
    if object.kind() == "identifier"
        && text(object, source) == Some("module")
        && property == "exports"
        && !values.contains("module", node.start_byte())
    {
        return Some((None, key));
    }
    if object.kind() == "identifier"
        && text(object, source) == Some("exports")
        && !values.contains("exports", node.start_byte())
    {
        return Some((Some(property.into()), key));
    }
    if object.kind() == "member_expression"
        && export_slot(object, source, values).is_some_and(|(member, _)| member.is_none())
    {
        return Some((Some(property.into()), key));
    }
    None
}
/// The source reference underlying a call, including nested namespace members.
pub fn import_reference<'s>(
    mut node: Node<'_>,
    source: &'s [u8],
) -> Option<(&'s str, Option<String>)> {
    let mut members = Vec::new();
    for _ in 0..2048 {
        node = unparen(node);
        if node.kind() != "member_expression" {
            let local = text(node, source).filter(|_| node.kind() == "identifier")?;
            members.reverse();
            return Some((local, (!members.is_empty()).then(|| members.join("."))));
        }
        let property = node
            .child_by_field_name("property")?
            .utf8_text(source)
            .ok()?;
        members.push(property);
        node = node.child_by_field_name("object")?;
    }
    None
}

pub fn extract(root: Node<'_>, source: &[u8], file: &str, language: &str) -> Vec<Symbol> {
    static JS: rgctl_plugin_api::LanguageSemantics = rgctl_plugin_api::LanguageSemantics::new(
        "javascript",
        rgctl_plugin_api::CallNamespace::Values,
        true,
        super::ecmascript_bindings::observe,
    );
    static TS: rgctl_plugin_api::LanguageSemantics = rgctl_plugin_api::LanguageSemantics::new(
        "typescript",
        rgctl_plugin_api::CallNamespace::Values,
        true,
        super::ecmascript_bindings::observe,
    );
    let mut bindings =
        LexicalCallTargets::with_semantics(if language == "typescript" { &TS } else { &JS });
    let host = commonjs(root, source, file);
    let mut calls = Vec::new();
    let mut declarations = Vec::new();
    let mut assignments = Vec::new();
    let mut factories = HashSet::new();
    let mut owners = HashMap::new();
    let mut scopes = HashMap::new();
    let mut ordinals: HashMap<(String, String), usize> = HashMap::new();
    let mut require_clauses = Vec::new();
    let mut pending = vec![(root, 0usize, String::new())];
    while let Some((node, depth, mut owner)) = pending.pop() {
        if depth > 2048 {
            continue;
        }
        let callable = super::ecmascript::is_ecmascript_function_node(node);
        if callable
            || matches!(
                node.kind(),
                "class" | "class_declaration" | "abstract_class_declaration"
            )
        {
            let name = node
                .child_by_field_name("name")
                .and_then(|n| text(n, source))
                .map(str::to_owned)
                .or_else(|| super::ecmascript::bound_function_expression_name(node, source))
                .unwrap_or_else(|| "anonymous".into());
            let ordinal = ordinals.entry((owner.clone(), name.clone())).or_default();
            owner = format!("{owner}/{name}#{}", *ordinal);
            *ordinal += 1;
            if callable {
                owners.insert(node.start_byte(), owner.clone());
            }
        }
        if matches!(
            node.kind(),
            "statement_block"
                | "switch_body"
                | "catch_clause"
                | "for_statement"
                | "for_in_statement"
                | "internal_module"
        ) {
            let role = node.kind().to_owned();
            let ordinal = ordinals.entry((owner.clone(), role.clone())).or_default();
            owner = format!("{owner}/{role}#{}", *ordinal);
            *ordinal += 1;
            scopes.insert((node.start_byte(), node.end_byte()), owner.clone());
        }
        bindings.observe(node, source);
        if matches!(
            node.kind(),
            "import_specifier" | "namespace_import" | "import_clause" | "import_require_clause"
        ) {
            let local = match node.kind() {
                "import_specifier" => node
                    .child_by_field_name("alias")
                    .or_else(|| node.child_by_field_name("name")),
                _ => node.named_child(0).filter(|n| n.kind() == "identifier"),
            };
            if let Some(local) = local {
                bindings.bind_value_in_range(
                    local,
                    node,
                    source,
                    bindings
                        .current_scope_range()
                        .map_or(root.start_byte(), |(start, _)| start),
                    bindings
                        .current_scope_range()
                        .map_or(root.end_byte(), |(_, end)| end),
                );
            }
        }
        match node.kind() {
            "import_require_clause" => require_clauses.push(node),
            "call_expression" => calls.push(node),
            "variable_declarator" => declarations.push(node),
            "assignment_expression" => assignments.push(node),
            "import_statement" => {
                for symbol in
                    super::ecmascript::extract_import_symbols(node, source, file, language)
                {
                    if let Some(binding) = symbol.import_binding.as_ref()
                        && matches!(binding.module.as_deref(), Some("node:module" | "module"))
                        && binding.imported.as_deref() == Some("createRequire")
                        && let Some(start) = symbol.start_byte
                    {
                        factories.insert(start as usize);
                    }
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        let mut children: Vec<_> = node.named_children(&mut cursor).collect();
        children.reverse();
        pending.extend(children.into_iter().map(|n| (n, depth + 1, owner.clone())));
    }
    let values = bindings.value_visibility();
    let mut loaders = HashSet::new();
    for declaration in &declarations {
        if declaration
            .parent()
            .and_then(|p| p.child_by_field_name("kind"))
            .and_then(|n| text(n, source))
            != Some("const")
        {
            continue;
        }
        let Some(name) = declaration
            .child_by_field_name("name")
            .filter(|n| n.kind() == "identifier")
        else {
            continue;
        };
        let Some(value) = declaration
            .child_by_field_name("value")
            .map(unparen)
            .filter(|n| n.kind() == "call_expression")
        else {
            continue;
        };
        let Some(factory) = value
            .child_by_field_name("function")
            .filter(|n| n.kind() == "identifier")
        else {
            continue;
        };
        let Some(binding) =
            text(factory, source).and_then(|name| values.binding_at(name, factory.start_byte()))
        else {
            continue;
        };
        if factories.contains(&binding.declaration.0)
            && value
                .child_by_field_name("arguments")
                .and_then(|a| a.named_child(0))
                .and_then(|n| text(n, source))
                == Some("import.meta.url")
        {
            loaders.insert((name.start_byte(), name.end_byte()));
        }
    }
    let mut mutated = HashSet::new();
    for assignment in &assignments {
        if let Some(left) = assignment
            .child_by_field_name("left")
            .filter(|n| n.kind() == "identifier")
            && let Some(id) = text(left, source)
                .and_then(|name| values.binding_at(name, left.start_byte()))
                .and_then(|b| b.identifier)
        {
            mutated.insert(id);
        }
    }
    let mut symbols = Vec::new();
    for clause in require_clauses {
        if let (Some(name), Some(module)) = (
            clause.named_child(0).filter(|n| n.kind() == "identifier"),
            clause
                .child_by_field_name("source")
                .and_then(|n| text(n, source))
                .and_then(module_string_value),
        ) && let Some(local) = text(name, source)
        {
            symbols.push(module_binding_symbol(
                name,
                file,
                language,
                local,
                Some(&module),
                None,
                false,
                true,
            ));
        }
    }
    for call in calls {
        let Some(function) = call.child_by_field_name("function") else {
            continue;
        };
        let is_dynamic = function.kind() == "import";
        let is_require = function.kind() == "identifier"
            && text(function, source) == Some("require")
            && host
            && !values.contains("require", call.start_byte());
        let is_loader = function.kind() == "identifier"
            && text(function, source)
                .and_then(|name| values.binding_at(name, call.start_byte()))
                .and_then(|b| b.identifier)
                .is_some_and(|id| loaders.contains(&id) && !mutated.contains(&id));
        if !(is_dynamic || is_require || is_loader) {
            continue;
        }
        let Some(module) = module_argument(call, source) else {
            continue;
        };
        let parent = call.parent().filter(|p| {
            p.kind() == "variable_declarator" && p.child_by_field_name("value") == Some(call)
        });
        let pattern = parent.and_then(|p| p.child_by_field_name("name"));
        let local = pattern
            .filter(|n| n.kind() == "identifier")
            .and_then(|n| text(n, source))
            .unwrap_or(&module);
        let mut dependency = module_binding_symbol(
            call,
            file,
            language,
            local,
            Some(&module),
            None,
            false,
            is_require || is_loader,
        );
        dependency.name = module.clone();
        symbols.push(dependency);
        if let Some(pattern) = pattern.filter(|n| n.kind() == "object_pattern") {
            let mut cursor = pattern.walk();
            for entry in pattern.named_children(&mut cursor) {
                let (name, local) = if entry.kind() == "pair_pattern" {
                    (
                        entry.child_by_field_name("key"),
                        entry.child_by_field_name("value"),
                    )
                } else if entry.kind() == "shorthand_property_identifier_pattern" {
                    (Some(entry), Some(entry))
                } else {
                    continue;
                };
                if let (Some(name), Some(local)) = (name, local)
                    && let (Ok(imported), Ok(local_text)) =
                        (name.utf8_text(source), local.utf8_text(source))
                {
                    symbols.push(module_binding_symbol(
                        local,
                        file,
                        language,
                        local_text,
                        Some(&module),
                        Some(imported),
                        false,
                        is_require || is_loader,
                    ));
                }
            }
        }
    }
    if host {
        let mut namespace = None;
        for assignment in assignments {
            let (Some(left), Some(value)) = (
                assignment.child_by_field_name("left"),
                assignment.child_by_field_name("right"),
            ) else {
                continue;
            };
            let Some((member, key)) = export_slot(left, source, &values) else {
                continue;
            };
            if let Some(member) = member {
                if let Some(target) = target_name(value, source) {
                    symbols.push(module_binding_symbol(
                        key,
                        file,
                        language,
                        &member,
                        None,
                        Some(&target),
                        true,
                        false,
                    ));
                    namespace.get_or_insert(left.child_by_field_name("object").unwrap_or(left));
                }
            } else if unparen(value).kind() == "object" {
                namespace = Some(key);
                let value = unparen(value);
                let mut cursor = value.walk();
                for pair in value.named_children(&mut cursor) {
                    let entry = match pair.kind() {
                        "pair" => pair
                            .child_by_field_name("key")
                            .filter(|key| key.kind() == "property_identifier")
                            .zip(pair.child_by_field_name("value"))
                            .and_then(|(key, value)| {
                                Some((
                                    key,
                                    std::borrow::Cow::Borrowed(text(key, source)?),
                                    target_name(value, source)?,
                                ))
                            }),
                        "shorthand_property_identifier" => text(pair, source)
                            .and_then(identifier_name)
                            .map(|name| (pair, name.clone(), name.into_owned())),
                        _ => None,
                    };
                    if let Some((key, member, target)) = entry {
                        symbols.push(module_binding_symbol(
                            key,
                            file,
                            language,
                            &member,
                            None,
                            Some(&target),
                            true,
                            false,
                        ));
                    }
                }
            } else if let Some(target) = target_name(value, source) {
                namespace = None;
                symbols.push(module_binding_symbol(
                    key,
                    file,
                    language,
                    "default",
                    None,
                    Some(&target),
                    true,
                    false,
                ));
            }
        }
        if let Some(node) = namespace {
            symbols.push(module_binding_symbol(
                node, file, language, "default", None, None, true, false,
            ));
        }
    }
    for symbol in &mut symbols {
        if let Some(binding) = symbol.import_binding.as_mut().filter(|b| !b.exported)
            && let Some(at) = symbol.start_byte
            && let Some(lexical) = values.binding_at(&binding.local, at as usize)
        {
            binding.scope = u32::try_from(lexical.visibility.0)
                .ok()
                .zip(u32::try_from(lexical.visibility.1).ok());
            binding.scope_owner = lexical
                .function
                .and_then(|id| owners.get(&id))
                .or_else(|| {
                    (lexical.visibility != (root.start_byte(), root.end_byte()))
                        .then(|| scopes.get(&lexical.visibility))
                        .flatten()
                })
                .map(|name| {
                    format!(
                        "{}{name}",
                        super::qualified_names::file_module(Path::new(file))
                    )
                    .into_boxed_str()
                });
        }
    }
    symbols
}
