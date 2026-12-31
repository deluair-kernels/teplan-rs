use std::{env, fs::File, io::BufReader, process::ExitCode};
use teplan_core::Network;

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let path = args
        .next()
        .filter(|_| args.next().is_none())
        .ok_or("usage: teplan NETWORK.json")?;
    let network: Network = serde_json::from_reader(BufReader::new(File::open(path)?))?;
    println!("{}", serde_json::to_string_pretty(&network.study()?)?);
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("teplan: {e}");
            ExitCode::FAILURE
        }
    }
}
