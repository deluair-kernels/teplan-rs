# EIA-930 hourly data, 2025

VERIFIED 2026-12-31 against the two U.S. Energy Information Administration [Grid Monitor](https://www.eia.gov/electricity/gridmonitor/about) balance files below. The vintage is the 2025 local-standard-time reporting year. SHA-256 identifies the exact input revisions. The publisher's last revision date and the original extraction time of the staged CSVs could not be confirmed. A later download can differ.

| Primary file | SHA-256 of source CSV |
| --- | --- |
| [January–June](https://www.eia.gov/electricity/gridmonitor/sixMonthFiles/EIA930_BALANCE_2025_Jan_Jun.csv) | `fac4bb991dfa1dab3b4b35300ccab54ac99be13a40ce91954db8ddafb2816242` |
| [July–December](https://www.eia.gov/electricity/gridmonitor/sixMonthFiles/EIA930_BALANCE_2025_Jul_Dec.csv) | `1146158b972439db7c7f4cc7d0491e07644ddbf244d03b8ecb44cb2c833d10f1` |

Rows exclude headers. Files are UTF-8 CSV. Power is in MW. Each row represents one hour.

| Committed file | Rows | Columns | SHA-256 |
| --- | ---: | ---: | --- |
| [ercot_hourly_2025.csv](ercot_hourly_2025.csv) | 8,760 | 6 | `7ff15391e0ea0ff50f24298d3a98f6972095cd49f5e2ae492b4737e8905de84b` |
| [pjm_hourly_2025.csv](pjm_hourly_2025.csv) | 8,760 | 6 | `3371983e72c79b7cb89eba35afe283fd5b2a920195d5895cc5626bee0bb9aa17` |
| [eia930_net_2025.csv](eia930_net_2025.csv) | 105,120 | 3 | `24b91873192fbb4ab3972b717c7eaad285c441324ef66c4c46977a842c6cb831` |

## Extraction and missing values

Concatenate the balance files in half-year order. Group by `Balancing Authority` and order by `UTC Time at End of Hour`. Hour indices start at zero within each authority. Use the adjusted demand column and the adjusted net generation columns for wind and solar **without integrated battery storage**. These are zero-based columns 13, 56 and 54 respectively. Wind and solar measure output, not potential production. Residual demand subtracts their sum from demand.

The ERCO and PJM files are byte-for-byte copies of the staged public data. The six fields are `hour_idx`, `lst_timestamp`, `demand_mw`, `wind_mw`, `solar_mw` and `vre_mw` (wind plus solar). To obtain the hour start in fixed local standard time, subtract seven hours for ERCO or six for PJM from the UTC hour end. All three component series have internal gaps at indices 8112–8135 inclusive for ERCO and 7343 for PJM. Linear interpolation between adjacent observed endpoints reproduces the staged components within 2 × 10⁻¹² MW. The 25 interpolated hours are included in totals and replay. The CSV reader therefore sees no additional missing hours in these files.

The panel retains all authorities with 8,760 consecutive hours, complete adjusted components, strictly positive demand and nonnegative residual demand throughout. No interpolation was applied. It contains AVA, AZPS, BPAT, IPCO, ISNE, MISO, PACW, PSCO, PSEI, SOCO, TEPC and TVA in that order. Fields are `ba`, `hour_idx` and `net_mw`. The panel is a load-shape sample. It excludes systems with renewable surplus hours and is unsuitable for estimating national totals or comparing simultaneous UTC peaks.
