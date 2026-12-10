//! Cached host module selection. Only registered source paths become graph targets.
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug)]
enum Json {
    String(String),
    Object(Vec<(String, Json)>),
    Array(Vec<Json>),
    Other,
}
impl Json {
    fn get(&self, key: &str) -> Option<&Self> {
        match self {
            Self::Object(items) => items
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }
    fn string(&self) -> Option<&str> {
        if let Self::String(value) = self {
            Some(value)
        } else {
            None
        }
    }
}
impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Ordered;
        impl<'de> Visitor<'de> for Ordered {
            type Value = Json;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON module configuration")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Json, E> {
                Ok(Json::String(v.into()))
            }
            fn visit_string<E: de::Error>(self, v: String) -> Result<Json, E> {
                Ok(Json::String(v))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Json, E> {
                Ok(Json::Other)
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Json, E> {
                Ok(Json::Other)
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Json, E> {
                Ok(Json::Other)
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Json, E> {
                Ok(Json::Other)
            }
            fn visit_unit<E: de::Error>(self) -> Result<Json, E> {
                Ok(Json::Other)
            }
            fn visit_none<E: de::Error>(self) -> Result<Json, E> {
                Ok(Json::Other)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Json, A::Error> {
                let mut items = Vec::new();
                while let Some(value) = seq.next_element()? {
                    items.push(value);
                }
                Ok(Json::Array(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Json, A::Error> {
                let mut items: Vec<(String, Json)> = Vec::new();
                let mut positions: HashMap<String, usize> = HashMap::new();
                while let Some((key, value)) = map.next_entry::<String, Json>()? {
                    if let Some(&position) = positions.get(&key) {
                        items[position].1 = value;
                    } else {
                        positions.insert(key.clone(), items.len());
                        items.push((key, value));
                    }
                }
                Ok(Json::Object(items))
            }
        }
        deserializer.deserialize_any(Ordered)
    }
}
/// Physical source profile, independent of an individual import's loader convention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostProfile {
    Esm,
    CommonJs,
    Generic,
    Unknown,
}
#[derive(Default)]
pub struct EcmaModuleResolver {
    json: HashMap<PathBuf, Option<Arc<Json>>>,
    invalid: HashSet<PathBuf>,
    nearest: HashMap<PathBuf, Option<PathBuf>>,
    resolved: HashMap<(String, String, bool, bool), Option<String>>,
}
fn normalized(path: &Path) -> String {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().replace('\\', "/")
}
impl EcmaModuleResolver {
    fn config(&mut self, path: &Path) -> Option<Arc<Json>> {
        if let Some(value) = self.json.get(path) {
            return value.clone();
        }
        let value = match std::fs::read(path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(value) => Some(Arc::new(value)),
                Err(_) => {
                    self.invalid.insert(path.to_path_buf());
                    None
                }
            },
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    self.invalid.insert(path.to_path_buf());
                }
                None
            }
        };
        self.json.insert(path.to_path_buf(), value.clone());
        value
    }
    fn package(&mut self, start: &Path) -> Option<PathBuf> {
        if let Some(found) = self.nearest.get(start) {
            return found.clone();
        }
        let mut visited = Vec::new();
        let mut current = Some(start);
        let mut found = None;
        for _ in 0..128 {
            let Some(dir) = current else { break };
            if let Some(cached) = self.nearest.get(dir) {
                found = cached.clone();
                break;
            }
            visited.push(dir.to_path_buf());
            let config = dir.join("package.json");
            if self.config(&config).is_some() || self.invalid.contains(&config) {
                found = Some(dir.to_path_buf());
                break;
            }
            current = dir.parent();
        }
        for dir in visited {
            self.nearest.insert(dir, found.clone());
        }
        found
    }
    // The outer option separates unmatched conditions from an explicitly blocked target.
    fn conditional(value: &Json, cjs: bool) -> Option<Option<String>> {
        Self::conditional_at(value, cjs, 0)
    }
    fn conditional_at(value: &Json, cjs: bool, depth: usize) -> Option<Option<String>> {
        if depth >= 128 {
            return Some(None);
        }
        match value {
            Json::String(value) => Some(Some(value.clone())),
            Json::Other => Some(None),
            Json::Array(values) => {
                for value in values {
                    if let Some(Some(target)) = Self::conditional_at(value, cjs, depth + 1) {
                        return Some(Some(target));
                    }
                }
                Some(None)
            }
            Json::Object(values) => {
                for (key, value) in values {
                    if (key == "default"
                        || key == "node"
                        || key == if cjs { "require" } else { "import" })
                        && let Some(target) = Self::conditional_at(value, cjs, depth + 1)
                    {
                        return Some(target);
                    }
                }
                None
            }
        }
    }
    fn mapping(value: &Json, key: &str, cjs: bool, exports: bool) -> Option<String> {
        if let Json::Object(items) = value {
            if items
                .iter()
                .any(|(k, _)| k.starts_with('.') || k.starts_with('#'))
            {
                if let Some((_, value)) = items.iter().find(|(k, _)| k == key) {
                    return Self::conditional(value, cjs).flatten();
                }
                let mut patterns: Vec<_> = items
                    .iter()
                    .filter_map(|(pattern, value)| {
                        let (prefix, suffix) = pattern.split_once('*')?;
                        let capture = key.strip_prefix(prefix)?.strip_suffix(suffix)?;
                        Some((prefix.len(), suffix.len(), capture, value))
                    })
                    .collect();
                patterns.sort_by_key(|(a, b, _, _)| std::cmp::Reverse((*a, *b)));
                let (_, _, capture, value) = patterns.first()?;
                return Self::conditional(value, cjs)
                    .flatten()
                    .map(|target| target.replace('*', capture));
            }
        }
        if !exports || key == "." {
            Self::conditional(value, cjs).flatten()
        } else {
            None
        }
    }
    fn file(path: &Path, cjs: bool, ts: bool, known: &impl Fn(&str) -> bool) -> Option<String> {
        let name = normalized(path);
        if known(&name) {
            return Some(name);
        }
        if ts {
            for (written, source) in [
                (".js", ".ts"),
                (".jsx", ".tsx"),
                (".mjs", ".mts"),
                (".cjs", ".cts"),
            ] {
                if let Some(stem) = name.strip_suffix(written) {
                    let candidate = format!("{stem}{source}");
                    if known(&candidate) {
                        return Some(candidate);
                    }
                }
            }
        }
        if cjs || ts {
            let extensions = if ts {
                &[".ts", ".tsx", ".js", ".json", ".node"][..]
            } else {
                &[".js", ".json", ".node"][..]
            };
            for ext in extensions {
                let candidate = format!("{name}{ext}");
                if known(&candidate) {
                    return Some(candidate);
                }
            }
        }
        None
    }
    fn legacy_path(
        &mut self,
        path: &Path,
        cjs: bool,
        ts: bool,
        known: &impl Fn(&str) -> bool,
    ) -> Option<String> {
        if let Some(found) = Self::file(path, cjs, ts, known) {
            return Some(found);
        }
        if !(cjs || ts) {
            return None;
        }
        if let Some(package) = self.config(&path.join("package.json"))
            && let Some(main) = package.get("main").and_then(Json::string)
        {
            let target = path.join(main);
            if let Some(found) = Self::file(&target, cjs, ts, known)
                .or_else(|| Self::file(&target.join("index"), cjs, ts, known))
            {
                return Some(found);
            }
        }
        Self::file(&path.join("index"), cjs, ts, known)
    }
    fn ts_alias(
        &mut self,
        parent: &Path,
        module: &str,
        known: &impl Fn(&str) -> bool,
    ) -> Option<String> {
        let mut current = Some(parent);
        for _ in 0..128 {
            let dir = current?;
            if let Some(config) = self.config(&dir.join("tsconfig.json")) {
                let options = config.get("compilerOptions")?;
                let base = dir.join(options.get("baseUrl").and_then(Json::string).unwrap_or("."));
                if let Some(Json::Object(paths)) = options.get("paths") {
                    // Select one mapping before probing its ordered alternatives. A
                    // missing specific target never falls through to a weaker key.
                    let selected = paths
                        .iter()
                        .find(|(pattern, _)| pattern == module)
                        .map(|(_, target)| (target, ""))
                        .or_else(|| {
                            let mut best = None;
                            for (pattern, target) in paths {
                                let Some((prefix, suffix)) = pattern.split_once('*') else {
                                    continue;
                                };
                                let Some(capture) = module
                                    .strip_prefix(prefix)
                                    .and_then(|rest| rest.strip_suffix(suffix))
                                else {
                                    continue;
                                };
                                if best.is_none_or(|(length, _, _)| prefix.len() > length) {
                                    best = Some((prefix.len(), target, capture));
                                }
                            }
                            best.map(|(_, target, capture)| (target, capture))
                        });
                    if let Some((Json::Array(targets), capture)) = selected {
                        for target in targets {
                            if let Some(target) = target.string() {
                                let path = base.join(target.replace('*', capture));
                                if let Some(found) = self.legacy_path(&path, false, true, known) {
                                    return Some(found);
                                }
                            }
                        }
                    }
                }
                return None;
            }
            current = dir.parent();
        }
        None
    }
    pub fn resolve(
        &mut self,
        anchor: &str,
        module: &str,
        cjs: bool,
        typescript: bool,
        known: &impl Fn(&str) -> bool,
    ) -> Option<String> {
        let key = (anchor.to_owned(), module.to_owned(), cjs, typescript);
        if let Some(found) = self.resolved.get(&key) {
            return found.clone();
        }
        let found = self.resolve_uncached(anchor, module, cjs, typescript, known);
        self.resolved.insert(key, found.clone());
        found
    }
    /// Effective physical host profile; source syntax is considered separately.
    pub fn host_profile(&mut self, anchor: &str) -> HostProfile {
        match Path::new(anchor).extension().and_then(|ext| ext.to_str()) {
            Some("mjs" | "mts") => HostProfile::Esm,
            Some("cjs" | "cts") => HostProfile::CommonJs,
            _ => {
                let Some(parent) = Path::new(anchor).parent() else {
                    return HostProfile::Generic;
                };
                let Some(package) = self.package(parent) else {
                    return HostProfile::Generic;
                };
                let config_path = package.join("package.json");
                if self.invalid.contains(&config_path) {
                    return HostProfile::Unknown;
                }
                match self
                    .config(&config_path)
                    .as_deref()
                    .and_then(|p| p.get("type"))
                    .and_then(Json::string)
                {
                    Some("module") => HostProfile::Esm,
                    Some("commonjs") => HostProfile::CommonJs,
                    _ => HostProfile::Generic,
                }
            }
        }
    }
    /// Conservative source-only selection for callers without physical host context.
    /// Only relative, already indexed paths participate; package configuration is unknown.
    pub fn resolve_source_only(
        anchor: &str,
        module: &str,
        typescript: bool,
        known: &impl Fn(&str) -> bool,
    ) -> Option<String> {
        if !module.starts_with('.') {
            return None;
        }
        let parent = Path::new(anchor).parent()?;
        let path = parent.join(module);
        let fallback = !matches!(
            Path::new(anchor).extension().and_then(|e| e.to_str()),
            Some("mjs" | "mts")
        );
        Self::file(&path, fallback, typescript, known).or_else(|| {
            (fallback || typescript)
                .then(|| Self::file(&path.join("index"), fallback, typescript, known))
                .flatten()
        })
    }
    fn resolve_uncached(
        &mut self,
        anchor: &str,
        module: &str,
        cjs: bool,
        typescript: bool,
        known: &impl Fn(&str) -> bool,
    ) -> Option<String> {
        if module.starts_with("node:")
            || [
                "_http_agent",
                "_http_client",
                "_http_common",
                "_http_incoming",
                "_http_outgoing",
                "_http_server",
                "_stream_duplex",
                "_stream_passthrough",
                "_stream_readable",
                "_stream_transform",
                "_stream_wrap",
                "_stream_writable",
                "_tls_common",
                "_tls_wrap",
                "assert",
                "assert/strict",
                "async_hooks",
                "buffer",
                "child_process",
                "cluster",
                "console",
                "constants",
                "crypto",
                "dgram",
                "diagnostics_channel",
                "dns",
                "dns/promises",
                "domain",
                "events",
                "fs",
                "fs/promises",
                "http",
                "http2",
                "https",
                "inspector",
                "inspector/promises",
                "module",
                "net",
                "os",
                "path",
                "path/posix",
                "path/win32",
                "perf_hooks",
                "process",
                "punycode",
                "querystring",
                "readline",
                "readline/promises",
                "repl",
                "stream",
                "stream/consumers",
                "stream/promises",
                "stream/web",
                "string_decoder",
                "sys",
                "timers",
                "timers/promises",
                "tls",
                "trace_events",
                "tty",
                "url",
                "util",
                "util/types",
                "v8",
                "vm",
                "wasi",
                "worker_threads",
                "zlib",
            ]
            .contains(&module)
        {
            return None;
        }
        let profile = self.host_profile(anchor);
        if profile == HostProfile::Unknown {
            return None;
        }
        let parent = Path::new(anchor).parent()?;
        if module.starts_with("./") || module.starts_with("../") || Path::new(module).is_absolute()
        {
            let fallback = cjs
                || !typescript && matches!(profile, HostProfile::CommonJs | HostProfile::Generic);
            return self.legacy_path(&parent.join(module), fallback, typescript, known);
        }
        if typescript && let Some(found) = self.ts_alias(parent, module, known) {
            return Some(found);
        }
        if module.starts_with('#') {
            let package = self.package(parent)?;
            let config = self.config(&package.join("package.json"))?;
            let target = Self::mapping(config.get("imports")?, module, cjs, false)?;
            if !target.starts_with("./") {
                return None;
            }
            return Self::file(&package.join(target), false, typescript, known);
        }
        let (package, subpath) = if module.starts_with('@') {
            let first = module.find('/')?;
            if let Some(offset) = module[first + 1..].find('/') {
                let at = first + 1 + offset;
                (&module[..at], Some(&module[at + 1..]))
            } else {
                (module, None)
            }
        } else {
            module
                .split_once('/')
                .map_or((module, None), |(p, s)| (p, Some(s)))
        };
        let key = subpath.map_or_else(|| ".".to_owned(), |s| format!("./{s}"));
        let mut current = Some(parent);
        for _ in 0..128 {
            let dir = current?;
            let base = dir.join("node_modules").join(package);
            if let Some(config) = self.config(&base.join("package.json")) {
                if let Some(exports) = config.get("exports") {
                    let target = Self::mapping(exports, &key, cjs, true)?;
                    if !target.starts_with("./")
                        || target.split('/').any(|p| p == ".." || p == "node_modules")
                    {
                        return None;
                    }
                    return Self::file(&base.join(target), false, typescript, known);
                }
                if let Some(subpath) = subpath {
                    return self.legacy_path(&base.join(subpath), cjs, typescript, known);
                }
                if typescript
                    && let Some(types) = config.get("types").and_then(Json::string)
                    && let Some(found) = Self::file(&base.join(types), false, true, known)
                {
                    return Some(found);
                }
                return self.legacy_path(&base, cjs, typescript, known);
            }
            if let Some(found) =
                self.legacy_path(&base.join(subpath.unwrap_or("")), cjs, typescript, known)
            {
                return Some(found);
            }
            current = dir.parent();
        }
        None
    }
}
