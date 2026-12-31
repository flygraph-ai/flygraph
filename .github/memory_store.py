#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import pathlib
import subprocess
import sys
from collections import Counter

GENESIS = 1000
GROUPS = 3000
NOW = 30000
KINDS = ["task", "depends", "zeta", "alpha", "done", "note", "優先", "é", "z" * 96]


def operations():
    ops = []

    def add(op, **fields):
        item = {"op": op}
        item.update(fields)
        item["time"] = 2000 + len(ops) // 100
        ops.append(item)
        return len(ops) + 1

    for kind in KINDS:
        add("addKind", kind=kind)
    add("addKind", kind="obsolete")
    add("retireKind", kind="obsolete")

    previous = None
    for g in range(GROUPS):
        a_key = f"z-key-{g:05d}" if g % 2 == 0 else f"a-key-{g:05d}"
        b_key = f"m-key-{g:05d}"
        size = [0, 8, 16, 32, 64, 128, 256, 512][g % 8]
        if g % 250 == 0:
            size = 16384
        value = None if g % 17 == 0 else ("v" * size)
        if g % 11 == 0:
            value = "引用\"値" * (1 + g % 12)
        a = add("createNode", key=a_key, kind="task", value=value)
        b = add("createNode", key=b_key, kind=["alpha", "zeta", "優先", "é"][g % 4], value=f"value-{g % 31}")
        add("setNodeKind", node=a, kind="note", value="n" * [0, 4, 64, 1024][g % 4])
        edge = add("createEdge", src=b, dst=a, kind="depends")
        if previous is not None and g % 3 == 0:
            add("labelEdge", edge=edge, kind="zeta")
        else:
            add("setNodeKind", node=b, kind="task", value=str(g))
        holder = f"worker-{g % 13}"
        expires = 5000 if g % 2 == 0 else 1000000
        claim = add("acquireClaim", node=a, holder=holder, expiresAt=expires)
        if g % 4 == 0:
            moved = add("transferClaim", claim=claim, holder="worker-é", expiresAt=expires)
            add("retireClaim", claim=moved)
        else:
            if g % 4 == 1:
                add("retireClaim", claim=claim)
            else:
                add("unsetNodeKind", node=a, kind="note")
            if g % 5 == 0:
                add("retireEdge", edge=edge)
            else:
                add("setNodeKind", node=b, kind="done", value="")
        if g % 10 == 0:
            add("retireNode", node=b)
        elif g % 10 == 1:
            add("setNodeKind", node=a, kind="alpha", value="共有" * 32)
        if previous is not None and g % 4 == 3:
            add("createEdge", src=previous, dst=a, kind="zeta")
        elif g % 4 == 3:
            add("setNodeKind", node=a, kind="zeta", value=None)
        previous = b if g % 10 != 0 else a
    return ops


def encode(ops):
    return "".join(json.dumps(op, ensure_ascii=False, separators=(",", ":")) + "\n" for op in ops).encode("utf-8")


def clean_env():
    env = {k: v for k, v in os.environ.items() if not k.startswith("FLYGRAPH_") and not k.startswith("MALLOC_")}
    env["LC_ALL"] = "C"
    env["TZ"] = "UTC"
    return env


def generate(binary, store):
    binary = str(pathlib.Path(binary).resolve())
    store = pathlib.Path(store).resolve()
    if store.exists() and (not store.is_dir() or any(store.iterdir())):
        raise RuntimeError(f"store path must be absent or an empty directory: {store}")
    ops = operations()
    prefix = [binary, "--dir", str(store)]
    env = clean_env()
    subprocess.run(prefix + ["--now", str(GENESIS), "init"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, check=True, env=env, timeout=60)
    result = subprocess.run(prefix + ["--now", str(GENESIS), "batch", "--replay"], input=encode(ops), stdout=subprocess.PIPE, check=True, env=env, timeout=60)
    ids = json.loads(result.stdout).get("ids", [])
    if len(ids) != len(ops):
        raise RuntimeError(f"expected {len(ops)} batch events, got {len(ids)}")
    data = (store / "log").read_bytes()
    return {
        "events": len(ops) + 1,
        "midpoint": (len(ops) + 1) // 2,
        "log_bytes": len(data),
        "log_sha256": hashlib.sha256(data).hexdigest(),
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", default="target/release/flygraph")
    parser.add_argument("--dir", required=True)
    parser.add_argument("--counts", action="store_true")
    args = parser.parse_args()
    info = generate(args.bin, args.dir)
    if args.counts:
        info["operations"] = dict(sorted(Counter(op["op"] for op in operations()).items()))
    print(json.dumps(info, sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        print(str(error), file=sys.stderr)
        if isinstance(error, subprocess.CalledProcessError):
            sys.stderr.write((error.stderr or b"").decode(errors="replace"))
        sys.exit(1)
