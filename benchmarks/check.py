"""EIA-930 replay, independent case9 enumeration and case300 outage parity."""

import csv
import hashlib
import json
import math
import os
import platform
import shutil
import statistics
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import UTC, datetime
from pathlib import Path

import numpy as np
import scipy
from scipy.linalg import solve
from scipy.optimize import linprog

DIGESTS = {
    "case9": "ee50fc7bf9f6019c0f3a3bc94d20978cc667b08f695dc725d00dbd998b358623",
    "case300": "69a90280e999ef533d94656e0fbc08311f1347c962dd2753ff2005ff5e3f9ac5",
}


def case(name):
    raw = Path(f"target/{name}.m").read_bytes()
    assert hashlib.sha256(raw).hexdigest() == DIGESTS[name]
    text = raw.decode()
    assert "mpc.baseMVA = 100;" in text

    def table(label):
        block = text.split(f"mpc.{label} = [", 1)[1].split("];", 1)[0]
        rows = [s.partition("%")[0].strip().rstrip(";") for s in block.splitlines()]
        return np.array([[float(x) for x in s.split()] for s in rows if s])

    return table


def incidence(bus, branch):
    indices = {v: i for i, v in enumerate(bus[:, 0])}
    a = np.zeros((len(branch), len(bus)))
    for row, line in zip(a, branch):
        row[indices[line[0]]], row[indices[line[1]]] = 1, -1
    return a


def run_plan(data):
    path = Path("target/study.json")
    path.write_text(json.dumps(data))
    return json.loads(subprocess.check_output(["target/release/teplan", path]))


def planning():
    table = case("case9")
    bus, branch, gen = map(table, ["bus", "branch", "gen"])
    # Linear cost terms only. Treat generator 3's tie as an optional investment.
    cost = table("gencost")[:, -2]
    a = incidence(bus, branch)
    b = 100 / branch[:, 3]
    supply = np.eye(len(bus))[:, gen[:, 0].astype(int) - 1]
    load = bus[:, 2]
    limit = branch[:, 5]
    available = gen[:, 8]
    tie = 3

    def lp(removed, caps):
        active = np.ones(len(branch))
        active[list(removed)] = 0
        flow = (active * b)[:, None] * a
        eq = np.column_stack((supply, -a.T @ flow))
        ub = np.pad(np.vstack([flow, -flow]), ((0, 0), (len(gen), 0)))
        return linprog(
            np.r_[cost, np.zeros(len(bus))],
            ub,
            np.tile(limit, 2),
            eq,
            load,
            bounds=[(0, v) for v in caps]
            + [(0, 0)]
            + [(-np.pi, np.pi)] * (len(bus) - 1),
            method="highs",
        )

    lines = [
        {"from": int(e[0] - 1), "to": int(e[1] - 1), "mw": mw, "b": coef}
        for e, mw, coef in zip(branch, limit, b)
    ]
    units = [
        {"bus": int(g[0] - 1), "renewable": False, "marginal": c}
        for g, c in zip(gen, cost)
    ]
    snap = {"hours": 1, "load": load.tolist(), "available": available.tolist()}
    stage = {"discount": 1, "snapshots": [snap]}
    data = {
        "buses": len(bus),
        "angle": np.pi,
        "generators": units,
        "lines": lines,
        "n1": True,
        "stages": [stage],
    }
    for k in range(len(branch)):
        assert lp([k], available).success
    secure = run_plan(data)["plan"]
    assert secure["stages"][0]["outages_checked"] == len(branch)
    assert 0 < secure["stages"][0]["certified_without_lp"] < len(branch)
    np.testing.assert_allclose(
        secure["production"], lp([], available).fun, rtol=0, atol=1e-10
    )
    # Price the tie at half its independently computed one-hour operating saving.
    on, off = lp([], available).fun, lp([tie], available).fun
    assert off > on
    fee = (off - on) / 2
    data["n1"] = False
    early = available.copy()
    early[2] = 0
    first = dict(stage, snapshots=[dict(snap, available=early.tolist())])
    data["stages"] = [first, dict(stage, discount=0.5)]
    lines[tie]["cost"] = [fee, fee]
    result = run_plan(data)
    plan = result["plan"]
    assert [s["active_candidates"] for s in plan["stages"]] == [[], [tie]]
    optimum = min(
        lp([tie] if start else [], early).fun
        + 0.5 * (off if start == 2 else on)
        + [fee, 0.5 * fee, 0][start]
        for start in range(3)
    )
    np.testing.assert_allclose(
        [plan["total"], plan["lower_bound"]], optimum, rtol=0, atol=1e-10
    )
    np.testing.assert_allclose(
        result["benefits"]["benefit_cost"], 2, rtol=0, atol=1e-10
    )
    # With the tie absent, losing the bus 2 connection leaves too little supply.
    data.update(n1=True, stages=[stage])
    lines[tie]["cost"] = [fee]
    study = run_plan(data)
    assert study["baseline"] is None
    assert study["plan"]["stages"][0]["outages_checked"] == len(lines)
    np.testing.assert_allclose(study["plan"]["total"], fee + on, rtol=0, atol=1e-10)
    return optimum, data


def kernel_inputs():
    table = case("case300")
    bus, branch, gen = map(table, ["bus", "branch", "gen"])
    assert np.all(branch[:, 9] == 0) and np.all(branch[:, 10] == 1)
    a = incidence(bus, branch)
    (ref,) = np.flatnonzero(bus[:, 1] == 3)
    a = np.delete(a, ref, axis=1)
    b = 100 / (branch[:, 3] * np.where(branch[:, 8] == 0, 1, branch[:, 8]))
    weighted = b[:, None] * a
    lap = a.T @ weighted
    injection = -bus[:, 2] - bus[:, 4]
    for g in gen:
        injection[bus[:, 0] == g[0]] += g[1] * g[7]
    rhs = np.delete(injection, ref)
    base = weighted @ solve(lap, rhs)
    transfers = weighted @ solve(lap, a.T)
    denom = 1 - transfers.diagonal()
    ids = np.flatnonzero(np.abs(denom) > 1e-8)
    factors = np.ascontiguousarray((transfers[:, ids] / denom[ids]).T)
    factors[np.arange(len(ids)), ids] = -1
    worst = 0.0
    for k in range(len(ids)):
        i = ids[k]
        direct = weighted @ solve(lap - np.outer(a[i], weighted[i]), rhs)
        direct[i] = 0
        worst = max(worst, float(np.max(np.abs(base + factors[k] * base[i] - direct))))
    assert worst <= 1e-10
    np.r_[len(base), len(ids), ids, base, factors.ravel()].astype("<f8").tofile(
        "target/kernel.bin"
    )
    return base, ids, factors, worst


def command(*args):
    return subprocess.check_output(args, text=True).strip()


FILES = {
    "ercot_hourly_2025.csv": "7ff15391e0ea0ff50f24298d3a98f6972095cd49f5e2ae492b4737e8905de84b",
    "pjm_hourly_2025.csv": "3371983e72c79b7cb89eba35afe283fd5b2a920195d5895cc5626bee0bb9aa17",
    "eia930_net_2025.csv": "24b91873192fbb4ab3972b717c7eaad285c441324ef66c4c46977a842c6cb831",
}


def profiles():
    series, summary = {}, {}
    for filename, digest in FILES.items():
        path = Path("data") / filename
        assert hashlib.sha256(path.read_bytes()).hexdigest() == digest
        with path.open() as f:
            rows = csv.DictReader(f)
            for row in rows:
                ba = row.get("ba", filename.split("_")[0].upper())
                values = series.setdefault(ba, [])
                assert int(row["hour_idx"]) == len(values)
                if "net_mw" in row:
                    values.append(float(row["net_mw"]))
                else:
                    d, w, s, v = (
                        float(row[key + "_mw"])
                        for key in ("demand", "wind", "solar", "vre")
                    )
                    assert abs(v - (w + s)) <= 1e-10
                    values.append(d - (w + s))
                    entry = summary.setdefault(
                        ba, {"demand": [], "vre": [], "timestamp": []}
                    )
                    entry["demand"].append(d)
                    entry["vre"].append(v)
                    entry["timestamp"].append(row["lst_timestamp"])
    assert len(series) == 14
    for ba, values in series.items():
        assert len(values) == 8760 and min(values) >= 0
        entry = summary.setdefault(ba, {})
        if "demand" in entry:
            demand, vre, timestamps = (
                entry.pop(k) for k in ("demand", "vre", "timestamp")
            )
            entry.update(
                demand_mwh=math.fsum(demand),
                vre_mwh=math.fsum(vre),
                peak_demand_mw=max(demand),
                peak_demand_lst=timestamps[np.argmax(demand)],
                peak_net_lst=timestamps[np.argmax(values)],
            )
        entry.update(
            net_mwh=math.fsum(values),
            peak_net_mw=max(values),
            peak_hour_idx=int(np.argmax(values)),
        )
    return series, summary


def representative_studies(series, summary):
    # The template written by planning() has one stage with the optional tie.
    for ba, data in series.items():
        args = (
            [f"data/{ba.lower()}_hourly_2025.csv", "24"]
            if ba in ("ERCOT", "PJM")
            else ["data/eia930_net_2025.csv", "24", ba]
        )
        result = json.loads(
            command("target/release/teplan", "target/study.json", "--profile", *args)
        )
        profile = result["profile"]
        assert profile["hours"] == len(data) and profile["interpolated_hours"] == 0
        for key in ("peak_net_mw", "peak_hour_idx", "net_mwh"):
            assert abs(profile[key] - summary[ba][key]) < 1e-6
        plan = result["plan"]
        (stage,) = plan["stages"]
        assert result["baseline"] is None and stage["active_candidates"] == [3]
        assert stage["outages_checked"] == 24 * 9
        ranked = np.sort(data)
        cuts = [i * (len(data) - 1) // 23 for i in range(24)]
        bins = np.split(ranked, cuts[1:])
        assert stage["snapshot_hours"] == [len(b) for b in bins]
        assert stage["certified_by_scaling"] == (len(bins) - 1) * 9
        # Case9 linear merit order, independently checked against dispatch.
        load = (
            np.array([b.mean() for b in bins])
            * case("case9")("bus")[:, 2].sum()
            / max(data)
        )
        dispatched = np.array([sum(h["generation"]) for h in stage["dispatch"]])
        np.testing.assert_allclose(dispatched, load, rtol=0, atol=1e-10)
        cost = case("case9")("gencost")[:, -2]
        cap = case("case9")("gen")[2, 8]
        expected = np.minimum(load, cap) * cost[2] + np.maximum(load - cap, 0) * cost[1]
        np.testing.assert_allclose(
            [h["cost_per_hour"] for h in stage["dispatch"]],
            expected,
            rtol=0,
            atol=1e-10,
        )
        annual = sum(v * len(b) for v, b in zip(expected, bins))
        assert abs(plan["production"] - annual) <= 1e-8
        summary[ba].update(
            case9_production=plan["production"],
            certified_without_lp=stage["certified_without_lp"],
            certified_by_scaling=stage["certified_by_scaling"],
            security_cuts=plan["security_cuts"],
        )


def replay_inputs(series):
    table = case("case9")
    bus, branch, gen = map(table, ["bus", "branch", "gen"])
    # Use the observed residual-demand shape of each authority separately.
    shape = np.concatenate([np.asarray(x) / max(x) for x in series.values()])
    demand = bus[:, 2].sum() * shape
    injections = -bus[:, 2, None] * shape
    remaining = demand.copy()
    for i in np.argsort(table("gencost")[:, -2]):
        mw = np.minimum(gen[i, 8], remaining)
        injections[int(gen[i, 0]) - 1] += mw
        remaining -= mw
    assert not remaining.any()
    a = incidence(bus, branch)[:, 1:]
    w = (100 / branch[:, 3, None]) * a
    lap = a.T @ w
    theta = solve(lap, injections[1:])
    base = np.ascontiguousarray(w @ theta)
    scale = 1 / branch[:, 5]
    assert np.abs(theta).max() < np.pi and np.max(np.abs(base) * scale[:, None]) <= 1
    transfers = w @ solve(lap, a.T)
    denom = 1 - transfers.diagonal()
    ids = np.flatnonzero(np.abs(denom) > 1e-8)
    factors = np.ascontiguousarray((transfers[:, ids] / denom[ids]).T)
    factors[np.arange(len(ids)), ids] = -1
    np.r_[
        len(base), len(ids), ids, len(shape), scale, factors.ravel(), base.ravel()
    ].astype("<f8").tofile("target/replay.bin")
    direct = np.empty((len(ids), len(shape)))
    for r, k in enumerate(ids):
        flow = w @ solve(lap - np.outer(a[k], w[k]), injections[1:])
        flow[k] = 0
        direct[r] = (np.abs(flow) * scale[:, None]).max(axis=0)
    return base, ids, factors, scale, direct


def numpy_runs(base, ids, factors, scale, parallel):
    out = np.empty((len(ids), base.shape[1]))
    buffers = np.empty_like(out)
    tasks = list(zip(ids, factors, out, buffers))

    def outage(task):
        k, row, peak, tmp = task
        peak.fill(0)
        lost = base[k]
        for j, (x, a, inv) in enumerate(zip(base, row, scale)):
            if j == k:
                continue
            np.multiply(lost, a, out=tmp)
            np.add(tmp, x, out=tmp)
            np.abs(tmp, out=tmp)
            np.multiply(tmp, inv, out=tmp)
            np.maximum(peak, tmp, out=peak)

    times = []
    with ThreadPoolExecutor(max_workers=len(ids)) as pool:
        for run in range(12):
            start = time.perf_counter_ns()
            for _ in range(8):
                if parallel:
                    list(pool.map(outage, tasks))
                else:
                    for task in tasks:
                        outage(task)
            elapsed = time.perf_counter_ns() - start
            if run >= 3:
                times.append(elapsed / 8e6)
    out.tofile("target/numpy.bin" if parallel else "target/numpy_serial.bin")
    return times


def main():
    if sys.byteorder != "little" or not __debug__:
        raise RuntimeError(
            "verification requires little-endian Python with assertions enabled"
        )
    optimum, template = planning()
    assert template["n1"] and len(template["stages"]) == 1
    series, summary = profiles()
    representative_studies(series, summary)
    flows, rows, lodf, worst = kernel_inputs()
    base, ids, factors, scale, direct = replay_inputs(series)
    runs = {}
    for engine, path in [
        ("rust", "target/release/kernel"),
        ("clang", "target/reference"),
    ]:
        batches = list(map(float, command(path).splitlines()))
        runs[engine + "_serial"], runs[engine] = batches[:9], batches[9:]
    runs["numpy_serial"] = numpy_runs(base, ids, factors, scale, False)
    runs["numpy"] = numpy_runs(base, ids, factors, scale, True)
    expected = flows + lodf * flows[rows, None]
    assert Path("target/case300.bin").read_bytes() == expected.tobytes()
    assert all(len(v) == 9 and min(v) > 0 for v in runs.values())
    ms = {k: statistics.median(v) for k, v in runs.items()}
    rust = np.fromfile("target/rust.bin").reshape(direct.shape)
    parity = {}
    for engine in runs:
        raw = Path(f"target/{engine}.bin").read_bytes()
        actual = np.frombuffer(raw, dtype="<f8").reshape(direct.shape)
        delta = float(np.max(np.abs(rust - actual)))
        error = float(np.max(np.abs(direct - actual)))
        assert delta <= 1e-10 and error <= 1e-10
        parity[engine] = {
            "sha256": hashlib.sha256(raw).hexdigest(),
            "max_abs_vs_rust": delta,
            "max_abs_vs_direct": error,
            "sum": math.fsum(actual.ravel()),
        }
    host = platform.uname()
    cpu = (
        command("sysctl", "-n", "machdep.cpu.brand_string")
        if host.system == "Darwin"
        else platform.processor() or host.machine
    )
    results = {
        "recorded_utc": datetime.now(UTC).isoformat(),
        "host": [host.system, host.release, host.machine, cpu],
        "logical_cpus": os.cpu_count(),
        "rustc": command("rustc", "-V"),
        "rustflags": os.getenv("RUSTFLAGS"),
        "clang": command("clang", "--version").splitlines()[0],
        "cflags": os.environ["BENCH_CFLAGS"],
        "python": platform.python_version(),
        "numpy": np.__version__,
        "scipy": scipy.__version__,
        "Rscript": shutil.which("Rscript"),
        "physical_memory_bytes": int(command("sysctl", "-n", "hw.memsize"))
        if host.system == "Darwin"
        else os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES"),
        "parallel_workers": len(ids),
        "case9_two_stage_objective": optimum,
        "case300": {
            "outages": len(rows),
            "lines": len(flows),
            "max_abs_direct_mw": worst,
            "rust_numpy_sha256": hashlib.sha256(expected.tobytes()).hexdigest(),
        },
        "input_sha256": {
            **DIGESTS,
            **FILES,
            "replay.bin": hashlib.sha256(
                Path("target/replay.bin").read_bytes()
            ).hexdigest(),
        },
        "profiles": summary,
        "kernel": "case9 peak post-outage branch loading (per unit of rating)",
        "authority_hours": base.shape[1],
        "lines": len(base),
        "outage_ids": ids.tolist(),
        "outage_hours": direct.size,
        "branch_evaluations": direct.size * (len(base) - 1),
        "overloaded_outage_hours": int((rust > 1 + 1e-10).sum()),
        "peak_loading_pu": float(rust.max()),
        "warmup_batches": 3,
        "calls_per_batch": 8,
        "ms_per_call": runs,
        "median_ms": ms,
        "rust_speedup": {
            k: v / ms["rust_serial" if k.endswith("_serial") else "rust"]
            for k, v in ms.items()
        },
        "vs_parallel_rust": {k: v / ms["rust"] for k, v in ms.items()},
        "parity": parity,
    }
    Path("target/results.json").write_text(
        json.dumps(results, indent=2, allow_nan=False) + "\n"
    )
    if sys.argv[1:] == ["--record"]:
        shutil.copyfile("target/results.json", "benchmarks/results.json")
    print(results["host"], ms, results["rust_speedup"], parity["rust"])


if __name__ == "__main__":
    main()
