use std::{fs, hint::black_box, time::Instant};
use teplan_core::outage_flows;

fn main() {
    let raw = fs::read("target/kernel.bin").unwrap();
    let mut values = raw
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| f64::from_le_bytes(*b));
    let n = values.next().unwrap() as usize;
    let m = values.next().unwrap() as usize;
    let ids: Vec<_> = values.by_ref().take(m).map(|x| x as usize).collect();
    let base: Vec<_> = values.by_ref().take(n).collect();
    let factors: Vec<_> = values.collect();
    let mut out = vec![0.; n * m];
    for run in 0..12 {
        let start = Instant::now();
        for _ in 0..256 {
            outage_flows(&base, &ids, &factors, black_box(&mut out));
            black_box(&out);
        }
        if run >= 3 {
            println!("{}", start.elapsed().as_secs_f64() / 256.);
        }
    }
    fs::write(
        "target/rust.bin",
        out.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(),
    )
    .unwrap();
}
