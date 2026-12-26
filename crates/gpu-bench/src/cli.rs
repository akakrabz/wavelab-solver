//! The benchmark as a program: options, printing, exit code.

use crate::{Control, Event, Options, Size};
use std::process::ExitCode;

const HELP: &str = "\
gpu-bench: is the graphics card worth using for field solving?

  --quick        two small sizes, a few seconds
  --full         five sizes, up to about a million unknowns
  --libs DIR     folder with cuBLAS and cuDSS
  --json FILE    also write the results as JSON
  --reserve GB   card memory to leave for the desktop (default 1)
  --cpu-only     leave the card alone
  --gpu-only     skip the CPU comparison";

/// Run as the options say. The app calls this in a process of its own.
pub fn main(args: impl Iterator<Item = String>) -> ExitCode {
    let (options, json, live) = match parse(args) {
        Ok(Some(o)) => o,
        Ok(None) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };
    let report = crate::run(&options, &Control::default(), &mut |event| match event {
        // a step replaces the one before it
        Event::Step { .. } if live => eprint!("{event}\r"),
        _ => eprintln!("{event}"),
    });
    println!("\n{report}");
    if let Some(path) = json {
        let text = serde_json::to_string_pretty(&report)
            .expect("the report has only plain numbers and text");
        if let Err(e) = std::fs::write(&path, text + "\n") {
            eprintln!("could not write {path}: {e}");
            return ExitCode::FAILURE;
        }
    }
    // a card was asked for, but it gave no good answer
    let worked = !options.gpu
        || report
            .timings
            .iter()
            .any(|t| t.card_gb.is_some() && t.good());
    if worked {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

type Parsed = (Options, Option<String>, bool);

fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Parsed>, String> {
    let (mut o, mut json, mut live) = (Options::default(), None, false);
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--quick" => o.size = Size::Quick,
            "--full" => o.size = Size::Full,
            "--libs" => o.libs = Some(value()?.into()),
            "--json" => json = Some(value()?),
            "--reserve" => {
                let gb: f64 = value()?
                    .parse()
                    .map_err(|_| "--reserve needs a number of GB")?;
                o.reserve = (gb.clamp(0.0, 1000.0) * 1e9) as usize;
            }
            // for the app's console
            "--live" => live = true,
            "--cpu-only" => o.gpu = false,
            "--gpu-only" => o.cpu = false,
            "-h" | "--help" => return Ok(None),
            _ => return Err(format!("unknown option {a}")),
        }
    }
    Ok(Some((o, json, live)))
}
