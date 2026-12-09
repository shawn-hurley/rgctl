//! Precomputed ECMAScript exported-binding identities, independent of call sites.
//! The finite identity lattice joins alias paths without confusing diamonds with
//! ambiguity. Explicit exports shadow star exports; stars never forward default.
use super::*;
use std::sync::Arc;

type ExportKey = (u32, Box<str>);
type ExportTable = FxHashMap<u32, FxHashMap<Box<str>, ExportResolution>>;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum ExportValue {
    Local { file: u32, name: Arc<str> },
    Namespace(u32),
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) enum ExportResolution {
    #[default]
    Unresolved,
    Unique(ExportValue),
    Ambiguous,
}
impl ExportResolution {
    fn join(&mut self, incoming: &Self) -> bool {
        let next = match (&*self, incoming) {
            (_, Self::Unresolved) | (Self::Ambiguous, _) => return false,
            (Self::Unresolved, value) => value.clone(),
            (Self::Unique(a), Self::Unique(b)) if a == b => return false,
            _ => Self::Ambiguous,
        };
        *self = next;
        true
    }
}

#[derive(Default)]
pub(super) struct EcmaExportIndex {
    runtime: ExportTable,
    all: ExportTable,
}
impl EcmaExportIndex {
    pub(super) fn get(&self, file: u32, name: &str, runtime: bool) -> ExportResolution {
        let table = if runtime { &self.runtime } else { &self.all };
        table
            .get(&file)
            .and_then(|names| names.get(name))
            .cloned()
            .unwrap_or_default()
    }
}

impl GraphBuilder {
    pub(super) fn prepare_ecmascript_exports(&mut self) {
        self.ecmascript_exports = EcmaExportIndex {
            runtime: self.build_ecmascript_exports(true),
            all: self.build_ecmascript_exports(false),
        };
    }

    pub(super) fn ecmascript_binding_value(
        &self,
        anchor: &str,
        binding: &RegisteredImport,
        runtime: bool,
    ) -> Option<ExportValue> {
        if runtime && binding.fact.type_only {
            return None;
        }
        let mut resolved = ExportResolution::Unresolved;
        if binding.fact.module.is_none() && binding.fact.exported {
            let file = self.lookup_file_id(anchor)?;
            let (direct, dependencies) = self.ecmascript_export_equation(file, binding, runtime);
            for value in direct {
                resolved.join(&ExportResolution::Unique(value));
            }
            for (file, name) in dependencies {
                resolved.join(&self.ecmascript_exports.get(file, &name, runtime));
            }
        } else {
            for file in self.import_target_files(anchor, binding) {
                let value = if let Some(name) = &binding.fact.imported {
                    self.ecmascript_exports.get(file, name, runtime)
                } else {
                    ExportResolution::Unique(ExportValue::Namespace(file))
                };
                resolved.join(&value);
            }
        }
        if let ExportResolution::Unique(value) = resolved {
            Some(value)
        } else {
            None
        }
    }

    fn ecmascript_export_equation(
        &self,
        file: u32,
        initial: &RegisteredImport,
        runtime: bool,
    ) -> (Vec<ExportValue>, Vec<ExportKey>) {
        let mut direct = Vec::new();
        let mut dependencies = Vec::new();
        let mut pending = vec![initial];
        let mut seen = FxHashSet::default();
        while let Some(binding) = pending.pop() {
            if !seen.insert(binding.id) || runtime && binding.fact.type_only {
                continue;
            }
            let fact = &binding.fact;
            if fact.module.is_some() {
                for target in self.import_target_files(&self.interned_files[file as usize], binding)
                {
                    if let Some(name) = &fact.imported {
                        dependencies.push((target, name.clone()));
                    } else {
                        direct.push(ExportValue::Namespace(target));
                    }
                }
                continue;
            }
            if fact.local.as_ref() == "default"
                && fact.imported.is_none()
                && fact.target_file.is_some()
            {
                direct.push(ExportValue::Namespace(file));
                continue;
            }
            let name = fact.imported.as_deref().unwrap_or(&fact.target);
            if let Some(imports) = self
                .ecmascript_local_imports
                .get(&file)
                .and_then(|names| names.get(name))
            {
                for start in imports {
                    if let Some(next) = self.source_imports.get(&file).and_then(|b| b.get(start)) {
                        pending.push(next);
                    }
                }
            } else {
                direct.push(ExportValue::Local {
                    file,
                    name: name.into(),
                });
            }
        }
        (direct, dependencies)
    }

    fn build_ecmascript_exports(&self, runtime: bool) -> ExportTable {
        let mut explicit: FxHashMap<u32, FxHashMap<Box<str>, Vec<&RegisteredImport>>> =
            FxHashMap::default();
        let mut stars: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
        let mut reverse_stars: FxHashMap<u32, Vec<u32>> = FxHashMap::default();
        let mut names: FxHashMap<u32, FxHashSet<Box<str>>> = FxHashMap::default();
        let mut pending_names = Vec::new();
        for (&file, bindings) in &self.source_imports {
            for binding in bindings.values().filter(|b| {
                b.fact.exported
                    && matches!(b.language.as_deref(), Some("javascript" | "typescript"))
                    && !(runtime && b.fact.type_only)
            }) {
                if binding.fact.local.as_ref() == "*"
                    && binding.fact.imported.is_none()
                    && binding.fact.module.is_some()
                {
                    for target in
                        self.import_target_files(&self.interned_files[file as usize], binding)
                    {
                        stars.entry(file).or_default().push(target);
                        reverse_stars.entry(target).or_default().push(file);
                    }
                } else {
                    explicit
                        .entry(file)
                        .or_default()
                        .entry(binding.fact.local.clone())
                        .or_default()
                        .push(binding);
                    if names
                        .entry(file)
                        .or_default()
                        .insert(binding.fact.local.clone())
                    {
                        pending_names.push((file, binding.fact.local.clone()));
                    }
                }
            }
        }
        // Propagate only actual exported names, not a files × global-names product.
        while let Some((file, name)) = pending_names.pop() {
            if name.as_ref() == "default" {
                continue;
            }
            for &owner in reverse_stars.get(&file).into_iter().flatten() {
                if names.entry(owner).or_default().insert(name.clone()) {
                    pending_names.push((owner, name.clone()));
                }
            }
        }
        let mut values = FxHashMap::default();
        let mut dependents: FxHashMap<ExportKey, Vec<ExportKey>> = FxHashMap::default();
        let mut pending = Vec::new();
        for (&file, exported_names) in &names {
            for name in exported_names {
                let key = (file, name.clone());
                let mut value = ExportResolution::Unresolved;
                if let Some(bindings) = explicit.get(&file).and_then(|b| b.get(name)) {
                    for binding in bindings {
                        let (direct, dependencies) =
                            self.ecmascript_export_equation(file, binding, runtime);
                        for direct in direct {
                            value.join(&ExportResolution::Unique(direct));
                        }
                        for dependency in dependencies {
                            dependents.entry(dependency).or_default().push(key.clone());
                        }
                    }
                } else {
                    for &target in stars.get(&file).into_iter().flatten() {
                        dependents
                            .entry((target, name.clone()))
                            .or_default()
                            .push(key.clone());
                    }
                }
                if value != ExportResolution::Unresolved {
                    pending.push(key.clone());
                }
                values.insert(key, value);
            }
        }
        // Each cell transitions at most twice: unresolved → unique → ambiguous.
        // Cyclic-only exports remain unresolved and diamonds keep one identity.
        while let Some(key) = pending.pop() {
            let Some(incoming) = values.get(&key).cloned() else {
                continue;
            };
            for dependent in dependents.get(&key).into_iter().flatten() {
                let slot = values.entry(dependent.clone()).or_default();
                if slot.join(&incoming) {
                    pending.push(dependent.clone());
                }
            }
        }
        let mut table: ExportTable = FxHashMap::default();
        for ((file, name), value) in values {
            table.entry(file).or_default().insert(name, value);
        }
        table
    }
}
