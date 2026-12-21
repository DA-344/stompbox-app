//! All known plugins, and what has to be installed for one of them to work.

use std::{collections::BTreeMap, fs, path::Path};

use crate::Manifest;

#[derive(Debug, Default)]
pub struct Catalog(BTreeMap<String, Manifest>);

impl Catalog {
    pub fn new(manifests: impl IntoIterator<Item = Manifest>) -> Self {
        Self(manifests.into_iter().map(|m| (m.id.clone(), m)).collect())
    }

    /// Reads every `<dir>/<id>/plugin.json`. Reports all broken ones, not just the first.
    pub fn read(dir: &Path) -> Result<Self, Vec<String>> {
        let entries = fs::read_dir(dir).map_err(|e| vec![format!("{}: {e}", dir.display())])?;
        let (mut found, mut problems) = (Vec::new(), Vec::new());
        for folder in entries.filter_map(Result::ok).filter(|e| e.path().is_dir()) {
            let name = folder.file_name().to_string_lossy().into_owned();
            let manifest = fs::read_to_string(folder.path().join("plugin.json"))
                .map_err(|e| e.to_string())
                .and_then(|json| Manifest::parse(&json));
            match manifest {
                Ok(m) if m.id == name => found.push(m),
                Ok(m) => problems.push(format!("plugins/{name}: the folder must be named after its id, {:?}", m.id)),
                Err(e) => problems.push(format!("plugins/{name}/plugin.json: {e}")),
            }
        }
        if problems.is_empty() { Ok(Self::new(found)) } else { Err(problems) }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Manifest> {
        self.0.values()
    }

    pub fn get(&self, id: &str) -> Option<&Manifest> {
        self.0.get(id)
    }

    /// Everything to install for `id`, in order: each plugin comes after the ones it needs.
    /// Fails if something is missing, too old, or needs itself through others.
    pub fn install_order(&self, id: &str) -> Result<Vec<&Manifest>, String> {
        let mut order = Vec::new();
        self.visit(id, &mut Vec::new(), &mut order)?;
        Ok(order)
    }

    fn visit<'a>(&'a self, id: &str, path: &mut Vec<&'a str>, order: &mut Vec<&'a Manifest>) -> Result<(), String> {
        if order.iter().any(|m| m.id == id) {
            return Ok(());
        }
        let manifest = self.0.get(id).ok_or_else(|| match path.last() {
            Some(parent) => format!("{parent} needs {id}, which doesn't exist"),
            None => format!("{id} doesn't exist"),
        })?;
        if let Some(start) = path.iter().position(|p| *p == id) {
            return Err(format!("these plugins need each other in a loop: {} -> {id}", path[start..].join(" -> ")));
        }
        path.push(&manifest.id);
        for need in &manifest.requires {
            if let Some(found) = self.0.get(&need.id)
                && !satisfies(&found.version, &need.version)
            {
                return Err(format!("{id} needs {} {}, but it is at {}", need.id, need.version, found.version));
            }
            self.visit(&need.id, path, order)?;
        }
        path.pop();
        order.push(manifest);
        Ok(())
    }

    /// Everything wrong with how the plugins fit together.
    pub fn problems(&self) -> Vec<String> {
        let mut problems: Vec<_> = self.0.keys().filter_map(|id| self.install_order(id).err()).collect();
        problems.sort();
        problems.dedup();
        problems
    }
}

/// True when `have` is at least `need`, within the same major version.
fn satisfies(have: &str, need: &str) -> bool {
    match (parse_version(have), parse_version(need)) {
        (Some(have), Some(need)) => have[0] == need[0] && have >= need,
        _ => false,
    }
}

pub(crate) fn parse_version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(id: &str, version: &str, requires: &[(&str, &str)]) -> Manifest {
        let requires: Vec<_> = requires.iter().map(|(id, v)| format!(r#"{{"id":"{id}","version":"{v}"}}"#)).collect();
        let json = format!(
            r#"{{"apiVersion":2,"id":"{id}","name":"{id}","version":"{version}","pedal":null,"api":["x"],"requires":[{}]}}"#,
            requires.join(",")
        );
        Manifest::parse(&json).unwrap()
    }

    #[test]
    fn needed_plugins_come_first() {
        let catalog = Catalog::new([
            plugin("a", "1.0.0", &[("b", "1.0.0"), ("c", "1.0.0")]),
            plugin("b", "1.2.0", &[("c", "1.0.0")]),
            plugin("c", "1.0.0", &[]),
        ]);
        let order: Vec<_> = catalog.install_order("a").unwrap().iter().map(|m| m.id.as_str()).collect();
        assert_eq!(order, ["c", "b", "a"]);
    }

    #[test]
    fn loops_missing_and_old_plugins_are_refused() {
        let catalog = Catalog::new([
            plugin("a", "1.0.0", &[("b", "1.0.0")]),
            plugin("b", "1.0.0", &[("a", "1.0.0")]),
            plugin("lost", "1.0.0", &[("ghost", "1.0.0")]),
            plugin("new", "1.0.0", &[("c", "2.0.0")]),
            plugin("c", "1.9.0", &[]),
        ]);
        assert!(catalog.install_order("a").unwrap_err().contains("a -> b -> a"));
        assert!(catalog.install_order("lost").unwrap_err().contains("doesn't exist"));
        assert!(catalog.install_order("new").unwrap_err().contains("it is at 1.9.0"));
        assert_eq!(catalog.problems().len(), 4);
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(satisfies("1.10.0", "1.9.0"));
        assert!(!satisfies("2.0.0", "1.0.0"));
        assert!(!satisfies("1.0", "1.0.0"));
    }

    /// The real plugins in this repo. This is what stops a bad pull request.
    #[test]
    fn this_repos_plugins_work_together() {
        let catalog = Catalog::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins")).unwrap();
        assert_eq!(catalog.problems(), Vec::<String>::new());
    }
}
