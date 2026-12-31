//! Hourly residual demand for load-duration studies.
use super::{Network, Result, Snapshot, nonnegative, positive};
use serde::Serialize;
use std::io::Read;

#[derive(Debug, Serialize)]
pub struct Profile {
    pub hours: usize,
    pub interpolated_hours: usize,
    pub net_mwh: f64,
    pub peak_net_mw: f64,
    pub peak_hour_idx: usize,
    #[serde(skip)]
    net: Vec<f64>,
}

fn mw(text: &str) -> Result<Option<f64>> {
    if text.is_empty()
        || ["na", "nan", "null"]
            .iter()
            .any(|s| text.eq_ignore_ascii_case(s))
    {
        return Ok(None);
    }
    text.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(Some)
        .ok_or_else(|| format!("invalid MW value {text:?}"))
}

impl Profile {
    pub fn from_csv(reader: impl Read, authority: Option<&str>) -> Result<Self> {
        let mut csv = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(reader);
        let headers = csv.headers().map_err(|e| e.to_string())?.clone();
        let index = |key: &str| {
            headers
                .iter()
                .position(|s| s == key)
                .ok_or_else(|| format!("missing CSV column {key}"))
        };
        for (i, h) in headers.iter().enumerate() {
            if headers.iter().take(i).any(|s| s == h) {
                return Err(format!("duplicate CSV column {h}"));
            }
        }
        let hour = index("hour_idx")?;
        let ba = if authority.is_some() {
            Some(index("ba")?)
        } else {
            None
        };
        if ba.is_none() && index("ba").is_ok() {
            return Err("specify a balancing authority for panel data".into());
        }
        let net_col = index("net_mw").ok();
        let components = if net_col.is_none() {
            Some((
                index("demand_mw")?,
                index("wind_mw")?,
                index("solar_mw")?,
                index("vre_mw").ok(),
            ))
        } else {
            None
        };
        let mut net = Vec::<f64>::new();
        let mut hours = 0;
        let mut interpolated_hours = 0;
        let mut row = csv::StringRecord::new();
        while csv.read_record(&mut row).map_err(|e| e.to_string())? {
            if ba.is_some_and(|col| row.get(col) != authority) {
                continue;
            }
            if row[hour].parse::<usize>() != Ok(hours) {
                return Err(format!("expected consecutive hour_idx {hours}"));
            }
            hours += 1;
            let value = if let Some((d, w, s, v)) = components {
                match (mw(&row[d])?, mw(&row[w])?, mw(&row[s])?) {
                    (Some(d), Some(w), Some(s)) => {
                        if d < 0.
                            || v.map(|col| mw(&row[col]))
                                .transpose()?
                                .flatten()
                                .is_some_and(|vre| (vre - (w + s)).abs() > 1e-7)
                        {
                            return Err(format!(
                                "inconsistent demand or VRE at hour {}",
                                hours - 1
                            ));
                        }
                        Some(d - (w + s))
                    }
                    _ => None,
                }
            } else {
                mw(&row[net_col.unwrap()])?
            };
            let Some(value) = value else { continue };
            if !nonnegative(value) {
                return Err(format!("invalid net demand at hour {}", hours - 1));
            }
            let gap = hours - net.len() - 1;
            if gap > 0 {
                let prev = *net.last().ok_or("missing first hour")?;
                net.extend(
                    (1..=gap).map(|i| prev + (value - prev) * (i as f64 / (gap + 1) as f64)),
                );
                interpolated_hours += gap;
            }
            net.push(value);
        }
        if net.len() != hours {
            return Err("missing last hour".into());
        }
        let peak_net_mw = net.iter().copied().fold(0., f64::max);
        let net_mwh = net.iter().sum();
        if !positive(peak_net_mw) || !positive(net_mwh) {
            return Err("empty or invalid load profile".into());
        }
        let peak_hour_idx = net.iter().position(|&v| v == peak_net_mw).unwrap();
        Ok(Self {
            net,
            hours,
            interpolated_hours,
            peak_net_mw,
            peak_hour_idx,
            net_mwh,
        })
    }

    pub fn net_mw(&self) -> &[f64] {
        &self.net
    }

    /// Scale each stage's single peak template, reserving one hour for the maximum.
    pub fn apply(&self, network: &mut Network, bins: usize) -> Result<()> {
        network.validate()?;
        if !(2..=self.net.len()).contains(&bins)
            || network
                .stages
                .iter()
                .any(|s| s.snapshots.len() != 1 || s.snapshots[0].load.iter().all(|&v| v == 0.))
        {
            return Err("need 2..=hours bins and one positive peak load template per stage".into());
        }
        let mut sorted = self.net.clone();
        sorted.sort_unstable_by(f64::total_cmp);
        let end = sorted.len() - 1;
        let mut weights = Vec::with_capacity(bins);
        for i in 0..bins - 1 {
            let part = &sorted[i * end / (bins - 1)..(i + 1) * end / (bins - 1)];
            let hours = part.len() as f64;
            weights.push((hours, part.iter().sum::<f64>() / hours / sorted[end]));
        }
        weights.push((1., 1.));
        for stage in &mut network.stages {
            let peak = &stage.snapshots[0];
            stage.snapshots = weights
                .iter()
                .map(|&(hours, scale)| Snapshot {
                    hours,
                    load: peak.load.iter().map(|v| v * scale).collect(),
                    available: peak.available.clone(),
                })
                .collect();
        }
        Ok(())
    }
}
