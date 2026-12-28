//! File evidence for hosts that already resolved the declarations into a plan.
use super::{Files, Found, Host, ReadError};
use crate::shader::{Fallback, fallback};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A path can supply several stages, an ordinary input, or both. Collect all
/// uses before probing it so a compiled stage cannot mask a missing input.
pub struct Bindings<'a, S>(BTreeMap<&'a Path, BTreeSet<Option<S>>>);
impl<S> Default for Bindings<'_, S> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<'a, S: Copy + Ord> Bindings<'a, S> {
    pub fn file(&mut self, path: &'a Path) {
        self.0.entry(path).or_default().insert(None);
    }
    pub fn shader(&mut self, path: &'a Path, stage: S) {
        self.0.entry(path).or_default().insert(Some(stage));
    }

    pub fn inspect<H: Host>(
        self,
        files: &mut Files,
        relative: impl Fn(&Path) -> String,
        mut stat: impl FnMut(&Path) -> Result<Option<u64>, ReadError<H::Refused>>,
        mut compiled: impl FnMut(&Path, S) -> Option<bool>,
    ) -> Vec<(String, Found<H>)> {
        let mut findings = Vec::new();
        for (path, uses) in self.0 {
            let name = relative(path);
            let Some(found) = files.inspect(&name, None, || stat(path)) else {
                continue;
            };
            if matches!(found, Found::Missing { .. }) {
                let stages = uses
                    .into_iter()
                    .map(|stage| stage.map_or(Some(false), |s| compiled(path, s)));
                // Only cache an absence as reported if this check actually reports it.
                let fallback = fallback(&name, stages);
                if fallback != Fallback::Missing {
                    files.0.remove(&name);
                }
                match fallback {
                    Fallback::Available => continue,
                    Fallback::Unknown(what) => {
                        findings.push((name, Found::Doubt { what }));
                        continue;
                    }
                    Fallback::Missing => {}
                }
            }
            findings.push((name, found));
        }
        findings
    }
}
