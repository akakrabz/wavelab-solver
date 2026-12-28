//! The benchmark as a program: options, printing, exit code.

use crate::{Options, Size};
use std::process::ExitCode;

const HELP: &str = "\
gpu-bench: is the graphics card worth using for field solving?

  --quick        two small sizes, a few seconds
  --full         five sizes, up to about a million unknowns
  --libs DIR     folder with cuBLAS and cuDSS
  --cpu-only     leave the card alone
  --gpu-only     skip the CPU comparison";

/// Run as the options say. The app calls this in a process of its own.
pub fn main(args: impl Iterator<Item = String>) -> ExitCode {
    let options = match parse(args) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };
    let report = crate::run(&options);
    println!("\n{report}");
    // a card was asked for, but it gave no good answer
    let on_card = |t: &crate::Timing| t.card_gb.is_some() && t.good();
    if options.gpu && !report.timings.iter().any(on_card) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// None if they ask for help.
fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Options>, String> {
    let mut o = Options::default();
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--quick" => o.size = Size::Quick,
            "--full" => o.size = Size::Full,
            "--libs" => o.libs = Some(value()?.into()),
            // for the app's console
            "--live" => o.live = true,
            "--cpu-only" => o.gpu = false,
            "--gpu-only" => o.cpu = false,
            "-h" | "--help" => return Ok(None),
            _ => return Err(format!("unknown option {a}")),
        }
    }
    if !o.cpu && !o.gpu {
        return Err("--cpu-only and --gpu-only together leave nothing to time".into());
    }
    Ok(Some(o))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_understood_or_explained() {
        let read = |line: &str| parse(line.split_whitespace().map(String::from));
        let o = read("--full --libs /l --live --cpu-only");
        let o = o.unwrap().unwrap();
        assert_eq!(
            (o.size, o.cpu, o.gpu, o.live),
            (Size::Full, true, false, true)
        );
        assert_eq!(o.libs, Some("/l".into()));
        assert!(read("--quick --help").unwrap().is_none());
        for (line, why) in [
            ("--libs", "needs a value"),
            ("--slow", "unknown option --slow"),
            ("--cpu-only --gpu-only", "nothing to time"),
        ] {
            let said = read(line).err().unwrap();
            assert!(said.contains(why), "{line}: {said}");
        }
    }
}
