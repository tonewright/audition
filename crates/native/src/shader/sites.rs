//! Map resolved file names back to binding declarations only on a host diagnostic.
use crate::input;
use stave_doc::{Id, Shape};
use stave_intent::Intent;
use std::collections::BTreeMap;

pub fn files(it: &Intent<'_>) -> BTreeMap<String, Id> {
    let t = &it.tree;
    let mut sites = BTreeMap::<String, Id>::new();
    let mut note = |id: Id| {
        if let Ok(path) = input::path(it, id, false) {
            sites
                .entry(path)
                .and_modify(|first| {
                    if t.span(id).from < t.span(*first).from {
                        *first = id
                    }
                })
                .or_insert(id);
        }
    };
    for at in it.materials.iter().filter_map(|m| m.game_shader) {
        if let Ok(game) = super::game::read(it, at) {
            for id in game.containers.into_iter().flatten().chain(game.textures) {
                note(id);
            }
        }
    }
    for id in it.renders.iter().filter_map(|r| r.replaces) {
        note(id);
    }
    let tables = it
        .materials
        .iter()
        .map(|m| (m.hlsl, m.inputs))
        .chain(it.renders.iter().map(|r| (r.hlsl, r.inputs)))
        .chain(it.passes.iter().map(|p| (p.hlsl, p.inputs)));
    for (hlsl, inputs) in tables {
        if let Some(at) = hlsl {
            if t.is_table(at) {
                for (_, id) in t.entries(at) {
                    if t.shape(id) == Shape::String {
                        note(id)
                    }
                }
            } else {
                note(at)
            }
        }
        let Some(table) = inputs else { continue };
        for (_, at) in t.entries(table) {
            let mut value = |id| {
                if let Some(file) = t.get(id, "file") {
                    note(file)
                } else if it.string(id).is_some_and(|s| !input::picture(s.trim())) {
                    note(id)
                }
            };
            if t.shape(at) == Shape::Array {
                for id in t.children(at).filter_map(|row| t.get(row, "value")) {
                    value(id)
                }
            } else {
                value(at)
            }
        }
    }
    sites
}
