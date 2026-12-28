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

struct Index {
    path: String,
    file: Span,
    format: Span,
    width: Option<u32>,
    draws: Vec<(Span, [u32; 2])>,
}

/// Index declarations and draw locations for one immutable export.
/// File lengths are deliberately supplied anew on every check.
#[derive(Default)]
pub struct Plan {
    indices: Vec<Index>,
    faults: Vec<Problem>,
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
        let mut plan = Self::default();
        for mesh in &export.meshes {
            plan.mesh(tree, mesh);
        }
        plan
    }

    fn mesh(&mut self, tree: &Tree<'_>, mesh: &Mesh) {
        let mut index = |table| {
            let stream = tree.get(table, "index")?;
            let at = tree.get(stream, "file")?;
            let path = tree.string(at)?.into_owned();
            let format = tree.get(stream, "format");
            let width = format
                .and_then(|id| tree.string(id))
                .and_then(|f| crate::index_width(&f));
            let slot = self.indices.len();
            self.indices.push(Index {
                path,
                file: tree.span(at),
                format: tree.span(format.unwrap_or(at)),
                width,
                draws: Vec::new(),
            });
            Some(slot)
        };
        let default = mesh.buffers.and_then(&mut index);
        let sources: std::collections::BTreeMap<_, _> = mesh
            .sources
            .iter()
            .map(|&id| {
                // An omitted override inherits the default. An unreadable override cannot.
                let slot = if tree.get(id, "index").is_some() {
                    index(id)
                } else {
                    default
                };
                (tree.key(id), slot)
            })
            .collect();
        let mut draw = |item, range: Option<[u32; 2]>, kind: &str| {
            let at = tree.get(item, "at");
            let Some(range) = range else {
                self.faults.push(Problem{
                    at:tree.span(at.unwrap_or(item)),code:"RANGE001",
                    message:format!("Invalid {kind} range. Set `at = [first, count]` using two unsigned 32-bit integers."),
                });
                return;
            };
            let slot = if let Some(id) = tree.get(item, "source") {
                let Some(slot) = tree.string(id).and_then(|name| sources.get(name.as_ref())) else {
                    self.faults.push(Problem {
                        at:tree.span(id), code:"SOURCE001",
                        message: format!("Unknown mesh source {}. Declare it on this mesh or omit `source` to use the mesh buffers.",tree.text(id)),
                    });
                    return;
                };
                *slot
            } else {
                default
            };
            // Zero-count rows are placeholders.
            if range[1] != 0
                && let Some(slot) = slot
            {
                self.indices[slot]
                    .draws
                    .push((tree.span(at.unwrap_or(item)), range));
            }
        };
        for component in &mesh.components {
            for run in &component.runs {
                if run.range.is_some() || tree.get(run.table, "at").is_some() {
                    draw(run.table, run.range, "run")
                }
            }
            if let Some(layers) = tree.get(component.table, "layers") {
                for item in tree.children(layers) {
                    if tree.get(item, "layer").is_none() {
                        continue;
                    }
                    draw(item, layer_range(tree, item), "layer");
                }
            }
        }
    }

    /// Missing and empty files already have their own diagnostics.
    pub fn check(
        &self,
        mut size: impl FnMut(&str) -> Option<u64>,
        mut report: impl FnMut(Problem),
    ) {
        for issue in &self.faults {
            report(issue.clone());
        }
        for index in &self.indices {
            let path = &index.path;
            let Some(bytes) = size(path).filter(|&n| n > 0) else {
                continue;
            };
            let Some(stride) = index.width.map(u64::from) else {
                if !index.draws.is_empty() {
                    report(Problem {
                        at: index.format,
                        code: "index_format",
                        message: format!(
                            "Cannot determine the index width of {path:?}. Supply R16_UINT or R32_UINT."
                        ),
                    });
                }
                continue;
            };
            if bytes % stride != 0 {
                report(Problem {
                    at: index.file,
                    code: "BUFFER004",
                    message: format!(
                        "Index file {path:?} has {bytes} bytes, incompatible with {stride}-byte indices."
                    ),
                });
            }
            let capacity = bytes / stride;
            for &(at, [first, count]) in &index.draws {
                if u64::from(first) + u64::from(count) > capacity {
                    report(Problem {
                        at,
                        code: "RANGE002",
                        message: format!(
                            "Draw starts at index {first} and needs {count} indices, but {path:?} contains {capacity}. Check the range or re-export the mesh."
                        ),
                    });
                }
            }
        }
    }
}
