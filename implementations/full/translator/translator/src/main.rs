use std::{
    env, fs,
    io::{self, Write},
    process::ExitCode,
};

fn run() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.len() != 1 {
        return Err("usage: yarrrml-translator INPUT.yml".into());
    }
    let input = fs::read_to_string(&args[0])
        .map_err(|error| format!("cannot read {:?}: {error}", args[0]))?;
    let (turtle, warnings) = yarrrml_translator::translate(&input)?;
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
    io::stdout()
        .lock()
        .write_all(turtle.as_bytes())
        .map_err(|error| error.to_string())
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
