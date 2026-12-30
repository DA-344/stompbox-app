mod sandbox;

use std::{error::Error, io, path::Path, process::ExitCode};

use cable::{Cable, Switched};
use engine::{Chain, Controls, Live, Pick, devices};
use plugin_format::{Catalog, Manifest, manifest::Control};
use plugin_host::Host;

const USAGE: &str = "usage:
  stompbox talk <plugin> [knob=value ...] [--mic name]
                          games and Discord hear you through a voice effect
  stompbox hear <plugin> [knob=value ...] [--mic name] [--out name]
                          hear yourself through it instead. Use headphones
  stompbox render <plugin> <in.wav> <out.wav> [knob=value ...]
                          put a recording through a voice effect
  stompbox devices        list microphones and outputs
  stompbox check          check every plugin in ./plugins
  stompbox plan <plugin>  show what installing a plugin installs, in order
  stompbox remove-mic     uninstall the Stompbox microphone";

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// The window comes later. For now this runs the plugins in the repo from a terminal.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The app starting itself as administrator, see the cable crate.
    let as_admin = match args.first().map(String::as_str) {
        Some(cable::INSTALL) => Some(cable::install_as_admin()),
        Some(cable::UNINSTALL) => Some(cable::uninstall_as_admin()),
        _ => None,
    };
    if let Some(done) = as_admin {
        std::process::exit(done.map_or_else(|e| e.code().0, |()| 0));
    }
    match run(&args.iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> Result<()> {
    match args {
        ["talk", id, options @ ..] => talk(id, options),
        ["hear", id, options @ ..] => hear(id, options),
        ["remove-mic"] => {
            cable::uninstall()?;
            println!("The Stompbox microphone is gone.");
            Ok(())
        }
        ["render", id, input, output, knobs @ ..] => render(id, Path::new(input), Path::new(output), knobs),
        ["devices"] => {
            let (mics, outs) = devices()?;
            println!("Microphones:\n  {}\nOutputs:\n  {}", mics.join("\n  "), outs.join("\n  "));
            Ok(())
        }
        ["check"] => {
            let catalog = catalog()?;
            let problems = catalog.problems();
            if !problems.is_empty() {
                return Err(problems.join("\n").into());
            }
            println!("{} plugins, all good", catalog.iter().count());
            Ok(())
        }
        ["plan", id] => {
            for m in catalog()?.install_order(id)? {
                println!("{} {}", m.name, m.version);
            }
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn catalog() -> Result<Catalog> {
    Catalog::read(Path::new("plugins")).map_err(|problems| problems.join("\n").into())
}

/// The knobs of a voice effect, at the values given like "tone=120" or else where they start.
fn knobs(manifest: &Manifest, given: &[&str]) -> Result<Vec<f32>> {
    let pedal = manifest.pedal.as_ref().ok_or_else(|| format!("{} isn't a voice effect", manifest.name))?;
    let mut values: Vec<f32> = pedal.controls.iter().map(|c| c.default).collect();
    for text in given {
        let (knob, value) = text.split_once('=').ok_or_else(|| format!("{text:?} should look like knob=value"))?;
        let (index, value) = turn(&pedal.controls, knob, value)?;
        values[index] = value;
    }
    Ok(values)
}

/// Finds a knob, and keeps the value inside its range.
fn turn(controls: &[Control], knob: &str, value: &str) -> Result<(usize, f32)> {
    let index = controls.iter().position(|c| c.id == knob).ok_or_else(|| {
        let ids: Vec<_> = controls.iter().map(|c| c.id.as_str()).collect();
        format!("there is no knob {knob:?}, only {}", ids.join(", "))
    })?;
    let value: f32 = value.parse().ok().filter(|v: &f32| v.is_finite()).ok_or_else(|| format!("{value:?} isn't a number"))?;
    Ok((index, value.clamp(controls[index].min, controls[index].max)))
}

struct Options<'a> {
    mic: Pick<'a>,
    out: Option<&'a str>,
    knobs: Vec<&'a str>,
}

fn options<'a>(given: &[&'a str]) -> Result<Options<'a>> {
    let mut options = Options { mic: Pick::Default, out: None, knobs: Vec::new() };
    let mut given = given.iter();
    while let Some(&option) = given.next() {
        match option {
            "--mic" => options.mic = Pick::Named(given.next().ok_or("--mic needs a name")?),
            "--out" => options.out = Some(given.next().ok_or("--out needs a name")?),
            knob => options.knobs.push(knob),
        }
    }
    Ok(options)
}

fn hear(id: &str, given: &[&str]) -> Result<()> {
    let Options { mic, out, knobs } = options(given)?;
    cable::restore()?;
    play(id, &knobs, Live::new(mic, out.map_or(Pick::Default, Pick::Named))?, None)
}

fn talk(id: &str, given: &[&str]) -> Result<()> {
    let Options { mic, out, knobs } = options(given)?;
    if out.is_some() {
        return Err("--out only works with hear".into());
    }
    if cable::find()?.is_none() {
        println!("Adding the Stompbox microphone. Windows asks for your permission, only this once.");
    }
    let cable = cable::install()?;
    cable::restore()?;
    let live = Live::new(mic, Pick::Id(&cable.speaker))?.hidden();
    if live.mic_is(&cable.mic) {
        return Err("Stompbox can't listen to its own microphone. Choose yours with --mic".into());
    }
    play(id, &knobs, live, Some(&cable))
}

/// Runs until the user quits. With a cable, it's the default microphone meanwhile.
fn play(id: &str, given: &[&str], live: Live, cable: Option<&Cable>) -> Result<()> {
    let catalog = catalog()?;
    let manifest = catalog.get(id).ok_or_else(|| format!("there is no plugin {id:?}"))?;
    let controls = Controls::new(&knobs(manifest, given)?);
    let known = manifest.pedal.as_ref().map_or(&[][..], |p| &p.controls);

    let host = Host::new()?;
    let mut chain = Chain::default();
    chain.add(host.load(&sandbox::build(id)?, live.sample_rate() as f32)?, controls.clone());
    println!("{} -> {} -> {}", live.mic(), manifest.name, live.out());
    let _running = live.start([chain, Chain::default(), Chain::default()], Default::default(), None)?;
    let _switched = cable.map(Switched::to).transpose()?;
    if cable.is_some() {
        println!("Apps that use the default microphone hear you now. In others, choose Stompbox.");
    }

    let ids: Vec<_> = known.iter().map(|c| format!("{} {} to {}", c.id, c.min, c.max)).collect();
    println!("Talk! Type a knob and a value ({}), on, off, or quit.", ids.join(", "));
    for line in io::stdin().lines() {
        let line = line?;
        match line.split_whitespace().collect::<Vec<_>>()[..] {
            ["quit" | "exit"] => break,
            ["on"] => controls.set_on(true),
            ["off"] => controls.set_on(false),
            [knob, value] => match turn(known, knob, value) {
                Ok((index, value)) => controls.set_knob(index, value),
                Err(problem) => println!("{problem}"),
            },
            _ => println!("Try something like: {}", known.first().map_or("off".into(), |c| format!("{} {}", c.id, c.max))),
        }
        if controls.broken() {
            println!("{} crashed, so your voice goes past it unchanged.", manifest.name);
        }
    }
    Ok(())
}

fn render(id: &str, input: &Path, output: &Path, given: &[&str]) -> Result<()> {
    let catalog = catalog()?;
    let manifest = catalog.get(id).ok_or_else(|| format!("there is no plugin {id:?}"))?;
    let controls = Controls::new(&knobs(manifest, given)?);

    let mut wav = hound::WavReader::open(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let spec = wav.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => wav.samples::<f32>().collect::<std::result::Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let full = (1_i64 << (spec.bits_per_sample - 1)) as f32;
            wav.samples::<i32>().map(|s| s.map(|s| s as f32 / full)).collect::<std::result::Result<_, _>>()?
        }
    };
    let mut mono: Vec<f32> = samples.chunks(spec.channels as usize).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();

    let mut chain = Chain::default();
    chain.add(Host::new()?.load(&sandbox::build(id)?, spec.sample_rate as f32)?, controls.clone());
    chain.process(&mut mono);
    if controls.broken() {
        return Err(format!("{} crashed", manifest.name).into());
    }

    let spec = hound::WavSpec { channels: 1, sample_rate: spec.sample_rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut wav = hound::WavWriter::create(output, spec)?;
    mono.into_iter().try_for_each(|sample| wav.write_sample(sample))?;
    wav.finalize()?;
    println!("Saved {}", output.display());
    Ok(())
}
