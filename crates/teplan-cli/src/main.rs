use std::{env, fs::File, io::BufReader, process::ExitCode};
use teplan_core::{Network, Profile};

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let usage = "usage: teplan NETWORK.json [--profile HOURLY.csv BINS [BA]]";
    if args.len() != 1 && (!(4..=5).contains(&args.len()) || args[1] != "--profile") {
        return Err(usage.into());
    }
    let mut network: Network = serde_json::from_reader(BufReader::new(File::open(&args[0])?))?;
    let mut profile = None;
    if args.len() > 1 {
        let ba = args.get(4).map(|s| s.to_str().ok_or(usage)).transpose()?;
        let p = Profile::from_csv(File::open(&args[2])?, ba)?;
        p.apply(&mut network, args[3].to_str().ok_or(usage)?.parse()?)?;
        profile = Some(p);
    }
    let mut result = serde_json::to_value(network.study()?)?;
    if let Some(p) = profile {
        result["profile"] = serde_json::to_value(p)?;
    }
    println!("{}", serde_json::to_string_pretty(&result)?);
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
