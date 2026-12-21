use std::{path::Path, process::ExitCode};

use plugin_format::Catalog;

const USAGE: &str = "usage:
  stompbox check          check every plugin in ./plugins
  stompbox plan <id>      show what installing a plugin installs, in order";

/// Audio and the window come later. For now this works with the plugins in the repo.
fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(problems) => {
            eprintln!("{}", problems.join("\n"));
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<String, Vec<String>> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["check"] => {
            let catalog = Catalog::read(Path::new("plugins"))?;
            let problems = catalog.problems();
            if problems.is_empty() { Ok(format!("{} plugins, all good", catalog.iter().count())) } else { Err(problems) }
        }
        ["plan", id] => {
            let catalog = Catalog::read(Path::new("plugins"))?;
            let order = catalog.install_order(id).map_err(|e| vec![e])?;
            Ok(order.iter().map(|m| format!("{} {}", m.name, m.version)).collect::<Vec<_>>().join("\n"))
        }
        _ => Err(vec![USAGE.into()]),
    }
}
