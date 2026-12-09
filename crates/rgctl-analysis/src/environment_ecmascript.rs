//! Source module export identities and snapshot evaluation sites. The ordinary
//! local reaching-definition analysis supplies expression values; this index
//! only selects which local cells or evaluated expressions a module exports.
use super::*;

enum Export<'a> {
    Local { local: &'a str, exported: &'a str },
    Declaration { at: OperandSpan, default: bool },
    Snapshot(OperandSpan),
}
pub(super) struct Exports<'a> {
    entries: Vec<Export<'a>>,
    snapshots: Vec<OperandSpan>,
    module_syntax: bool,
}
impl<'a> Exports<'a> {
    pub(super) fn build(root: Node<'_>, source: &'a [u8], limit: usize) -> Result<Self> {
        let mut result = Self {
            entries: Vec::new(),
            snapshots: Vec::new(),
            module_syntax: false,
        };
        for statement in environment_children(root).take(limit) {
            if statement.kind() == "import_statement" {
                result.module_syntax = true;
            }
            if statement.kind() != "export_statement" {
                continue;
            }
            result.module_syntax = true;
            if statement
                .children(&mut statement.walk())
                .any(|child| child.kind() == "type")
            {
                continue;
            }
            if statement.child_by_field_name("source").is_some() {
                continue;
            }
            if let Some(value) = statement.child_by_field_name("value") {
                let at = span(value)?;
                result.entries.push(Export::Snapshot(at));
                result.snapshots.push(at);
            } else if let Some(declaration) = statement.child_by_field_name("declaration") {
                let default = statement
                    .children(&mut statement.walk())
                    .any(|child| child.kind() == "default");
                result.entries.push(Export::Declaration {
                    at: span(declaration)?,
                    default,
                });
            } else if let Some(clause) =
                environment_children(statement).find(|n| n.kind() == "export_clause")
            {
                for specifier in environment_children(clause) {
                    if result.entries.len() >= limit {
                        break;
                    }
                    if specifier.kind() != "export_specifier"
                        || specifier
                            .children(&mut specifier.walk())
                            .any(|child| child.kind() == "type")
                    {
                        continue;
                    }
                    let Some(local) = specifier.child_by_field_name("name") else {
                        continue;
                    };
                    let exported = specifier.child_by_field_name("alias").unwrap_or(local);
                    result.entries.push(Export::Local {
                        local: local.utf8_text(source)?,
                        exported: exported.utf8_text(source)?,
                    });
                }
            }
        }
        result.snapshots.sort_unstable_by_key(|s| (s.start, s.end));
        Ok(result)
    }
    pub(super) fn snapshot_read(&self, at: OperandSpan) -> bool {
        let end = self.snapshots.partition_point(|s| s.start <= at.start);
        end > 0 && contains(self.snapshots[end - 1], at)
    }
    pub(super) fn select(
        &self,
        module: Uuid,
        values: &HashMap<(Uuid, OperandSpan), ExpressionId>,
        output: &mut EnvironmentFacts,
        limit: usize,
    ) {
        if !self.module_syntax {
            return;
        }
        let locals = std::mem::take(&mut output.exports);
        let by_name: HashMap<_, _> = locals.iter().map(|e| (e.name.as_str(), e)).collect();
        let mut by_declaration: Vec<_> = locals.iter().collect();
        by_declaration
            .sort_unstable_by_key(|e| (e.binding.declaration.start, e.binding.declaration.end));
        for entry in &self.entries {
            if output.exports.len() >= limit {
                output.diagnostics.push(EnvironmentDiagnostic::LimitReached);
                break;
            }
            match entry {
                Export::Local { local, exported } => {
                    if let Some(local) = by_name.get(local) {
                        let mut export = (*local).clone();
                        export.name = (*exported).to_owned();
                        output.exports.push(export);
                    }
                }
                Export::Declaration { at, default } => {
                    let start =
                        by_declaration.partition_point(|e| e.binding.declaration.start < at.start);
                    let end =
                        by_declaration.partition_point(|e| e.binding.declaration.start <= at.end);
                    for local in by_declaration[start..end]
                        .iter()
                        .copied()
                        .filter(|e| contains(*at, e.binding.declaration))
                    {
                        if output.exports.len() >= limit {
                            output.diagnostics.push(EnvironmentDiagnostic::LimitReached);
                            break;
                        }
                        let mut export = local.clone();
                        if *default {
                            export.name = "default".into();
                        }
                        output.exports.push(export);
                    }
                }
                Export::Snapshot(at) => {
                    if let Some(&expression) = values.get(&(module, *at)) {
                        output.exports.push(EnvironmentExport {
                            name: "default".into(),
                            binding: EnvironmentBinding {
                                owner: module,
                                declaration: *at,
                            },
                            values: vec![ValueRef {
                                function: module,
                                expression,
                            }],
                        });
                    }
                }
            }
        }
    }
}
