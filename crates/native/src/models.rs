//! Model names and paths are always local, even in a shared library.
use crate::references::Issue;
use stave_doc::Id;
use stave_intent::Intent;

pub fn key_refused(key: &str) -> Option<contained::Refused> {
    contained::name(key).err()
}

pub fn file_refused(file: &str) -> Option<contained::Refused> {
    contained::plain(file).err()
}

/// Visit only usable model paths. An invalid key cannot name a model folder.
pub fn check(it: &Intent<'_>, issues: &mut Vec<Issue>, mut valid: impl FnMut(&str, Id, &str)) {
    for mesh in &it.meshes {
        let key = it.key(mesh.table);
        let refused = key_refused(key);
        if let Some(why) = &refused {
            issues.push(Issue::new(
                it,
                mesh.table,
                "MODEL002",
                format!("`{key}` cannot be a mesh's key, it is {why}, so the mesh has no model"),
            ));
        }
        let Some(id) = mesh.model else { continue };
        let Some(file) = it.string(id) else { continue };
        if let Some(why) = file_refused(&file) {
            let mut issue = Issue::new(
                it,
                id,
                "PATH001",
                format!("[mesh.{key}]'s `model` `{file}` is {why}, so the mesh has no model"),
            );
            issue.span = it.tree.span(id);
            issues.push(issue);
        } else if refused.is_none() {
            valid(key, id, &file);
        }
    }
}
