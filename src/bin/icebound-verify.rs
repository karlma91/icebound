use icebound::race::{MAX_BYTES, Verified, verify};
use std::{
    env,
    fs::File,
    io::{self, Read},
    process::ExitCode,
};

fn run() -> Result<Verified, String> {
    let mut args = env::args_os().skip(1);
    let path = args.next();
    if args.next().is_some() {
        return Err("usage: icebound-verify [recording.json | -]".into());
    }
    let reader: Box<dyn Read> = match path {
        Some(path) if path != "-" => Box::new(File::open(path).map_err(|e| e.to_string())?),
        _ => Box::new(io::stdin().lock()),
    };
    let mut bytes = Vec::new();
    reader
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    verify(&bytes).map_err(str::to_owned)
}

fn main() -> ExitCode {
    match run() {
        Ok(result) => {
            println!("{}", serde_json::json!({"verified":true,"result":result}));
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("{}", serde_json::json!({"verified":false,"error":error}));
            ExitCode::FAILURE
        }
    }
}
