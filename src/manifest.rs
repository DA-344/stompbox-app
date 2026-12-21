//! The plugin manifest is the contract between this app and the website.
//! The website's copy of these rules is `lib/manifest.ts`. Change both together.

use serde::Deserialize;

pub const API_VERSION: u32 = 1;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub api_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub controls: Vec<Control>,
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
        let manifest: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if manifest.api_version != API_VERSION {
            return Err(format!(
                "{} needs plugin API {}, but this app has {API_VERSION}",
                manifest.id, manifest.api_version
            ));
        }
        for c in &manifest.controls {
            if c.min >= c.max || !(c.min..=c.max).contains(&c.default) {
                return Err(format!("{}: control {} has a bad range", manifest.id, c.id));
            }
        }
        Ok(manifest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../contract/plugin.example.json");

    #[test]
    fn reads_the_shared_example() {
        let manifest = Manifest::parse(EXAMPLE).unwrap();
        assert_eq!(manifest.id, "robot");
        assert_eq!(manifest.controls.len(), 2);
    }

    #[test]
    fn rejects_other_api_versions_and_bad_ranges() {
        assert!(Manifest::parse(&EXAMPLE.replace("\"apiVersion\": 1", "\"apiVersion\": 2")).is_err());
        assert!(Manifest::parse(&EXAMPLE.replace("\"default\": 90", "\"default\": 9000")).is_err());
    }
}
