//! The named game part and optional files a material ships with it.
use crate::input;
use stave_doc::{Id, Shape, Tree};
use stave_intent::Intent;

pub struct GameShader {
    pub object: String,
    pub part: u32,
    pub containers: Option<[Id; 3]>,
    pub textures: Vec<Id>,
}

pub fn named(tree: &Tree<'_>, at: Id) -> Option<(String, u32)> {
    let object = tree.string(tree.get(at, "object")?)?.into_owned();
    let part = u32::try_from(tree.integer(tree.get(at, "part")?)?).ok()?;
    Some((object, part))
}

pub fn read(it: &Intent<'_>, at: Id) -> Result<GameShader, input::Error> {
    const KEYS: [&str; 6] = ["object", "part", "vertex", "pixel", "words", "textures"];
    let listed = || KEYS.map(|key| format!("`{key}`")).join(", ");
    let error = |at, message| input::Error {
        at,
        code: "SHADER001",
        message,
    };
    let t = &it.tree;
    if !t.is_table(at) {
        return Err(error(
            at,
            format!("`game_shader` is not a table of {}", listed()),
        ));
    }
    if let Some((key, id)) = t.entries(at).find(|(k, _)| !KEYS.contains(k)) {
        return Err(error(
            id,
            format!("`game_shader.{key}` is none of {}", listed()),
        ));
    }
    let (object,part)=named(t,at).ok_or_else(||error(at,"`game_shader` names no `object` and `part`: `{ object = \"<object>\", part = <part> }`".into()))?;
    let containers=match ["vertex","pixel","words"].map(|key|t.get(at,key)){
        [None,None,None]=>None,
        [Some(v),Some(p),Some(w)]=>Some([v,p,w]),
        _=>return Err(error(at,"`game_shader` states some of `vertex`, `pixel` and `words`, which come together or not at all".into())),
    };
    let textures = match t.get(at, "textures") {
        None => Vec::new(),
        Some(id) if t.shape(id) == Shape::Array => t.children(id).collect(),
        Some(id) => {
            return Err(error(
                id,
                "`game_shader.textures` is not a list of files".into(),
            ));
        }
    };
    Ok(GameShader {
        object,
        part,
        containers,
        textures,
    })
}
