use liberations::{ram::Ram, unlock};
use serde::Serialize;
use std::{env, path::PathBuf, process::ExitCode};

const USAGE: &str = "\
liberations unlock OWNER LOAN   make a readable copy in memory for the process OWNER
liberations lock FOLDER         remove that copy
liberations status LOAN         say when a loan ends
liberations version";

/// Answers are one line of JSON, for the KOReader plugin.
fn answer(result: liberations::Result<impl Serialize>) -> ExitCode {
    let (value, code) = match result {
        Ok(value) => (serde_json::to_value(value), ExitCode::SUCCESS),
        Err(e) => (
            Ok(serde_json::json!({ "error": e.code(), "message": e.to_string() })),
            ExitCode::FAILURE,
        ),
    };
    println!("{}", value.expect("answers are plain data"));
    code
}

fn folder(variable: &str, default: &str) -> PathBuf {
    env::var_os(variable).map_or_else(|| default.into(), PathBuf::from)
}

fn main() -> ExitCode {
    // Not on the USB drive, where the key would be one copy away from anyone who plugs it in.
    let home = folder("LIBERATIONS_HOME", "/var/local/liberations");
    let ram = || Ram::open(&folder("LIBERATIONS_RAM", "/dev/shm/liberations"));

    let args: Vec<_> = env::args_os().skip(1).collect();
    let command = args.first().and_then(|a| a.to_str()).unwrap_or("");
    match (command, &args[args.len().min(1)..]) {
        ("unlock", [owner, loan]) => match owner.to_str().and_then(|o| o.parse().ok()) {
            Some(owner) => {
                answer(ram().and_then(|r| unlock::unlock(&home, &r, owner, loan.as_ref())))
            }
            None => usage(),
        },
        ("lock", [folder]) => answer(ram().and_then(|r| r.remove(folder.as_ref()))),
        ("status", [loan]) => answer(unlock::status(&home, loan.as_ref())),
        ("version", []) => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
