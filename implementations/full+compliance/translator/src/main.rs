use std::{
    env, fs,
    io::{self, Write},
    process::ExitCode,
};

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let path = args
        .next()
        .filter(|_| args.next().is_none())
        .ok_or("usage: yarrrml-translator input.yml")?;
    let input = fs::read_to_string(&path).map_err(|error| {
        format!(
            "cannot read {}: {error}",
            std::path::Path::new(&path).display()
        )
    })?;
    let translation = yarrrml_translator::translate(&input)?;
    for warning in translation.warnings {
        eprintln!("warning: {warning}");
    }
    io::stdout()
        .lock()
        .write_all(translation.turtle.as_bytes())
        .map_err(|error| format!("cannot write mapping graph: {error}"))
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
