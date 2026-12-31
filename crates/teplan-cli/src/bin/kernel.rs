use std::{fs, hint::black_box, time::Instant};
use teplan_core::{outage_flows, outage_loading_parallel};

fn save(path: &str, values: &[f64]) {
    fs::write(
        path,
        values
            .iter()
            .flat_map(|x| x.to_le_bytes())
            .collect::<Vec<_>>(),
    )
    .unwrap();
}

fn main() {
    for name in ["kernel", "replay"] {
        let raw = fs::read(format!("target/{name}.bin")).unwrap();
        let mut values = raw
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| f64::from_le_bytes(*b));
        let n = values.next().unwrap() as usize;
        let m = values.next().unwrap() as usize;
        let ids: Vec<_> = values.by_ref().take(m).map(|x| x as usize).collect();
        if name == "kernel" {
            let base: Vec<_> = values.by_ref().take(n).collect();
            let factors: Vec<_> = values.collect();
            let mut out = vec![0.; n * m];
            outage_flows(&base, &ids, &factors, &mut out);
            save("target/case300.bin", &out);
            continue;
        }
        let hours = values.next().unwrap() as usize;
        let scale: Vec<_> = values.by_ref().take(n).collect();
        let factors: Vec<_> = values.by_ref().take(n * m).collect();
        let base: Vec<_> = values.collect();
        let mut out = vec![0.; hours * m];
        for (engine, workers) in [("rust_serial", 1), ("rust", m)] {
            for run in 0..12 {
                let start = Instant::now();
                for _ in 0..8 {
                    outage_loading_parallel(
                        &base,
                        &ids,
                        &factors,
                        &scale,
                        black_box(&mut out),
                        workers,
                    );
                    black_box(&out);
                }
                if run >= 3 {
                    println!("{}", start.elapsed().as_secs_f64() * 125.);
                }
            }
            save(&format!("target/{engine}.bin"), &out);
        }
    }
}
