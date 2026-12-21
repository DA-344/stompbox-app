mod manifest;

use std::process::ExitCode;

/// Audio comes later. For now this checks a plugin manifest: `stompbox plugin.json`
fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: stompbox <plugin.json>");
        return ExitCode::FAILURE;
    };
    let result = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|json| manifest::Manifest::parse(&json));
    match result {
        Ok(m) => {
            println!("{} {} is valid", m.name, m.version);
            for c in m.pedal.iter().flat_map(|p| &p.controls) {
                println!("  knob {} ({}): {} to {} {}, starts at {}", c.label, c.id, c.min, c.max, c.unit, c.default);
            }
            for p in &m.pages {
                println!("  page {} ({})", p.title, p.id);
            }
            for r in &m.requires {
                println!("  needs {} {}", r.id, r.version);
            }
            if !m.permissions.is_empty() {
                println!("  may use {:?}", m.permissions);
            }
            if !m.api.is_empty() {
                println!("  offers {}", m.api.join(", "));
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{path}: {e}");
            ExitCode::FAILURE
        }
    }
}
