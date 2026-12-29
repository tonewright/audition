//! Draws address the selected mod index stream, never the game's replacement range.
use crate::export::Problem;
use stave_doc::Span;
use stave_doc::{Document, Id, Shape, Tree, Value};
use stave_records::Mesh;

/// Read a run or layer from a host's raw export row.
pub fn range(value: Value<'_>) -> Option<[u32; 2]> {
    // Most exports use decimal pairs. Leave other TOML spellings to Stave.
    if value
        .raw()
        .bytes()
        .all(|c| c.is_ascii_digit() || b"[], \t".contains(&c))
    {
        let mut items = value.array()?;
        let mut next = || {
            let item = items.next()?;
            let n = item.raw();
            (n == "0" || !n.starts_with('0'))
                .then(|| item.as_u32())
                .flatten()
        };
        let pair = [next()?, next()?];
        return items.next().is_none().then_some(pair);
    }
    let source = format!("at={}", value.raw());
    let tree = Tree::of(&Document::parse(&source));
    if !tree.faults().is_empty() {
        return None;
    }
    layer_range(&tree, tree.root())
}

/// A layer owns triangles only if it supplies a well-formed range.
pub fn layer_range(tree: &Tree<'_>, item: Id) -> Option<[u32; 2]> {
    let at = tree.get(item, "at")?;
    if tree.shape(at) != Shape::Array || tree.len(at) != 2 {
        return None;
    }
    let mut items = tree.children(at);
    let mut next = || u32::try_from(tree.integer(items.next()?)?).ok();
    Some([next()?, next()?])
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
        for (key, stream) in tree.entries(table) {
            let index = key == "index";
            if index {
                // Inheritance applies only when the override is absent.
                binding = Binding::Invalid;
            }
            let Some((id, file)) = tree
                .get(stream, "file")
                .and_then(|id| tree.string(id).map(|name| (id, name)))
            else {
                self.problem(
                    tree.key_span(stream),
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
            let format = tree.get(stream, "format");
            let width = format
                .filter(|_| index)
                .and_then(|id| tree.string(id))
                .and_then(|f| crate::index_width(&f));
            let stride = tree
                .get(stream, "stride")
                .and_then(|id| tree.integer(id))
                .and_then(|n| u32::try_from(n).ok());
            // Typed indices use the format's width. Their declared stride may be zero.
            let stride = stride.map(|n| width.unwrap_or(n)).filter(|&n| n > 0);
            if stride.is_none() {
                self.problem(
                    tree.key_span(stream),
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
        let sources: std::collections::BTreeMap<_, _> = mesh
            .sources
            .iter()
            .map(|&id| (tree.key(id), self.streams(tree, id, None, default)))
            .collect();
        for component in &mesh.components {
            for run in &component.runs {
                self.draw(tree, run.table, run.range, "run", default, &sources);
            }
            let Some(layers) = tree.get(component.table, "layers") else {
                continue;
            };
            if tree.shape(layers) != Shape::Array {
                self.problem(
                    tree.span(layers),
                    "LAYER002",
                    "Expected an array of layer draws. Give each draw a layer name and an index range.",
                );
                continue;
            }
            for (row, item) in tree.children(layers).enumerate() {
                let name = tree.get(item, "layer");
                let Some((id, label)) = name
                    .and_then(|id| tree.string(id).map(|s| (id, s)))
                    .filter(|(_, s)| !s.trim().is_empty())
                else {
                    self.problem(
                        tree.span(name.unwrap_or(item)),
                        "LAYER002",
                        "Expected a nonempty layer name in this draw.",
                    );
                    continue;
                };
                let range = layer_range(tree, item);
                if locate && range.is_some() {
                    self.layers.insert(
                        crate::layer::Draw {
                            mesh: tree.key(mesh.table).into(),
                            number: component.number,
                            row,
                            name: label.into_owned(),
                        },
                        tree.span(id),
                    );
                }
                self.draw(tree, item, range, "layer", default, &sources);
            }
        }
    }

    fn draw(
        &mut self,
        tree: &Tree<'_>,
        item: Id,
        range: Option<[u32; 2]>,
        kind: &str,
        default: Binding,
        sources: &std::collections::BTreeMap<&str, Binding>,
    ) {
        let at = tree.span(tree.get(item, "at").unwrap_or(item));
        if range.is_none() {
            self.problem(at, "RANGE001", format!(
                "Invalid {kind} range. Set `at = [first, count]` using two unsigned 32-bit integers."
            ));
        }
        let binding = if let Some(id) = tree.get(item, "source") {
            let Some(slot) = tree.string(id).and_then(|name| sources.get(name.as_ref())) else {
                self.problem(tree.span(id), "SOURCE001", format!(
                    "Unknown mesh source {}. Declare it on this mesh or omit `source` to use the mesh buffers.",
                    tree.text(id)
                ));
                return;
            };
            *slot
        } else {
            default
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
