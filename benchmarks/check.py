"""Case9 independent LP enumeration and case300 non-islanding outage parity."""
import hashlib
import json
import platform
import statistics
import subprocess
import sys
import time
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
        return linprog(np.r_[cost, np.zeros(len(bus))], ub, np.tile(limit, 2), eq,
                       load, bounds=[(0, v) for v in caps] + [(0, 0)] +
                       [(-np.pi, np.pi)] * (len(bus) - 1), method="highs")

    lines = [{"from": int(e[0]-1), "to": int(e[1]-1), "mw": mw, "b": coef}
             for e, mw, coef in zip(branch, limit, b)]
    units = [{"bus": int(g[0]-1), "renewable": False, "marginal": c}
             for g, c in zip(gen, cost)]
    snap = {"hours": 1, "load": load.tolist(), "available": available.tolist()}
    stage = {"discount": 1, "snapshots": [snap]}
    data = dict(buses=len(bus), angle=np.pi, generators=units, lines=lines,
                n1=True, stages=[stage])
    for k in range(len(branch)):
        assert lp([k], available).success
    secure = run_plan(data)["plan"]
    assert secure["stages"][0]["outages_checked"] == len(branch)
    assert 0 < secure["stages"][0]["certified_without_lp"] < len(branch)
    np.testing.assert_allclose(secure["production"], lp([], available).fun)
    # Price the tie at half its independently computed one-hour operating saving.
    on, off = lp([], available).fun, lp([tie], available).fun
    assert off > on
    fee = (off-on)/2
    data["n1"] = False
    early = available.copy()
    early[2] = 0
    first = dict(stage, snapshots=[dict(snap, available=early.tolist())])
    data["stages"] = [first, dict(stage, discount=0.5)]
    lines[tie]["cost"] = [fee, fee]
    result = run_plan(data)
    plan = result["plan"]
    assert [s["active_candidates"] for s in plan["stages"]] == [[], [tie]]
    optimum = min(lp([tie] if start else [], early).fun +
                  0.5 * (off if start == 2 else on) +
                  [fee, 0.5*fee, 0][start] for start in range(3))
    np.testing.assert_allclose([plan["total"], plan["lower_bound"]], optimum)
    np.testing.assert_allclose(result["benefits"]["benefit_cost"], 2)
    # With the tie absent, losing the bus 2 connection leaves too little supply.
    data.update(n1=True, stages=[stage])
    lines[tie]["cost"] = [fee]
    study = run_plan(data)
    assert study["baseline"] is None
    assert study["plan"]["stages"][0]["outages_checked"] == len(lines)
    np.testing.assert_allclose(study["plan"]["total"], fee + on)
    return optimum


def kernel_inputs():
    table = case("case300")
    bus, branch, gen = map(table, ["bus", "branch", "gen"])
    assert np.all(branch[:, 9] == 0) and np.all(branch[:, 10] == 1)
    a = incidence(bus, branch)
    ref, = np.flatnonzero(bus[:, 1] == 3)
    a = np.delete(a, ref, axis=1)
    b = 100 / (branch[:, 3] * np.where(branch[:, 8] == 0, 1, branch[:, 8]))
    weighted = b[:, None] * a
    lap = a.T @ weighted
    injection = -bus[:, 2] - bus[:, 4]
    for g in gen:
        injection[bus[:, 0] == g[0]] += g[1]*g[7]
    rhs = np.delete(injection, ref)
    base = weighted @ solve(lap, rhs)
    transfers = weighted @ solve(lap, a.T)
    denom = 1 - transfers.diagonal()
    ids = np.flatnonzero(np.abs(denom) > 1e-8)
    factors = np.ascontiguousarray((transfers[:, ids] / denom[ids]).T)
    factors[np.arange(len(ids)), ids] = -1
    for k in range(len(ids)):
        i = ids[k]
        direct = weighted @ solve(lap - np.outer(a[i], weighted[i]), rhs)
        direct[i] = 0
        np.testing.assert_allclose(base + factors[k]*base[i], direct, atol=1e-6)
    np.r_[len(base), len(ids), ids, base, factors.ravel()].astype("<f8").tofile("target/kernel.bin")
    return base, ids, factors


def command(*args):
    return subprocess.check_output(args, text=True).strip()


def main():
    assert sys.byteorder == "little" and __debug__
    optimum = planning()
    base, ids, factors = kernel_inputs()
    out = np.empty_like(factors)
    lost = base[ids, None]
    runs = {}
    for name in ("kernel", "reference"):
        runs[name] = list(map(float, command("target/release/kernel" if name == "kernel" else "target/reference").splitlines()))
    runs["numpy"] = []
    for i in range(12):
        start = time.perf_counter_ns()
        for _ in range(256):
            np.multiply(factors, lost, out=out)
            np.add(base, out, out=out)
        elapsed = time.perf_counter_ns()-start
        if i >= 3:
            runs["numpy"].append(elapsed/256e9)
    assert np.isfinite(out).all()
    raw = out.tobytes()
    for filename in ("rust", "c"):
        assert Path(f"target/{filename}.bin").read_bytes() == raw
    assert all(len(v) == 9 and min(v) > 0 for v in runs.values())
    us = {k: statistics.median(v)*1e6 for k, v in runs.items()}
    host = platform.uname()
    cpu = (command("sysctl", "-n", "machdep.cpu.brand_string")
           if host.system == "Darwin" else platform.processor() or host.machine)
    results = {
        "host": [host.system, host.release, host.machine, cpu],
        "rustc": command("rustc", "-V"),
        "clang": command("clang", "--version").splitlines()[0],
        "python": platform.python_version(), "numpy": np.__version__,
        "scipy": scipy.__version__, "case9_two_stage_objective": optimum,
        "input_sha256": DIGESTS, "kernel": "case300 fixed-injection outage flows",
        "lines": len(base), "outages": len(ids), "warmup_batches": 3,
        "calls_per_batch": 256, "seconds_per_call": runs, "median_us": us,
        "rust_speedup": {k: us[k]/us["kernel"] for k in ("numpy", "reference")},
        "shared_f64le_sha256": hashlib.sha256(raw).hexdigest(),
    }
    Path("benchmarks/results.json").write_text(json.dumps(results, indent=2)+"\n")
    print(results["host"], us, results["rust_speedup"])


if __name__ == "__main__":
    main()
