//! Shared ECMAScript module and class-heritage extraction for JS/TS plugins.

use rgctl_plugin_api::{ImportBinding, Relation, RelationType, SourceLocation, Symbol, SymbolType};
use std::{borrow::Cow, path::Path};
use tree_sitter::Node;

pub(crate) fn identifier_name(name: &str) -> Option<Cow<'_, str>> {
    if !name.contains('\\') {
        return Some(Cow::Borrowed(name));
    }
    let mut result = String::with_capacity(name.len());
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            result.push(c);
            continue;
        }
        if chars.next()? != 'u' {
            return None;
        }
        let first = chars.next()?;
        let mut code = 0u32;
        if first == '{' {
            let mut digits = 0;
            loop {
                let c = chars.next()?;
                if c == '}' {
                    break;
                }
                digits += 1;
                if digits > 6 {
                    return None;
                }
                code = code.checked_mul(16)?.checked_add(c.to_digit(16)?)?;
            }
            if digits == 0 {
                return None;
            }
        } else {
            code = first.to_digit(16)?;
            for _ in 0..3 {
                code = code * 16 + chars.next()?.to_digit(16)?;
            }
        }
        result.push(char::from_u32(code)?);
    }
    Some(Cow::Owned(result))
}

/// Decoded ECMAScript StringValue used by module specifiers.
pub fn module_string_value(raw: &str) -> Option<String> {
    let mut chars = raw.chars();
    let quote = chars.next()?;
    if !matches!(quote, '\'' | '"' | '`') || !raw.ends_with(quote) {
        return None;
    }
    let body = &raw[quote.len_utf8()..raw.len() - quote.len_utf8()];
    let mut chars = body.chars().peekable();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let escaped = chars.next()?;
        match escaped {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'b' => out.push('\u{0008}'),
            'f' => out.push('\u{000c}'),
            'v' => out.push('\u{000b}'),
            '\n' => {}
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            'u' => {
                let mut digits = String::new();
                if chars.peek() == Some(&'{') {
                    chars.next();
                    for c in chars.by_ref() {
                        if c == '}' {
                            break;
                        }
                        digits.push(c);
                        if digits.len() > 6 {
                            return None;
                        }
                    }
                } else {
                    for _ in 0..4 {
                        digits.push(chars.next()?);
                    }
                }
                let code = u32::from_str_radix(&digits, 16).ok()?;
                out.push(char::from_u32(code)?);
            }
            'x' => {
                let digits: String = chars.by_ref().take(2).collect();
                if digits.len() != 2 {
                    return None;
                }
                out.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
            }
            '0' if !chars.peek().is_some_and(char::is_ascii_digit) => out.push('\0'),
            '0'..='9' => return None,
            other => out.push(other),
        }
    }
    Some(out)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn module_binding_symbol(
    node: Node<'_>,
    file_path: &str,
    language: &str,
    local: &str,
    module: Option<&str>,
    imported: Option<&str>,
    exported: bool,
    commonjs: bool,
) -> Symbol {
    let mut symbol = Symbol {
        name: if exported {
            format!("export-binding:{local}")
        } else {
            module.map_or_else(|| local.to_owned(), |m| format!("{m}:{local}"))
        },
        symbol_type: SymbolType::Import,
        language: Some(rgctl_plugin_api::intern_language_cow(language)),
        location: source_location(node, file_path),
        import_binding: Some(Box::new(ImportBinding {
            local: local.into(),
            target: match (module, imported) {
                (Some(m), Some(n)) => format!("{m}.{n}"),
                (Some(m), None) => m.into(),
                (None, Some(n)) => n.into(),
                (None, None) => local.into(),
            }
            .into_boxed_str(),
            module: module.map(Into::into),
            imported: imported.map(Into::into),
            commonjs,
            target_file: (exported && module.is_none()).then(|| file_path.into()),
            exported,
            ..Default::default()
        })),
        ..Default::default()
    };
    crate::spans::record_symbol_spans(&mut symbol, node, None);
    symbol
}

/// Add typed binding evidence to the existing source export declaration.
/// A single exported binding has one graph declaration, not a duplicate anchor.
pub fn merge_export_declaration(raw: Option<Symbol>, mut bindings: Vec<Symbol>) -> Vec<Symbol> {
    if let Some(mut raw) = raw {
        if bindings.len() == 1 {
            raw.import_binding = bindings.pop().and_then(|symbol| symbol.import_binding);
            vec![raw]
        } else {
            bindings.push(raw);
            bindings
        }
    } else {
        bindings
    }
}

/// Keep inline exported declarations as their actual source nodes. Explicit
/// export specifiers and default aliases retain their separate binding nodes.
/// Exact name spans make this an indexed declaration match, not name inference.
pub fn fold_inline_export_bindings(symbols: &mut Vec<Symbol>) {
    fn name_span(symbol: &Symbol) -> Option<(u32, u32)> {
        let start = symbol.start_byte?;
        let (relative, length) = if let Some(relative) = symbol.name_rel_offset {
            (
                u32::from(relative),
                symbol
                    .name_token_len
                    .map(u32::from)
                    .or_else(|| u32::try_from(symbol.name.len()).ok())?,
            )
        } else {
            symbol.name_span_overflow?
        };
        let start = start.checked_add(relative)?;
        Some((start, start.checked_add(length)?))
    }
    let mut files = std::collections::HashMap::new();
    let file_ids: Vec<_> = symbols
        .iter()
        .map(|symbol| {
            let next = files.len();
            *files.entry(symbol.location.file.as_str()).or_insert(next)
        })
        .collect();
    drop(files);
    let mut declarations = std::collections::HashMap::new();
    for (index, symbol) in symbols.iter().enumerate() {
        if matches!(symbol.symbol_type, SymbolType::Function | SymbolType::Class)
            && let Some((start, end)) = name_span(symbol)
        {
            declarations
                .entry((file_ids[index], start, end))
                .and_modify(|candidate| *candidate = None)
                .or_insert(Some(index));
        }
    }
    let mut folded = vec![false; symbols.len()];
    for index in 0..symbols.len() {
        let symbol = &symbols[index];
        if symbol.symbol_type != SymbolType::Import {
            continue;
        }
        let Some(binding) = symbol.import_binding.as_deref() else {
            continue;
        };
        if !binding.exported
            || binding.type_only
            || binding.commonjs
            || binding.module.is_some()
            || binding.imported.as_deref() != Some(binding.local.as_ref())
            || binding.target.as_ref() != binding.local.as_ref()
            || binding.target_file.as_deref() != Some(symbol.location.file.as_str())
        {
            continue;
        }
        let Some((start, end)) =
            name_span(symbol).or_else(|| symbol.start_byte.zip(symbol.end_byte))
        else {
            continue;
        };
        let Some(&Some(declaration)) = declarations.get(&(file_ids[index], start, end)) else {
            continue;
        };
        if symbols[declaration].import_binding.is_some()
            || symbols[declaration].name.as_str() != binding.local.as_ref()
        {
            continue;
        }
        let binding = symbols[index].import_binding.take();
        symbols[declaration].import_binding = binding;
        folded[index] = true;
    }
    let mut index = 0;
    symbols.retain(|_| {
        let keep = !folded[index];
        index += 1;
        keep
    });
}

/// Extract `Import` symbols from `import_statement` nodes.
pub fn extract_import_symbols(
    node: Node,
    source: &[u8],
    file_path: &str,
    language: &str,
) -> Vec<Symbol> {
    if node.kind() != "import_statement" {
        return Vec::new();
    }

    let text = node.utf8_text(source).unwrap_or("").trim().to_string();
    let is_type_only = text.starts_with("import type")
        || text.starts_with("import typeof")
        || node
            .children(&mut node.walk())
            .any(|c| c.kind() == "type" && c.utf8_text(source).ok() == Some("type"));

    let mut symbols = Vec::new();
    let mut module = None;

    if let Some(src) = node.child_by_field_name("source") {
        module = src.utf8_text(source).ok().and_then(module_string_value);
    } else {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "string" {
                module = child
                    .utf8_text(source)
                    .ok()
                    .map(|s| s.trim_matches(['"', '\'']).to_string());
            }
        }
    }

    let name = module.clone().unwrap_or_else(|| text.clone());
    let mut dependency = import_symbol(
        &name,
        node,
        file_path,
        language,
        is_type_only,
        module.as_deref(),
        None,
        None,
    );
    if let Some(module) = module.as_deref() {
        dependency.import_binding = Some(Box::new(ImportBinding {
            local: name.clone().into(),
            target: module.into(),
            module: Some(module.into()),
            ..Default::default()
        }));
    }
    symbols.push(dependency);

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_import_clause_children(
            child,
            source,
            &name,
            file_path,
            language,
            is_type_only,
            module.as_deref(),
            &mut symbols,
        );
    }

    if symbols.len() > 1 {
        symbols[0].import_binding = None;
    }
    symbols
}

#[allow(clippy::too_many_arguments)]
fn collect_import_clause_children(
    node: Node,
    source: &[u8],
    name: &str,
    file_path: &str,
    language: &str,
    is_type_only: bool,
    module: Option<&str>,
    symbols: &mut Vec<Symbol>,
) {
    match node.kind() {
        "named_imports" => {
            let mut ic = node.walk();
            for spec in node.children(&mut ic) {
                if spec.kind() == "import_specifier" {
                    let local = import_specifier_local_name(spec, source);
                    symbols.push(import_symbol(
                        &format!("{name}:{local}"),
                        spec,
                        file_path,
                        language,
                        is_type_only
                            || spec
                                .utf8_text(source)
                                .is_ok_and(|text| text.trim_start().starts_with("type ")),
                        module,
                        Some(&local),
                        spec.child_by_field_name("name")
                            .and_then(|name| name.utf8_text(source).ok()),
                    ));
                }
            }
        }
        "namespace_import" => {
            if let Some(local) = node
                .child_by_field_name("name")
                .or_else(|| find_child_kind(node, "identifier"))
                .and_then(|n| n.utf8_text(source).ok())
            {
                symbols.push(import_symbol(
                    &format!("{name}:* as {local}"),
                    node,
                    file_path,
                    language,
                    is_type_only,
                    module,
                    Some(local),
                    None,
                ));
            }
        }
        "import_clause" => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.kind() == "identifier" {
                    if let Ok(local) = child.utf8_text(source) {
                        symbols.push(import_symbol(
                            &format!("{name}:{local}"),
                            child,
                            file_path,
                            language,
                            is_type_only,
                            module,
                            Some(local),
                            Some("default"),
                        ));
                    }
                    continue;
                }
                collect_import_clause_children(
                    child,
                    source,
                    name,
                    file_path,
                    language,
                    is_type_only,
                    module,
                    symbols,
                );
            }
        }
        _ => {}
    }
}

/// A default-exported anonymous class has one stable source declaration slot.
/// Other class expressions retain their existing language-owned identity.
pub fn default_export_class_name(node: Node<'_>, source: &[u8]) -> Option<String> {
    if !matches!(
        node.kind(),
        "class" | "class_declaration" | "abstract_class_declaration"
    ) {
        return None;
    }
    if let Some(name) = node.child_by_field_name("name") {
        return name.utf8_text(source).ok().map(str::to_owned);
    }
    let parent = node
        .parent()
        .filter(|parent| parent.kind() == "export_statement")?;
    let mut cursor = parent.walk();
    parent
        .children(&mut cursor)
        .any(|child| child.kind() == "default")
        .then(|| "default".to_owned())
}

/// Source-written named reexports retain both original and exported spellings.
/// Resolution follows these file-local facts through the shared export index.
pub fn extract_reexport_symbols(
    node: Node,
    source: &[u8],
    file_path: &str,
    language: &str,
) -> Vec<Symbol> {
    if node.kind() != "export_statement" {
        return Vec::new();
    }
    let module = node
        .child_by_field_name("source")
        .and_then(|n| n.utf8_text(source).ok())
        .and_then(module_string_value);
    let mut symbols = Vec::new();
    let is_default = {
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .any(|child| child.kind() == "default")
    };
    if let Some(module) = module.as_deref() {
        let namespace = {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .find(|child| child.kind() == "namespace_export")
        };
        let star = {
            let mut cursor = node.walk();
            node.children(&mut cursor).any(|child| child.kind() == "*")
        };
        if let Some(namespace) = namespace {
            let alias = namespace
                .child_by_field_name("name")
                .or_else(|| namespace.named_child(0));
            if let Some(alias) = alias.and_then(|name| name.utf8_text(source).ok()) {
                symbols.push(module_binding_symbol(
                    namespace,
                    file_path,
                    language,
                    alias,
                    Some(module),
                    None,
                    true,
                    false,
                ));
            }
        } else if star {
            symbols.push(module_binding_symbol(
                node,
                file_path,
                language,
                "*",
                Some(module),
                None,
                true,
                false,
            ));
        }
    } else if !is_default && let Some(declaration) = node.child_by_field_name("declaration") {
        if matches!(
            declaration.kind(),
            "function_declaration"
                | "generator_function_declaration"
                | "class_declaration"
                | "abstract_class_declaration"
        ) && let Some(name) = declaration.child_by_field_name("name")
            && let Ok(local) = name.utf8_text(source)
        {
            symbols.push(module_binding_symbol(
                name,
                file_path,
                language,
                local,
                None,
                Some(local),
                true,
                false,
            ));
        } else if matches!(
            declaration.kind(),
            "lexical_declaration" | "variable_declaration"
        ) {
            let mut cursor = declaration.walk();
            for declarator in declaration.named_children(&mut cursor) {
                if declarator.kind() == "variable_declarator"
                    && let Some(name) = declarator
                        .child_by_field_name("name")
                        .filter(|n| n.kind() == "identifier")
                    && let Ok(local) = name.utf8_text(source)
                {
                    symbols.push(module_binding_symbol(
                        name,
                        file_path,
                        language,
                        local,
                        None,
                        Some(local),
                        true,
                        false,
                    ));
                }
            }
        }
    }
    if language == "typescript" {
        let mut cursor = node.walk();
        if node.children(&mut cursor).any(|child| child.kind() == "=")
            && let Some(value) = node
                .child_by_field_name("value")
                .or_else(|| node.named_child(0))
            && let Some(target) = if value.kind() == "identifier" {
                value.utf8_text(source).ok().map(str::to_owned)
            } else {
                ecmascript_function_symbol_name(value, source)
            }
        {
            symbols.push(module_binding_symbol(
                value,
                file_path,
                language,
                "default",
                None,
                Some(&target),
                true,
                false,
            ));
        }
    }
    let mut cursor = node.walk();
    if node
        .children(&mut cursor)
        .any(|child| child.kind() == "default")
    {
        let declaration = node
            .child_by_field_name("declaration")
            .or_else(|| node.child_by_field_name("value"));
        if let Some(mut declaration) = declaration {
            // Grouping preserves the exported callable value and source identity.
            // Keep the actual callable span rather than the enclosing parentheses.
            for _ in 0..2048 {
                if declaration.kind() != "parenthesized_expression" {
                    break;
                }
                let Some(inner) = declaration.named_child(0) else {
                    break;
                };
                declaration = inner;
            }
            let target = if is_ecmascript_function_node(declaration) {
                ecmascript_function_symbol_name(declaration, source)
            } else if declaration.kind() == "identifier" {
                declaration.utf8_text(source).ok().map(str::to_owned)
            } else {
                declaration
                    .child_by_field_name("name")
                    .and_then(|name| name.utf8_text(source).ok())
                    .map(str::to_owned)
                    .or_else(|| default_export_class_name(declaration, source))
            };
            if let Some(target) = target {
                let mut symbol = import_symbol(
                    "export-binding:default",
                    declaration,
                    file_path,
                    language,
                    false,
                    None,
                    Some("default"),
                    Some(&target),
                );
                if let Some(binding) = symbol.import_binding.as_mut() {
                    binding.exported = true;
                    binding.target_file = Some(file_path.into());
                }
                symbols.push(symbol);
            }
        }
    }
    for clause in node.named_children(&mut cursor) {
        if clause.kind() != "export_clause" {
            continue;
        }
        let mut specs = clause.walk();
        for spec in clause.named_children(&mut specs) {
            if spec.kind() != "export_specifier" {
                continue;
            }
            let Some(original) = spec
                .child_by_field_name("name")
                .and_then(|n| n.utf8_text(source).ok())
            else {
                continue;
            };
            let local = spec
                .child_by_field_name("alias")
                .and_then(|n| n.utf8_text(source).ok())
                .unwrap_or(original);
            let type_only = spec
                .utf8_text(source)
                .is_ok_and(|text| text.trim_start().starts_with("type "))
                || node
                    .utf8_text(source)
                    .is_ok_and(|text| text.trim_start().starts_with("export type "));
            let mut symbol = import_symbol(
                &format!("export-binding:{local}"),
                spec,
                file_path,
                language,
                type_only,
                module.as_deref(),
                Some(local),
                Some(original),
            );
            if let Some(binding) = symbol.import_binding.as_mut() {
                binding.exported = true;
                if module.is_none() {
                    binding.target_file = Some(file_path.into());
                }
            }
            symbols.push(symbol);
        }
    }
    symbols
}

/// `Extends` edges from `class_heritage` / `extends_clause` on a class declaration.
/// Extract CommonJS `require('module')` call sites as `Import` symbols.
pub fn extract_cjs_require_symbols(
    root: Node<'_>,
    source: &[u8],
    file_path: &str,
    language: &str,
) -> Vec<Symbol> {
    let mut symbols = crate::ecmascript_host::extract(root, source, file_path, language);
    // Compatibility metadata belongs only to this legacy extraction API.
    // Cold extraction consumes the typed host facts directly.
    for symbol in &mut symbols {
        if let Some(binding) = symbol.import_binding.as_deref().filter(|b| b.commonjs) {
            symbol.metadata = if binding.module.as_deref() == Some(symbol.name.as_str()) {
                serde_json::json!({"language":language,"module_system":"cjs","module":binding.module})
            } else {
                serde_json::json!({"module_system":"cjs"})
            };
        }
    }
    symbols
}

pub fn extract_class_extends_relations(
    class_node: Node,
    source: &[u8],
    file_path: &Path,
    class_name: &str,
    language: &str,
    relations: &mut Vec<Relation>,
) {
    let heritage = find_child_kind(class_node, "class_heritage");
    let Some(heritage) = heritage else {
        return;
    };

    if let Some(extends_clause) = find_child_kind(heritage, "extends_clause") {
        let mut cursor = extends_clause.walk();
        for child in extends_clause.children(&mut cursor) {
            if child.kind() == "identifier" || child.kind() == "type_identifier" {
                if let Ok(base) = child.utf8_text(source) {
                    push_relation(
                        class_name,
                        base,
                        RelationType::Extends,
                        child,
                        file_path,
                        language,
                        relations,
                    );
                }
            } else if let Some(value) = child.child_by_field_name("value")
                && let Some(base) = type_name_from_node(value, source)
            {
                push_relation(
                    class_name,
                    &base,
                    RelationType::Extends,
                    child,
                    file_path,
                    language,
                    relations,
                );
            }
        }
        return;
    }

    // JavaScript: `class_heritage` is `extends <expression>` (no `extends_clause` node).
    let mut cursor = heritage.walk();
    for child in heritage.children(&mut cursor) {
        if matches!(child.kind(), "extends" | "implements_clause") {
            continue;
        }
        if let Some(base) = type_name_from_node(child, source) {
            push_relation(
                class_name,
                &base,
                RelationType::Extends,
                child,
                file_path,
                language,
                relations,
            );
            break;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn import_symbol(
    name: &str,
    node: Node,
    file_path: &str,
    language: &str,
    is_type_only: bool,
    module: Option<&str>,
    local: Option<&str>,
    imported: Option<&str>,
) -> Symbol {
    let mut meta = serde_json::json!({ "language": language });
    if is_type_only {
        meta["is_type_only"] = serde_json::Value::Bool(true);
    }
    if let Some(module) = module {
        meta["module"] = serde_json::Value::String(module.to_string());
    }
    if let Some(local) = local {
        meta["local"] = serde_json::Value::String(local.to_string());
    }
    let mut symbol = Symbol {
        name: name.to_string(),
        symbol_type: SymbolType::Import,
        import_binding: local.map(|local| {
            Box::new(ImportBinding {
                local: local.into(),
                target: match (module, imported) {
                    (Some(module), Some(name)) => format!("{module}.{name}"),
                    (Some(module), None) => module.to_owned(),
                    (None, Some(name)) => name.to_owned(),
                    (None, None) => local.to_owned(),
                }
                .into_boxed_str(),
                module: module.map(Into::into),
                imported: imported.map(Into::into),
                type_only: is_type_only,
                ..Default::default()
            })
        }),
        qualified_name: None,
        location: source_location(node, file_path),
        signature: None,
        return_type: None,
        parameters: vec![],
        fields: vec![],
        modifiers: vec![],
        documentation: None,
        metadata: meta,
        ..Default::default()
    };
    crate::spans::record_symbol_spans(&mut symbol, node, None);
    symbol
}

fn import_specifier_local_name(spec: Node, source: &[u8]) -> String {
    if let Some(alias) = spec.child_by_field_name("alias")
        && let Ok(name) = alias.utf8_text(source)
    {
        return name.to_string();
    }
    if let Some(name) = spec.child_by_field_name("name")
        && let Ok(text) = name.utf8_text(source)
    {
        return text.to_string();
    }
    spec.utf8_text(source)
        .unwrap_or("default")
        .split(" as ")
        .last()
        .unwrap_or("default")
        .trim()
        .to_string()
}

pub fn type_name_from_node(node: Node, source: &[u8]) -> Option<String> {
    match node.kind() {
        "type_identifier" | "identifier" | "predefined_type" => {
            node.utf8_text(source).ok().map(str::to_string)
        }
        "generic_type" | "nested_type_identifier" => node
            .child_by_field_name("name")
            .or_else(|| find_child_kind(node, "type_identifier"))
            .and_then(|n| n.utf8_text(source).ok().map(str::to_string)),
        "member_expression" => node
            .child_by_field_name("property")
            .and_then(|n| n.utf8_text(source).ok().map(str::to_string)),
        _ => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if let Some(name) = type_name_from_node(child, source) {
                    return Some(name);
                }
            }
            None
        }
    }
}

pub fn simple_type_name(raw: &str) -> String {
    raw.split('<')
        .next()
        .unwrap_or(raw)
        .trim()
        .rsplit('.')
        .next()
        .unwrap_or(raw)
        .to_string()
}

pub fn find_child_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == kind {
            return Some(child);
        }
        if let Some(found) = find_child_kind(child, kind) {
            return Some(found);
        }
    }
    None
}

/// True for arrow / anonymous function expressions (not declarations or methods).
pub fn is_function_expression_kind(kind: &str) -> bool {
    matches!(
        kind,
        "arrow_function" | "function_expression" | "generator_function"
    )
}

/// True when `node` is a real JS/TS callable CST node (not the anonymous
/// `'function'` keyword token that appears under `function_declaration`).
///
/// Tree-sitter emits that keyword as `kind == "function"` with `is_named() == false`.
/// Matching it as a Function symbol produces a body-less `anonymous@L{N}` duplicate
/// on every declaration.
pub fn is_ecmascript_function_node(node: Node<'_>) -> bool {
    match node.kind() {
        "function_declaration"
        | "function_expression"
        | "method_definition"
        | "arrow_function"
        | "generator_function"
        | "generator_function_declaration" => true,
        "function" => node.is_named(),
        _ => false,
    }
}

/// Graph Function name for a JS/TS callable node — matches language-plugin naming.
///
/// Bound arrows / function expressions use the parent binding; true callbacks use
/// `anonymous@L{line}`. Declarations and methods use the CST name field.
pub fn ecmascript_function_symbol_name(node: Node<'_>, source: &[u8]) -> Option<String> {
    if !is_ecmascript_function_node(node) {
        return None;
    }

    let is_expr = is_function_expression_kind(node.kind())
        || (node.kind() == "function"
            && node.is_named()
            && node.child_by_field_name("name").is_none());

    if is_expr {
        return Some(
            bound_function_expression_name(node, source).unwrap_or_else(|| {
                format!(
                    "anonymous@L{}:{}",
                    node.start_position().row + 1,
                    node.start_position().column + 1
                )
            }),
        );
    }

    if let Some(name_node) = node.child_by_field_name("name")
        && let Ok(text) = name_node.utf8_text(source)
    {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    // method_definition / fallbacks
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if matches!(
            child.kind(),
            "identifier" | "property_identifier" | "private_property_identifier"
        ) && let Ok(text) = child.utf8_text(source)
        {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Source-owned object literal slot for a directly initialized named object.
pub fn object_literal_callable_name(node: Node<'_>, source: &[u8]) -> Option<String> {
    let pair = node.parent().filter(|parent| parent.kind() == "pair")?;
    let object = pair.parent().filter(|parent| parent.kind() == "object")?;
    let declaration = object
        .parent()
        .filter(|parent| parent.kind() == "variable_declarator")?;
    let owner = declaration.child_by_field_name("name")?;
    let property = pair.child_by_field_name("key")?;
    if owner.kind() != "identifier" || property.kind() != "property_identifier" {
        return None;
    }
    Some(format!(
        "{}.{}",
        owner.utf8_text(source).ok()?,
        property.utf8_text(source).ok()?
    ))
}

/// A class expression's binding names its graph owner; its own name remains private.
pub fn class_expression_name(node: Node<'_>, source: &[u8]) -> Option<String> {
    if node.kind() != "class" {
        return None;
    }
    node.parent()
        .filter(|parent| parent.kind() == "variable_declarator")
        .and_then(|parent| parent.child_by_field_name("name"))
        .filter(|name| name.kind() == "identifier")
        .or_else(|| node.child_by_field_name("name"))
        .and_then(|name| name.utf8_text(source).ok())
        .map(str::to_owned)
        .or_else(|| default_export_class_name(node, source))
}

/// Resolve a display name for `arrow_function` / `function_expression` from a
/// parent binding: `variable_declarator`, object `pair`, or class field.
///
/// Returns `None` for true callbacks (e.g. `arr.map(x => …)`).
pub fn bound_function_expression_name(node: Node, source: &[u8]) -> Option<String> {
    if !is_function_expression_kind(node.kind())
        && !(node.kind() == "function"
            && node.is_named()
            && node.child_by_field_name("name").is_none())
    {
        return None;
    }

    let mut current = node;
    for _ in 0..12 {
        let parent = current.parent()?;
        match parent.kind() {
            "variable_declarator" => {
                return identifier_text(parent.child_by_field_name("name")?, source);
            }
            "pair" => {
                let key = parent.child_by_field_name("key").or_else(|| {
                    find_direct_child_kinds(
                        parent,
                        &["property_identifier", "identifier", "string", "number"],
                    )
                })?;
                return property_key_text(key, source);
            }
            "public_field_definition" | "field_definition" | "property_definition" => {
                let name = parent.child_by_field_name("name").or_else(|| {
                    find_direct_child_kinds(
                        parent,
                        &[
                            "property_identifier",
                            "private_property_identifier",
                            "identifier",
                        ],
                    )
                })?;
                return identifier_text(name, source);
            }
            "assignment_expression" => {
                let left = parent.child_by_field_name("left")?;
                return match left.kind() {
                    "identifier" => identifier_text(left, source),
                    "member_expression" | "subscript_expression" => left
                        .child_by_field_name("property")
                        .and_then(|p| property_key_text(p, source)),
                    _ => None,
                };
            }
            // A directly exported anonymous callable has a stable module slot.
            "export_statement" => {
                let mut cursor = parent.walk();
                return parent
                    .children(&mut cursor)
                    .any(|child| child.kind() == "default")
                    .then(|| "default".to_owned());
            }
            // Peel type / grouping wrappers without consuming a binding.
            "parenthesized_expression"
            | "as_expression"
            | "type_assertion"
            | "satisfies_expression"
            | "non_null_expression"
            | "await_expression"
            | "ternary_expression" => {
                current = parent;
            }
            _ => return None,
        }
    }
    None
}

fn find_direct_child_kinds<'a>(node: Node<'a>, kinds: &[&str]) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find(|&child| kinds.contains(&child.kind()))
}

fn identifier_text(node: Node, source: &[u8]) -> Option<String> {
    node.utf8_text(source)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn property_key_text(node: Node, source: &[u8]) -> Option<String> {
    let raw = node.utf8_text(source).ok()?.trim();
    let trimmed = raw.trim_matches(['"', '\'', '`']);
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn push_relation(
    from: &str,
    to: &str,
    relation_type: RelationType,
    node: Node,
    file_path: &Path,
    language: &str,
    relations: &mut Vec<Relation>,
) {
    relations.push(Relation {
        from: from.to_string(),
        to: to.to_string(),
        relation_type,
        location: source_location(node, &file_path.to_string_lossy()),
        metadata: serde_json::json!({ "language": language }),
        to_qualified_hint: None,
        to_type_hint: None,
        ..Default::default()
    });
}

fn source_location(node: Node, file_path: &str) -> SourceLocation {
    SourceLocation {
        file: file_path.to_string(),
        start_line: node.start_position().row + 1,
        end_line: node.end_position().row + 1,
        start_column: node.start_position().column,
        end_column: node.end_position().column,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use tree_sitter::Parser;

    fn parse_ts(source: &str) -> tree_sitter::Tree {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .unwrap();
        parser.parse(source, None).unwrap()
    }

    #[test]
    fn test_named_import_symbol() {
        let source = "import { foo, bar as Baz } from 'lodash';";
        let tree = parse_ts(source);
        let root = tree.root_node();
        let import = root.named_child(0).unwrap();
        let symbols = extract_import_symbols(import, source.as_bytes(), "a.ts", "typescript");
        assert!(symbols.iter().all(|s| s.symbol_type == SymbolType::Import));
        assert!(symbols.len() >= 2);
    }

    #[test]
    fn test_type_only_import_metadata() {
        let source = "import type { Foo } from './foo';";
        let tree = parse_ts(source);
        let import = tree.root_node().named_child(0).unwrap();
        let symbols = extract_import_symbols(import, source.as_bytes(), "a.ts", "typescript");
        assert!(
            symbols
                .first()
                .and_then(|s| s.metadata.get("is_type_only"))
                .and_then(|v| v.as_bool())
                == Some(true)
        );
    }

    #[test]
    fn test_class_extends_relation() {
        let source = "class AppError extends Error {}";
        let tree = parse_ts(source);
        let class = tree.root_node().named_child(0).unwrap();
        let mut relations = Vec::new();
        extract_class_extends_relations(
            class,
            source.as_bytes(),
            Path::new("a.ts"),
            "AppError",
            "typescript",
            &mut relations,
        );
        assert!(
            relations
                .iter()
                .any(|r| r.relation_type == RelationType::Extends && r.to == "Error")
        );
    }

    fn parse_js(source: &str) -> tree_sitter::Tree {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_javascript::LANGUAGE.into())
            .unwrap();
        parser.parse(source, None).unwrap()
    }

    #[test]
    fn test_js_require_import() {
        let source = "const fs = require('fs');";
        let tree = parse_js(source);
        let symbols =
            extract_cjs_require_symbols(tree.root_node(), source.as_bytes(), "a.js", "javascript");
        assert!(symbols.iter().any(|s| s.name == "fs"));
        assert_eq!(
            symbols[0]
                .metadata
                .get("module_system")
                .and_then(|v| v.as_str()),
            Some("cjs")
        );
    }

    #[test]
    fn test_js_class_extends_relation() {
        let source = "class AppError extends Error {}";
        let tree = parse_js(source);
        let class = tree.root_node().named_child(0).unwrap();
        let mut relations = Vec::new();
        extract_class_extends_relations(
            class,
            source.as_bytes(),
            Path::new("a.js"),
            "AppError",
            "javascript",
            &mut relations,
        );
        assert!(
            relations
                .iter()
                .any(|r| r.relation_type == RelationType::Extends && r.to == "Error")
        );
    }

    fn find_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
        if node.kind() == kind {
            return Some(node);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if let Some(found) = find_kind(child, kind) {
                return Some(found);
            }
        }
        None
    }

    #[test]
    fn test_bound_name_const_arrow() {
        let source = "const multiply = (x, y) => x * y;";
        let tree = parse_ts(source);
        let arrow = find_kind(tree.root_node(), "arrow_function").unwrap();
        assert_eq!(
            bound_function_expression_name(arrow, source.as_bytes()).as_deref(),
            Some("multiply")
        );
    }

    #[test]
    fn test_bound_name_object_property_arrow() {
        let source = "const api = { fetchAll: async () => 1 };";
        let tree = parse_ts(source);
        let arrow = find_kind(tree.root_node(), "arrow_function").unwrap();
        assert_eq!(
            bound_function_expression_name(arrow, source.as_bytes()).as_deref(),
            Some("fetchAll")
        );
    }

    #[test]
    fn test_bound_name_class_field_arrow() {
        let source = "class C { foo = () => 2; }";
        let tree = parse_ts(source);
        let arrow = find_kind(tree.root_node(), "arrow_function").unwrap();
        assert_eq!(
            bound_function_expression_name(arrow, source.as_bytes()).as_deref(),
            Some("foo")
        );
    }

    #[test]
    fn test_callback_arrow_has_no_bound_name() {
        let source = "[1].map(x => x + 1);";
        let tree = parse_js(source);
        let arrow = find_kind(tree.root_node(), "arrow_function").unwrap();
        assert_eq!(
            bound_function_expression_name(arrow, source.as_bytes()),
            None
        );
    }

    #[test]
    fn test_keyword_function_token_is_not_a_function_node() {
        let source = "export function gamma(n: number): number { return n + 1; }";
        let tree = parse_ts(source);
        let mut keyword = None;
        let mut decl = None;
        let mut stack = vec![tree.root_node()];
        while let Some(n) = stack.pop() {
            if n.kind() == "function_declaration" {
                decl = Some(n);
            }
            if n.kind() == "function" && !n.is_named() {
                keyword = Some(n);
            }
            let mut c = n.walk();
            for ch in n.children(&mut c) {
                stack.push(ch);
            }
        }
        let keyword = keyword.expect("anonymous 'function' keyword token");
        let decl = decl.expect("function_declaration");
        assert!(!is_ecmascript_function_node(keyword));
        assert!(is_ecmascript_function_node(decl));
        assert_eq!(
            ecmascript_function_symbol_name(decl, source.as_bytes()).as_deref(),
            Some("gamma")
        );
    }

    #[test]
    fn test_cfg_name_for_bound_arrow() {
        let source = "export const uniqueOne = (n: number): number => n + 1;";
        let tree = parse_ts(source);
        let arrow = find_kind(tree.root_node(), "arrow_function").unwrap();
        assert_eq!(
            ecmascript_function_symbol_name(arrow, source.as_bytes()).as_deref(),
            Some("uniqueOne")
        );
    }

    #[test]
    fn ts_method_preceding_sibling_decorators() {
        let source = r#"
@Controller('users')
export class UsersController {
  constructor(private readonly svc: UserService) {}

  @Get(':id')
  findOne(@Param('id') id: string) {
    return id;
  }
}
"#;
        let tree = parse_ts(source);
        let body = find_kind(tree.root_node(), "class_body").expect("class_body");
        let mut methods = Vec::new();
        let mut c = body.walk();
        for child in body.children(&mut c) {
            if child.kind() == "method_definition" {
                methods.push(child);
            }
        }
        assert!(methods.len() >= 2, "need constructor + findOne");
        let find_one = methods[1];
        // Simulate single-pass: hold a TreeCursor while resolving decorators.
        let hold = tree.root_node().walk();
        let _ = hold.node();
        let decs = crate::decorators_for_node(find_one, source.as_bytes());
        assert!(
            decs.iter()
                .any(|(n, a)| n == "Get" && a.as_ref().is_some_and(|s| s.contains(":id"))),
            "expected Get(':id') from preceding siblings, got {decs:?}"
        );
    }
}

type ClassMemberSpans = ((u32, u32), (u32, u32));

/// Actual declaration ownership, independent of selector spelling and callable
/// capability. A function value in a field is not a class-body method.
pub fn class_member_spans(node: Node<'_>) -> Option<ClassMemberSpans> {
    if node.kind() != "method_definition" {
        return None;
    }
    let class = node
        .parent()
        .filter(|body| body.kind() == "class_body")?
        .parent()?;
    if !matches!(
        class.kind(),
        "class" | "class_declaration" | "abstract_class_declaration"
    ) {
        return None;
    }
    Some((
        (
            u32::try_from(class.start_byte()).ok()?,
            u32::try_from(class.end_byte()).ok()?,
        ),
        (
            u32::try_from(node.start_byte()).ok()?,
            u32::try_from(node.end_byte()).ok()?,
        ),
    ))
}

fn class_member_identity(symbol: &Symbol) -> (bool, &str, &str, &str) {
    (
        symbol.symbol_type == SymbolType::Class,
        &symbol.location.file,
        symbol.qualified_name.as_deref().unwrap_or(&symbol.name),
        symbol.identity_discriminator_str().unwrap_or(""),
    )
}

/// Emit actual class-body ownership after namespace and callable identities
/// are finalized. Exact spans survive export folding without retaining stale
/// symbol indices, and the single borrowed index avoids a symbol scan per member.
pub fn append_class_member_relations(
    members: &[ClassMemberSpans],
    symbols: &[Symbol],
    relations: &mut Vec<Relation>,
    file_path: &Path,
    language: &'static str,
) {
    if members.is_empty() {
        return;
    }
    let mut owners = std::collections::HashMap::new();
    let mut callables = std::collections::HashMap::new();
    let mut identities = std::collections::HashMap::new();
    let file_path = file_path.to_string_lossy();
    for symbol in symbols {
        // Split extraction may supply symbols from other files. Byte spans
        // establish ownership only within the actual parsed source file.
        if symbol.location.file != file_path {
            continue;
        }
        let index = match symbol.symbol_type {
            SymbolType::Class => &mut owners,
            SymbolType::Function | SymbolType::Method => &mut callables,
            _ => continue,
        };
        let Some(span) = symbol.start_byte.zip(symbol.end_byte) else {
            continue;
        };
        identities
            .entry(class_member_identity(symbol))
            .and_modify(|previous| {
                if *previous != Some(span) {
                    *previous = None;
                }
            })
            .or_insert(Some(span));
        index
            .entry(span)
            .and_modify(|candidate| *candidate = None)
            .or_insert(Some(symbol));
    }
    for (owner, member) in members {
        let (Some(Some(owner)), Some(Some(member))) = (owners.get(owner), callables.get(member))
        else {
            continue;
        };
        // Distinct source definitions can still share an old canonical
        // callable identity (for example TS constructors in shadowed classes).
        // Ownership cannot rename those bodies or attach one to both classes.
        if owner.location.file != member.location.file
            || identities.get(&class_member_identity(owner))
                != Some(&owner.start_byte.zip(owner.end_byte))
            || identities.get(&class_member_identity(member))
                != Some(&member.start_byte.zip(member.end_byte))
        {
            continue;
        }
        relations.push(Relation {
            from: owner.qualified_name.as_ref().unwrap_or(&owner.name).clone(),
            to: member.name.clone(),
            relation_type: RelationType::Defines,
            location: member.location.clone(),
            language: Some(Cow::Borrowed(language)),
            from_identity_discriminator: Some(
                owner.identity_discriminator_str().unwrap_or("").into(),
            ),
            to_identity_discriminator: Some(
                member.identity_discriminator_str().unwrap_or("").into(),
            ),
            to_qualified_hint: member.qualified_name.clone(),
            to_qualified_hint_origin: member.qualified_name_origin,
            ..Default::default()
        });
    }
}

/// Owned source proof for a native getter read; coordinates are source bytes,
/// never expression IDs or canonical graph identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GetterReadSpan {
    pub read: (u32, u32),
    pub getter: (u32, u32),
    pub receiver: (u32, u32),
}
/// Transient source projection shared by all CFGs of one immutable parsed file.
#[derive(Default)]
pub struct NativeSourceProjection {
    pub standard_values: Vec<crate::ecmascript_builtin_calls::StandardCallableSpan>,
    pub getters: Vec<GetterReadSpan>,
}
/// Reuse the common lexical, descriptor and receiver proof authorities.
pub fn native_source_projection(
    root: tree_sitter::Node<'_>,
    source: &[u8],
    semantics: &'static rgctl_plugin_api::LanguageSemantics,
) -> NativeSourceProjection {
    crate::ecmascript_builtin_calls::native_source_projection(root, source, semantics)
}

/// The runtime operand of a grouping or erased ECMAScript value wrapper.
/// This is one CST step; consumers retain their existing bounded traversal.
/// Await and executable expressions are deliberately not transparent here.
pub fn runtime_wrapper_operand(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let runtime = |child: &Node<'_>| {
        child.kind() != "comment" && !crate::ecmascript_builtin_calls::erased_type(*child)
    };
    match node.kind() {
        "instantiation_expression" => node
            .child_by_field_name("function")
            .or_else(|| node.named_children(&mut cursor).find(runtime)),
        "parenthesized_expression"
        | "as_expression"
        | "satisfies_expression"
        | "non_null_expression" => node.named_children(&mut cursor).find(runtime),
        "type_assertion" => node.named_children(&mut cursor).filter(runtime).last(),
        _ => None,
    }
}
