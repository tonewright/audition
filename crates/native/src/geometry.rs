//! Draws address the selected mod index stream, never the game's replacement range.
use crate::export::Problem;
use stave_doc::Span;
use stave_doc::{Document, Id, Shape, Tree, Value};
use stave_records::{DrawKind, Field, Mesh, streams};

/// Read a run or layer from a host's raw export row.
pub fn range(value: Value<'_>) -> Option<[u32; 2]> {
    // Most exports use decimal pairs. Leave other TOML spellings to Stave.
    if value
        .raw()
        .bytes()
        .all(|c| c.is_ascii_digit() || b"[], \t".contains(&c))
    {
        let body = value.raw().strip_prefix('[')?.strip_suffix(']')?.trim_end();
        let (first, count) = body.strip_suffix(',').unwrap_or(body).split_once(',')?;
        let decimal = |text: &str| {
            let item = Value::of(text);
            if item.raw().starts_with('0') && item.raw() != "0" {
                return None;
            }
            item.as_u32()
        };
        return Some([decimal(first)?, decimal(count)?]);
    }
    let source = format!("at={}", value.raw());
    let tree = Tree::of(&Document::parse(&source));
    if !tree.faults().is_empty() || tree.len(tree.root()) != 1 {
        return None;
    }
    layer_range(&tree, tree.root())
}

/// A layer owns triangles only if it supplies a well-formed range.
pub fn layer_range(tree: &Tree<'_>, item: Id) -> Option<[u32; 2]> {
    stave_records::draw_range(tree, item).value()
}

/// Portable outcome. Missing evidence is distinct from invalid input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Error,
    Warning,
    Unchecked,
    WrongSize { actual: u64, expected: u64 },
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub at: Span,
    pub code: &'static str,
    pub message: String,
    pub kind: Kind,
}

impl From<Problem> for Diagnostic {
    fn from(p: Problem) -> Self {
        Self {
            at: p.at,
            code: p.code,
            message: p.message,
            kind: Kind::Error,
        }
    }
}

// Normalize simple aliases once, without resolving parent traversals
// or overriding a host's policy for shared assets.
fn path(name: std::borrow::Cow<'_, str>) -> String {
    if !name.ends_with(['/', '\\'])
        && (name.contains('\\')
            || name.starts_with("./")
            || name.contains("/./")
            || name.contains("//"))
        && let Ok(local) = contained::plain(&name)
    {
        return local;
    }
    name.into_owned()
}

struct Bindings<'a> {
    default: Binding,
    named: std::collections::BTreeMap<&'a str, Binding>,
}

struct Stream {
    path: String,
    file: Span,
    key: String,
    format: Span,
    width: Option<u32>,
    stride: Option<u32>,
    vertices: Option<u32>,
    draws: Vec<(Span, [u32; 2])>,
}

#[derive(Clone, Copy)]
enum Binding {
    Absent,
    Invalid,
    Bound(usize),
}

/// File declarations and draw locations for one immutable export.
/// File lengths are deliberately supplied anew on every check.
#[derive(Default)]
pub struct Plan {
    streams: Vec<Stream>,
    inputs: Vec<(Span, String)>,
    faults: Vec<Problem>,
    pub(crate) layers: std::collections::BTreeMap<crate::layer::Draw, Span>,
}

impl Plan {
    pub fn read(export: &str) -> Self {
        match crate::export::read(export) {
            Ok((file, records)) => Self::of(file.tree(), &records),
            Err(faults) => Self {
                faults,
                ..Self::default()
            },
        }
    }

    pub fn of(tree: &Tree<'_>, export: &stave_records::Export) -> Self {
        Self::build(tree, export, true)
    }

    /// Check streams when the caller already has the layer locations.
    pub fn review_files(
        tree: &Tree<'_>,
        export: &stave_records::Export,
        size: impl FnMut(&str, Span) -> Option<u64>,
        report: impl FnMut(Diagnostic),
    ) {
        Self::build(tree, export, false).review(size, |_| false, report);
    }

    fn build(tree: &Tree<'_>, export: &stave_records::Export, locate: bool) -> Self {
        let mut plan = Self::default();
        for mesh in &export.meshes {
            plan.mesh(tree, mesh, locate);
            plan.inputs(tree, mesh);
        }
        plan
    }

    fn problem(&mut self, at: Span, code: &'static str, message: impl Into<String>) {
        self.faults.push(Problem {
            at,
            code,
            message: message.into(),
        });
    }

    fn streams(
        &mut self,
        tree: &Tree<'_>,
        table: Id,
        vertices: Option<u32>,
        mut binding: Binding,
    ) -> Binding {
        for stream in streams(tree, table) {
            let key = stream.key;
            let index = key == "index";
            if index {
                // Inheritance applies only when the override is absent.
                binding = Binding::Invalid;
            }
            let Field::Value(id, file) = stream.file else {
                self.problem(
                    tree.key_span(stream.table),
                    "BUFFER001",
                    format!("Expected a file name for stream {key:?}."),
                );
                continue;
            };
            if file.is_empty() {
                self.problem(
                    tree.span(id),
                    "PATH001",
                    format!(
                        "The file path for stream {key:?} is empty. Supply a buffer file name."
                    ),
                );
                continue;
            }
            let format = stream.format.id();
            let width = stream
                .format
                .value()
                .filter(|_| index)
                .and_then(|f| crate::index_width(&f));
            let stride = stream.stride.value();
            // Typed indices use the format's width. Their declared stride may be zero.
            let stride = stride.map(|n| width.unwrap_or(n)).filter(|&n| n > 0);
            if stride.is_none() {
                self.problem(
                    tree.key_span(stream.table),
                    "BUFFER002",
                    format!("Expected a positive stride for stream {key:?}."),
                );
            }
            if index {
                binding = Binding::Bound(self.streams.len());
            }
            self.streams.push(Stream {
                path: path(file),
                file: tree.span(id),
                key: key.into(),
                format: tree.span(format.unwrap_or(id)),
                width,
                stride,
                vertices,
                draws: Vec::new(),
            });
        }
        binding
    }

    fn mesh(&mut self, tree: &Tree<'_>, mesh: &Mesh, locate: bool) {
        let default = mesh.buffers.map_or(Binding::Absent, |id| {
            self.streams(tree, id, mesh.vertices, Binding::Absent)
        });
        let named = mesh
            .sources
            .iter()
            .map(|&id| (tree.key(id), self.streams(tree, id, None, default)))
            .collect();
        let bindings = Bindings { default, named };
        for component in &mesh.components {
            for run in &component.runs {
                let source = tree
                    .get(run.table, "source")
                    .map(|id| (id, tree.string(id)));
                self.draw(
                    tree,
                    run.table,
                    run.range_field(tree),
                    source,
                    "run",
                    &bindings,
                );
            }
            let layers = match component.draws(tree, DrawKind::Layer) {
                Field::Value(_, layers) => layers,
                Field::Absent => continue,
                Field::Malformed(id) => {
                    self.faults.push(crate::layer::bad_rows(tree, id));
                    continue;
                }
            };
            for layer in layers {
                let (id, label) = match &layer.name {
                    Field::Value(id, name) if !name.trim().is_empty() => (*id, name),
                    _ => {
                        self.problem(
                            tree.span(layer.name.id().unwrap_or(layer.table)),
                            "LAYER002",
                            "Expected a nonempty layer name in this draw.",
                        );
                        continue;
                    }
                };
                if locate && layer.range.value().is_some() {
                    self.layers.insert(
                        crate::layer::Draw {
                            mesh: tree.key(mesh.table).into(),
                            number: component.number,
                            row: layer.ordinal,
                            name: label.to_string(),
                        },
                        tree.span(id),
                    );
                }
                let source = layer.source.id().map(|id| (id, layer.source.value()));
                self.draw(tree, layer.table, layer.range, source, "layer", &bindings);
            }
        }
    }

    fn draw(
        &mut self,
        tree: &Tree<'_>,
        item: Id,
        range: Field<[u32; 2]>,
        source: Option<(Id, Option<std::borrow::Cow<'_, str>>)>,
        kind: &str,
        bindings: &Bindings<'_>,
    ) {
        let at = tree.span(range.id().unwrap_or(item));
        let range = range.value();
        if range.is_none() {
            self.problem(at, "RANGE001", format!(
                "Invalid {kind} range. Set `at = [first, count]` using two unsigned 32-bit integers."
            ));
        }
        let binding = if let Some((id, name)) = source {
            let Some(slot) = name.and_then(|name| bindings.named.get(name.as_ref())) else {
                self.problem(tree.span(id), "SOURCE001", format!(
                    "Unknown mesh source {}. Declare it on this mesh or omit `source` to use the mesh buffers.",
                    tree.text(id)
                ));
                return;
            };
            *slot
        } else {
            bindings.default
        };
        let Some(range) = range.filter(|r| r[1] != 0) else {
            return;
        };
        match binding {
            Binding::Bound(slot) => self.streams[slot].draws.push((at, range)),
            Binding::Absent => self.problem(
                at,
                "BUFFER006",
                format!("This {kind} draws indices but has no index buffer. Declare one on the mesh or its selected source."),
            ),
            // The declaration already has its own diagnostic.
            Binding::Invalid => {}
        }
    }

    /// Check bounds and layouts with the default position stream. The caller
    /// reports missing and empty files while providing usable lengths.
    pub fn check(&self, mut size: impl FnMut(&str) -> Option<u64>, report: impl FnMut(Diagnostic)) {
        self.review(|path, _| size(path), |_| false, report)
    }

    /// Supply file evidence at its original declaration and any additional
    /// game-specific vertex slots. A named source may have its own vertex count.
    pub fn review(
        &self,
        mut size: impl FnMut(&str, Span) -> Option<u64>,
        vertex: impl Fn(&str) -> bool,
        mut report: impl FnMut(Diagnostic),
    ) {
        for issue in &self.faults {
            report(issue.clone().into());
        }
        for stream in &self.streams {
            if let Some(bytes) = size(&stream.path, stream.file).filter(|&n| n > 0) {
                stream.check(bytes, &vertex, &mut report);
            }
        }
        for (at, path) in &self.inputs {
            size(path, *at);
        }
    }
}

impl Stream {
    fn check(
        &self,
        bytes: u64,
        vertex: &impl Fn(&str) -> bool,
        report: &mut impl FnMut(Diagnostic),
    ) {
        let path = &self.path;
        if let Some(stride) = self.stride {
            let layout = self
                .vertices
                .filter(|_| self.key == "position" || (self.key != "index" && vertex(&self.key)))
                .map(|n| (n, stride));
            if let Some(crate::FileProblem::Size { vertices, .. }) =
                crate::file_problem(Some(bytes), layout)
            {
                let expected = u64::from(vertices) * u64::from(stride);
                report(Diagnostic {
                    at: self.file,
                    code: "BUFFER005",
                    kind: Kind::WrongSize {
                        actual: bytes,
                        expected,
                    },
                    message: format!(
                        "File {path:?} has {bytes} bytes. Expected {expected} for {vertices} vertices at stride {stride}."
                    ),
                });
            } else if self.key != "index" && !bytes.is_multiple_of(u64::from(stride)) {
                report(Diagnostic {
                    at: self.file,
                    code: "BUFFER003",
                    kind: Kind::Warning,
                    message: format!(
                        "Stream {:?} has {bytes} bytes. Check padding for {stride}-byte records.",
                        self.key
                    ),
                });
            }
        }
        let Some(stride) = self.width.map(u64::from) else {
            if !self.draws.is_empty() {
                report(Diagnostic {
                    at: self.format,
                    code: "index_format",
                    kind: Kind::Unchecked,
                    message: format!(
                        "Cannot determine the index width of {path:?}. Supply R16_UINT or R32_UINT."
                    ),
                });
            }
            return;
        };
        if !bytes.is_multiple_of(stride) {
            report(Diagnostic {
                at: self.file,
                code: "BUFFER004",
                kind: Kind::Error,
                message: format!(
                    "Index file {path:?} has {bytes} bytes, incompatible with {stride}-byte indices."
                ),
            });
        }
        let capacity = bytes / stride;
        for &(at, [first, count]) in &self.draws {
            if u64::from(first) + u64::from(count) > capacity {
                report(Diagnostic {
                    at,
                    code: "RANGE002",
                    kind: Kind::Error,
                    message: format!(
                        "Draw starts at index {first} and needs {count} indices, but {path:?} contains {capacity}. Check the range or re-export the mesh."
                    ),
                });
            }
        }
    }
}

impl Plan {
    fn inputs(&mut self, t: &Tree<'_>, mesh: &Mesh) {
        let mut input = |id: Id| {
            if let Some(name) = t.string(id) {
                if name.is_empty() {
                    self.problem(
                        t.span(id),
                        "PATH001",
                        "The input file path is empty. Supply a file name.",
                    );
                } else {
                    self.inputs.push((t.span(id), path(name)));
                }
            } else {
                self.problem(t.span(id), "BUFFER001", "Expected an input file name.");
            }
        };
        for &(_, row) in &mesh.remaps {
            for key in ["forward", "reverse"] {
                if let Some(id) = t.get(row, key) {
                    input(id)
                }
            }
        }
        for &row in &mesh.resources {
            if let Some(id) = t.path(row, &["start", "file"]) {
                input(id)
            }
        }
        if let Some(shape) = mesh.shapekeys {
            for key in ["starts", "ids", "deltas"] {
                if let Some(id) = t.get(shape, key) {
                    input(id)
                }
            }
            if let Some(list) = t.get(shape, "from") {
                for id in t.children(list) {
                    input(id)
                }
            }
            if let Some(list) = t.get(shape, "recorded") {
                for row in t.children(list) {
                    for key in ["starts", "channels", "deltas"] {
                        if let Some(id) = t.get(row, key) {
                            input(id)
                        }
                    }
                }
            }
        }
        for &pass in &mesh.passes {
            for key in ["hlsl", "reads"] {
                let Some(id) = t.get(pass, key) else { continue };
                if t.shape(id) == Shape::Table {
                    for (_, row) in t.entries(id) {
                        if let Some(id) = t.get(row, "file") {
                            input(id)
                        }
                    }
                } else {
                    input(id)
                }
            }
        }
    }
}
