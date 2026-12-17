use std::io::{self, Write};
use std::process::ExitCode;

fn run() -> Result<(), String> {
    let mut arguments = std::env::args_os().skip(1);
    let Some(path) = arguments.next().filter(|_| arguments.next().is_none()) else {
        return Err("usage: yarrrml-translator INPUT.yml".into());
    };
    let path = std::path::Path::new(&path);
    let input =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let translation = yarrrml_translator::translate(&input)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    for warning in translation.warnings {
        eprintln!("warning: {warning}");
    }
    io::stdout()
        .lock()
        .write_all(translation.turtle.as_bytes())
        .map_err(|error| format!("writing Turtle: {error}"))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
