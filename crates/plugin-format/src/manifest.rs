//! The plugin manifest is the contract between this app and the website.
//! The website's copy of these rules is `lib/manifest.ts`. Change both together.

use serde::Deserialize;

use crate::catalog::parse_version;

pub const API_VERSION: u32 = 2;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    /// Plugins this one builds on.
    #[serde(default)]
    pub requires: Vec<Requirement>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// Set when the plugin is a voice effect.
    pub pedal: Option<Pedal>,
    /// Pages it adds to the app.
    #[serde(default)]
    pub pages: Vec<Page>,
    /// Functions that plugins requiring this one can call.
    #[serde(default)]
    pub api: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Requirement {
    pub id: String,
    /// The lowest version that works. Later ones do too, up to the next major version.
    pub version: String,
}

/// An unknown permission is an error, so a plugin never runs with less checking than it was written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Files,
    Hotkeys,
    Network,
    Share,
}

#[derive(Debug, Deserialize)]
pub struct Pedal {
    pub controls: Vec<Control>,
}

#[derive(Debug, Deserialize)]
pub struct Page {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Deserialize)]
pub struct Control {
    pub id: String,
    pub label: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: String,
}

impl Manifest {
    pub fn parse(json: &str) -> Result<Self, String> {
        // Checked first, because another version may not have the same fields.
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Version {
            api_version: u32,
        }
        let Version { api_version } = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if api_version != API_VERSION {
            return Err(format!("made for plugin API {api_version}, but this app has {API_VERSION}"));
        }

        let manifest: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        // Ids become folder names, so they must not be able to point anywhere else.
        let pages = manifest.pages.iter().map(|p| &p.id);
        let requires = manifest.requires.iter().map(|r| &r.id);
        if let Some(bad) = [&manifest.id].into_iter().chain(pages).chain(requires).find(|id| !valid_id(id)) {
            return Err(format!("{bad:?} is not a valid id"));
        }
        if manifest.requires.iter().any(|r| r.id == manifest.id) {
            return Err(format!("{} can't need itself", manifest.id));
        }
        let versions = manifest.requires.iter().map(|r| &r.version);
        if let Some(bad) = [&manifest.version].into_iter().chain(versions).find(|v| parse_version(v).is_none()) {
            return Err(format!("{bad:?} is not a version like 1.0.0"));
        }
        for c in manifest.pedal.iter().flat_map(|p| &p.controls) {
            if c.min >= c.max || !(c.min..=c.max).contains(&c.default) {
                return Err(format!("{}: control {} has a bad range", manifest.id, c.id));
            }
        }
        Ok(manifest)
    }
}

fn valid_id(id: &str) -> bool {
    id.len() <= 40
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../contract/plugin.example.json");
    const PAGE_EXAMPLE: &str = include_str!("../../../contract/page-plugin.example.json");

    #[test]
    fn reads_a_pedal() {
        let manifest = Manifest::parse(EXAMPLE).unwrap();
        assert_eq!(manifest.id, "robot");
        assert_eq!(manifest.pedal.unwrap().controls.len(), 2);
    }

    #[test]
    fn reads_a_page_plugin() {
        let manifest = Manifest::parse(PAGE_EXAMPLE).unwrap();
        assert!(manifest.pedal.is_none());
        assert_eq!(manifest.requires[0].id, "soundboard");
        assert_eq!(manifest.permissions, [Permission::Files]);
        assert_eq!(manifest.pages[0].title, "Sound editor");
        assert_eq!(manifest.api, ["openInEditor"]);
    }

    #[test]
    fn rejects_unknown_permissions_and_unsafe_ids() {
        assert!(Manifest::parse(&PAGE_EXAMPLE.replace("\"files\"", "\"share\"")).is_ok());
        assert!(Manifest::parse(&PAGE_EXAMPLE.replace("\"files\"", "\"root\"")).is_err());
        assert!(Manifest::parse(&PAGE_EXAMPLE.replace("\"soundboard\"", "\"../evil\"")).is_err());
        assert!(Manifest::parse(&EXAMPLE.replace("\"robot\"", "\"C:/robot\"")).is_err());
    }

    #[test]
    fn rejects_needing_itself() {
        let own = PAGE_EXAMPLE.replace("\"soundboard\"", "\"sound-editor\"");
        assert!(Manifest::parse(&own).unwrap_err().contains("itself"));
    }

    #[test]
    fn rejects_other_api_versions_and_bad_ranges() {
        assert!(Manifest::parse(&EXAMPLE.replace("\"apiVersion\": 2", "\"apiVersion\": 3")).is_err());
        assert!(Manifest::parse(&EXAMPLE.replace("\"default\": 90", "\"default\": 9000")).is_err());
    }
}
