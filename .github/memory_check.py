#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import pathlib
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time

from memory_store import NOW, clean_env, generate

TIME = "/usr/bin/time"
LIMITS = pathlib.Path(__file__).with_name("memory_limits.json")


def commands(midpoint):
    return {
        "status": ["status"],
        "node_list": ["node", "list", "--limit", "1"],
        "node_ready": ["node", "ready"],
        "event_list": ["event", "list", "--tail", "10"],
        "as_of": ["--as-of", str(midpoint), "node", "list", "--limit", "1"],
    }


def digest(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def measure(binary, store, work, args, log_bytes):
    rss_path = work / "rss.txt"
    rss_path.unlink(missing_ok=True)
    with (work / "stdout").open("w+b") as out, (work / "stderr").open("w+b") as err:
        cmd = [TIME, "-f", "%M", "-o", str(rss_path), str(binary), "--dir", str(store), "--now", str(NOW)] + args
        start = time.perf_counter()
        result = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=out, stderr=err, env=clean_env(), start_new_session=True)
        expired = threading.Event()

        def expire():
            expired.set()
            try:
                os.killpg(result.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass

        timer = threading.Timer(30, expire)
        timer.daemon = True
        timer.start()
        try:
            result.wait()
            elapsed = (time.perf_counter() - start) * 1000
        finally:
            timer.cancel()
        if expired.is_set():
            raise RuntimeError(f"{' '.join(args)} exceeded 30 seconds")
        out.seek(0)
        err.seek(0)
        stdout = out.read()
        stderr = err.read()
    if result.returncode != 0:
        raise RuntimeError(f"{' '.join(args)} exited {result.returncode}: {stderr.decode(errors='replace')}")
    try:
        rss = int(rss_path.read_text().strip())
    except (OSError, ValueError) as error:
        raise RuntimeError(f"missing peak RSS for {' '.join(args)}") from error
    if rss <= 0:
        raise RuntimeError(f"invalid peak RSS for {' '.join(args)}")
    value = json.loads(stdout)
    if not isinstance(value, dict) or value.get("ok") is not True:
        raise RuntimeError(f"{' '.join(args)} did not return a successful JSON object")
    normalized = stdout.replace(json.dumps(str(store), ensure_ascii=False)[1:-1].encode(), b"<store>")
    return {
        "rss_kib": rss,
        "wall_ms": round(elapsed, 3),
        "ratio": rss * 1024 / log_bytes,
        "output_sha256": hashlib.sha256(normalized).hexdigest(),
    }


def median(samples, key):
    return statistics.median(sample[key] for sample in samples)


def violations(name, samples, info, limits):
    rule = limits["commands"][name]
    rss = median(samples, "rss_kib")
    ratio = rss * 1024 / info["log_bytes"]
    errors = []
    if rss > rule["max_rss_kib"]:
        errors.append(f"{name}: peak RSS {rss} KiB exceeds {rule['max_rss_kib']} KiB")
    if ratio > rule["max_ratio"]:
        errors.append(f"{name}: peak RSS / log size {ratio:.4f} exceeds {rule['max_ratio']}")
    for sample in samples:
        if sample["output_sha256"] != rule["output_sha256"]:
            errors.append(f"{name}: output differs from the recorded 3.0.0 output")
            break
    return errors


def verify_fixture(info, limits):
    for key in ("events", "log_bytes", "log_sha256"):
        if info[key] != limits["fixture"][key]:
            raise RuntimeError(f"fixture {key}: got {info[key]}, expected {limits['fixture'][key]}")


def summarize(samples):
    result = {}
    for key in ("rss_kib", "wall_ms", "ratio"):
        values = [sample[key] for sample in samples]
        result[key] = {
            "median": statistics.median(values),
            "min": min(values),
            "max": max(values),
            "spread": max(values) - min(values),
        }
    return result


def markdown(report):
    info = report["fixture"]
    lines = [
        f"Fixture: {info['events']} events, {info['log_bytes']} log bytes, SHA-256 {info['log_sha256']}",
        "",
        "| Command | Runs | Median peak RSS KiB | RSS spread KiB | Median RSS / log | Median wall ms | Wall spread ms |",
        "|---|---:|---:|---:|---:|---:|---:|",
    ]
    for name, item in report["commands"].items():
        s = item["summary"]
        lines.append(
            f"| {name} | {len(item['samples'])} | {s['rss_kib']['median']} | {s['rss_kib']['spread']} | "
            f"{s['ratio']['median']:.3f} | {s['wall_ms']['median']:.2f} | {s['wall_ms']['spread']:.2f} |"
        )
    limits = report.get("limits")
    if limits:
        lines.append("")
        for name, item in report["commands"].items():
            s = item["summary"]
            rule = limits[name]
            lines.append(
                f"{name}: measured {s['rss_kib']['median']} KiB, limit {rule['max_rss_kib']} KiB, "
                f"ratio {s['ratio']['median']:.4f}, limit {rule['max_ratio']}"
            )
    for failure in report["failures"]:
        lines.append("")
        lines.append(f"FAIL: {failure}")
    return "\n".join(lines) + "\n"


def run(args, work):
    binary = pathlib.Path(args.bin).resolve()
    store = work / "store"
    if not pathlib.Path(TIME).is_file():
        raise RuntimeError(f"{TIME} is required (GNU time)")
    if sys.platform != "linux":
        raise RuntimeError("memory check requires Linux")
    limits = None if args.record else json.loads(pathlib.Path(args.limits).read_text())
    start = time.perf_counter()
    info = generate(binary, store)
    generation_ms = (time.perf_counter() - start) * 1000
    if limits is not None:
        verify_fixture(info, limits)
    all_commands = commands(info["midpoint"])
    if limits is not None and set(limits["commands"]) != set(all_commands):
        raise RuntimeError("limits must define exactly the measured commands")
    samples = {name: [] for name in all_commands}
    for _ in range(args.runs):
        for name, argv in all_commands.items():
            samples[name].append(measure(binary, store, work, argv, info["log_bytes"]))
    failures = []
    if limits is not None:
        for name, argv in all_commands.items():
            errors = violations(name, samples[name], info, limits)
            output_changed = any(s["output_sha256"] != limits["commands"][name]["output_sha256"] for s in samples[name])
            if errors and not output_changed and len(samples[name]) < 3:
                while len(samples[name]) < 3:
                    samples[name].append(measure(binary, store, work, argv, info["log_bytes"]))
                errors = violations(name, samples[name], info, limits)
            failures.extend(errors)
    if digest(store / "log") != info["log_sha256"]:
        failures.append("read commands changed the log")
    return {
        "binary": str(binary),
        "fixture": info,
        "generation_ms": round(generation_ms, 3),
        "commands": {
            name: {"args": all_commands[name], "samples": values, "summary": summarize(values)}
            for name, values in samples.items()
        },
        "limits": None
        if limits is None
        else {
            name: {
                "max_rss_kib": limits["commands"][name]["max_rss_kib"],
                "max_ratio": limits["commands"][name]["max_ratio"],
            }
            for name in all_commands
        },
        "failures": failures,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", default="target/release/flygraph")
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--limits", default=str(LIMITS))
    parser.add_argument("--record", action="store_true")
    parser.add_argument("--json-out")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be at least 1")
    with tempfile.TemporaryDirectory(prefix="flygraph-memory-") as temp:
        report = run(args, pathlib.Path(temp))
    rendered = markdown(report)
    print(rendered, end="")
    if args.json_out:
        pathlib.Path(args.json_out).write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as handle:
            handle.write(rendered)
    return 1 if report["failures"] else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError, ValueError, KeyError, subprocess.SubprocessError) as error:
        print(f"memory check failed: {error}", file=sys.stderr)
        sys.exit(1)
