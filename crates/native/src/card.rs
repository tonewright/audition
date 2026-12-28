//! Resolve mod card metadata without opening images or constructing UI objects.
use crate::references::Issue;
use stave_doc::{Id, Shape};
use stave_intent::{Intent, Named};

pub struct Card<T> {
    pub picture: Option<String>,
    pub colour: Option<String>,
    pub sections: Vec<Section<T>>,
}

pub struct Section<T> {
    pub title: Option<Id>,
    pub shown: String,
    pub controls: Vec<(String, Vec<T>)>,
}

fn line(it: &Intent<'_>, at: Option<Id>, issues: &mut Vec<Issue>) -> Option<String> {
    let id = at?;
    let Some(value) = it.string(id) else {
        issues.push(Issue::new(
            it,
            id,
            "CARD001",
            format!("{} is not text", it.text(id)),
        ));
        return None;
    };
    (!value.is_empty()).then(|| value.into_owned())
}

/// Why the authored card image cannot be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unpictured {
    Outside(contained::Refused),
    Kind,
}

impl std::fmt::Display for Unpictured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Outside(why) => why.fmt(f),
            Self::Kind => f.write_str("no .png, .jpg or .dds"),
        }
    }
}

impl std::error::Error for Unpictured {}

/// Resolve a cover, choice or look image to its path inside the mod.
pub fn picture_path(file: &str) -> Result<String, Unpictured> {
    let path = contained::inside(file).map_err(Unpictured::Outside)?;
    let supported = std::path::Path::new(&path).extension().is_some_and(|ext| {
        ["jpeg", "jpg", "png", "dds"]
            .iter()
            .any(|kind| ext.eq_ignore_ascii_case(kind))
    });
    supported.then_some(path).ok_or(Unpictured::Kind)
}

fn picture(it: &Intent<'_>, id: Id, file: &str, issues: &mut Vec<Issue>) {
    if let Err(why) = picture_path(file) {
        issues.push(Issue::new(it, id, "CARD002", format!("`{file}` is {why}")));
    }
}

/// Unusable entries retain their authored text for a host that displays a fallback.
pub fn read<T>(
    it: &Intent<'_>,
    resolve: impl Fn(Named) -> Option<T>,
    issues: &mut Vec<Issue>,
) -> Option<Card<T>> {
    for id in it
        .options
        .iter()
        .flat_map(|o| &o.content)
        .filter_map(|c| c.picture)
        .chain(it.looks.iter().filter_map(|l| l.picture))
    {
        if let Some(file) = it.string(id).filter(|s| !s.is_empty()) {
            picture(it, id, &file, issues)
        }
    }
    let raw = it.card.as_ref()?;
    let colour = line(it, raw.colour, issues);
    if let (Some(at), Some(text)) = (raw.colour, &colour)
        && !text.strip_prefix('#').is_some_and(|hex| {
            matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit())
        })
    {
        issues.push(Issue::new(
            it,
            at,
            "CARD003",
            format!("`{text}` is not a colour, as #7a2e3a"),
        ));
    }
    let cover = line(it, raw.picture, issues);
    if let (Some(id), Some(file)) = (raw.picture, &cover) {
        picture(it, id, file, issues)
    }
    let mut sections = Vec::new();
    for section in &raw.sections {
        let title = section.title;
        if let Some(at) = title
            && it.string(at).is_none()
            && !it.tree.is_table(at)
        {
            issues.push(Issue::new(
                it,
                at,
                "CARD001",
                format!("{} is not text", it.text(at)),
            ));
        }
        let shown = line(it, section.shown, issues).unwrap_or_default();
        if let Some(at) = section.shown
            && !matches!(shown.as_str(), "" | "list" | "chips" | "pictures")
        {
            issues.push(Issue::new(
                it,
                at,
                "CARD004",
                format!("`{shown}` is no way to draw a section: list, chips or pictures"),
            ));
        }
        let mut controls = Vec::new();
        if let Some(at) = section.controls {
            if it.tree.shape(at) != Shape::Array {
                issues.push(Issue::new(
                    it,
                    at,
                    "CARD005",
                    format!("{} is not a list of keys", it.text(at)),
                ));
            } else {
                for id in it.tree.children(at) {
                    let Some(key) = it.string(id) else {
                        issues.push(Issue::new(
                            it,
                            id,
                            "CARD005",
                            format!(
                                "{} is not a switch's, a slider's or a look's key",
                                it.text(id)
                            ),
                        ));
                        continue;
                    };
                    let names: Vec<_> = it.controls(&key).filter_map(&resolve).collect();
                    if names.is_empty() {
                        issues.push(Issue::new(
                            it,
                            id,
                            "CARD006",
                            format!("lists `{key}`, which is no switch, slider or look"),
                        ));
                    }
                    controls.push((key.into_owned(), names));
                }
            }
        }
        sections.push(Section {
            title,
            shown,
            controls,
        });
    }
    Some(Card {
        picture: cover,
        colour,
        sections,
    })
}
