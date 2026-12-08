//! Source-bound factory annotations supply declared receivers for possible dispatch.

use rgctl_plugin_api::{
    BindingVisibility, ImportCallIndex, LexicalBinding, PythonClassBound, Symbol,
};
use std::collections::HashMap;
use tree_sitter::Node;

struct Factory<'src> {
    start: u32,
    class: &'src str,
    annotation: u32,
}

type Span = (usize, usize);

pub(crate) struct ClassBounds<'src> {
    factories: HashMap<&'src str, Factory<'src>>,
    writes: HashMap<(usize, &'src str), Option<Span>>,
}

impl<'src> ClassBounds<'src> {
    pub(crate) fn new(
        root: Node<'_>,
        source: &'src [u8],
        bindings: impl Iterator<Item = LexicalBinding<'src>>,
    ) -> Option<Self> {
        let mut cursor = root.walk();
        let factories: HashMap<_, _> = root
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
                let annotation = function.child_by_field_name("return_type")?;
                let (constructor, member) = annotation.utf8_text(source).ok()?.split_once('[')?;
                let class = member.strip_suffix(']')?.trim();
                if constructor.trim() != "type" || !identifier(class) {
                    return None;
                }
                Some((
                    name,
                    Factory {
                        start: function.start_byte() as u32,
                        class,
                        annotation: annotation.start_byte() as u32,
                    },
                ))
            })
            .collect();
        if factories.is_empty() {
            return None;
        }
        let mut writes = HashMap::new();
        for binding in bindings {
            if binding.function.is_none() && binding.name == "type" {
                return None;
            }
            if let Some(function) = binding.function {
                writes
                    .entry((function, binding.name))
                    .and_modify(|existing| {
                        if *existing != Some(binding.declaration) {
                            *existing = None;
                        }
                    })
                    .or_insert(Some(binding.declaration));
            }
        }
        Some(Self { factories, writes })
    }

    pub(crate) fn receiver(
        &self,
        root: Node<'_>,
        call: Node<'_>,
        source: &'src [u8],
        caller: &Symbol,
        imports: &ImportCallIndex<'_>,
        values: &BindingVisibility<'_>,
    ) -> Option<PythonClassBound> {
        let function = call.child_by_field_name("function")?;
        let receiver = function.child_by_field_name("object")?;
        if function.kind() != "attribute" || receiver.kind() != "identifier" {
            return None;
        }
        let owner = caller.start_byte? as usize;
        let receiver = receiver.utf8_text(source).ok()?;
        let (start, end) = self.writes.get(&(owner, receiver)).copied().flatten()?;
        if end > call.start_byte()
            || values.binding_at(receiver, call.start_byte())?.declaration != (start, end)
        {
            return None;
        }
        let assignment = root.named_descendant_for_byte_range(start, end)?;
        let target = assignment.child_by_field_name("left")?;
        let rhs = assignment.child_by_field_name("right")?;
        if assignment.kind() != "assignment"
            || target.kind() != "identifier"
            || rhs.kind() != "call"
        {
            return None;
        }
        let callee = rhs.child_by_field_name("function")?;
        let name = callee.utf8_text(source).ok()?;
        if callee.kind() != "identifier" || values.binding_at(name, callee.start_byte()).is_some() {
            return None;
        }
        let factory = self.factories.get(name)?;
        Some(PythonClassBound {
            factory: name.into(),
            factory_start: factory.start,
            class: factory.class.into(),
            class_import: imports.select(factory.class, None, factory.annotation),
        })
    }
}

fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
