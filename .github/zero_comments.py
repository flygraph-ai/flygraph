#!/usr/bin/env python3
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SKIP_DIRS = {".git", "target"}
SCAN_EXTS = {".rs", ".lean", ".toml", ".yml", ".yaml", ".sh", ".py"}
SCAN_NAMES = {".gitignore"}


def line_of(text, index):
    return text.count("\n", 0, index) + 1


def skip_quoted(text, i, quote, raw, triple):
    n = len(text)
    if triple:
        end = quote * 3
        i += 3
        while i < n:
            if not raw and text[i] == "\\":
                i += 2
                continue
            if text.startswith(end, i):
                return i + 3
            i += 1
        return n
    i += 1
    while i < n:
        if not raw and text[i] == "\\":
            i += 2
            continue
        if text[i] == quote:
            return i + 1
        if text[i] == "\n" and quote in "'\"":
            return i
        i += 1
    return n


def rust_raw_info(text, i):
    n = len(text)
    j = i
    if j < n and text[j] in "bcBC":
        j += 1
    raw = False
    hashes = 0
    if j < n and text[j] in "rR":
        raw = True
        j += 1
        while j < n and text[j] == "#":
            hashes += 1
            j += 1
    if j < n and text[j] == '"':
        if raw or j == i or (j == i + 1 and text[i] in "bcBC"):
            if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
                return None
            return j, raw, hashes
    return None


def skip_rust_string(text, i, raw, hashes):
    n = len(text)
    i += 1
    if raw:
        closer = '"' + ("#" * hashes)
        found = text.find(closer, i)
        if found < 0:
            return n
        return found + len(closer)
    while i < n:
        if text[i] == "\\":
            i += 2
            continue
        if text[i] == '"':
            return i + 1
        i += 1
    return n


def scan_rust(text):
    hits = []
    i = 0
    n = len(text)
    while i < n:
        info = rust_raw_info(text, i)
        if info is not None:
            quote_at, raw, hashes = info
            i = skip_rust_string(text, quote_at, raw, hashes)
            continue
        if text[i] == "'":
            if i + 1 < n and text[i + 1] == "\\":
                i += 2
                while i < n and text[i] != "'" and text[i] != "\n":
                    i += 1
                if i < n and text[i] == "'":
                    i += 1
                continue
            if i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
            i += 1
            continue
        if text.startswith("//", i):
            hits.append(line_of(text, i))
            while i < n and text[i] != "\n":
                i += 1
            continue
        if text.startswith("/*", i):
            hits.append(line_of(text, i))
            i += 2
            depth = 1
            while i < n and depth:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            continue
        i += 1
    return hits


def scan_lean(text):
    hits = []
    i = 0
    n = len(text)
    while i < n:
        if text[i] == '"':
            i = skip_quoted(text, i, '"', False, False)
            continue
        if text[i] == "'":
            if i + 1 < n and text[i + 1] == "\\":
                i += 2
                while i < n and text[i] != "'" and text[i] != "\n":
                    i += 1
                if i < n and text[i] == "'":
                    i += 1
                continue
            if i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
            i += 1
            continue
        if text.startswith("--", i):
            hits.append(line_of(text, i))
            while i < n and text[i] != "\n":
                i += 1
            continue
        if text.startswith("/-", i):
            hits.append(line_of(text, i))
            i += 2
            depth = 1
            while i < n and depth:
                if text.startswith("/-", i):
                    depth += 1
                    i += 2
                elif text.startswith("-/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            continue
        i += 1
    return hits


def py_string_at(text, i):
    n = len(text)
    j = i
    raw = False
    seen = 0
    while j < n and text[j] in "rRbBuUfF" and seen < 3:
        if text[j] in "rR":
            raw = True
        j += 1
        seen += 1
    if j < n and text[j] in "'\"":
        if i > 0 and (text[i - 1].isalnum() or text[i - 1] == "_"):
            return None
        pref = text[i:j].lower()
        allowed = {"", "r", "u", "b", "f", "br", "rb", "fr", "rf"}
        if pref not in allowed:
            if text[i] in "'\"":
                return i, False, text[i] * 3 == text[i:i + 3]
            return None
        quote = text[j]
        triple = text.startswith(quote * 3, j)
        return j, raw, triple
    if text[i] in "'\"":
        quote = text[i]
        return i, False, text.startswith(quote * 3, i)
    return None


def scan_python(text):
    hits = []
    i = 0
    n = len(text)
    first = True
    if text.startswith("#!"):
        nl = text.find("\n")
        i = n if nl < 0 else nl + 1
        first = False
    while i < n:
        info = py_string_at(text, i)
        if info is not None:
            quote_at, raw, triple = info
            i = skip_quoted(text, quote_at, text[quote_at], raw, triple)
            first = False
            continue
        if text[i] == "#":
            hits.append(line_of(text, i))
            while i < n and text[i] != "\n":
                i += 1
            continue
        if text[i] == "\n":
            first = True
        elif text[i] not in " \t":
            first = False
        i += 1
    return hits


def scan_toml(text):
    hits = []
    i = 0
    n = len(text)
    while i < n:
        if text.startswith('"""', i):
            i = skip_quoted(text, i, '"', False, True)
            continue
        if text.startswith("'''", i):
            i = skip_quoted(text, i, "'", True, True)
            continue
        if text[i] == '"':
            i = skip_quoted(text, i, '"', False, False)
            continue
        if text[i] == "'":
            i = skip_quoted(text, i, "'", True, False)
            continue
        if text[i] == "#":
            hits.append(line_of(text, i))
            while i < n and text[i] != "\n":
                i += 1
            continue
        i += 1
    return hits


def yaml_block_header(line):
    stripped = line.lstrip(" ")
    if not stripped:
        return False
    if stripped[0] in "|>":
        rest = stripped[1:]
        while rest and rest[0] in "+-0123456789":
            rest = rest[1:]
        return rest.strip() == ""
    if ":" in stripped:
        after = stripped.split(":", 1)[1].lstrip(" ")
        if after and after[0] in "|>":
            rest = after[1:]
            while rest and rest[0] in "+-0123456789":
                rest = rest[1:]
            return rest.strip() == ""
    return False


def yaml_run_block(line):
    stripped = line.lstrip(" ")
    if stripped.startswith("- "):
        stripped = stripped[2:].lstrip(" ")
    return stripped.startswith("run:")


def shell_line_comment(raw):
    j = 0
    n = len(raw)
    while j < n:
        if raw[j] == "'":
            j += 1
            while j < n and raw[j] != "'":
                j += 1
            if j < n:
                j += 1
            continue
        if raw[j] == '"':
            j += 1
            while j < n:
                if raw[j] == "\\":
                    j += 2
                    continue
                if raw[j] == '"':
                    j += 1
                    break
                j += 1
            continue
        if raw[j] == "\\":
            j += 2
            continue
        if raw[j] == "#" and (j == 0 or raw[j - 1] in " \t"):
            return True
        j += 1
    return False


def scan_yaml(text):
    hits = []
    lines = text.splitlines(keepends=True)
    i = 0
    block_indent = None
    block_is_run = False
    while i < len(lines):
        line = lines[i]
        raw = line[:-1] if line.endswith("\n") else line
        indent = len(raw) - len(raw.lstrip(" "))
        if block_indent is not None:
            if raw.strip() == "" or indent > block_indent:
                if raw.strip() != "":
                    if block_is_run:
                        if shell_line_comment(raw):
                            hits.append(i + 1)
                    elif raw.lstrip(" \t").startswith("#"):
                        hits.append(i + 1)
                i += 1
                continue
            block_indent = None
            block_is_run = False
        if yaml_block_header(raw):
            block_indent = indent
            block_is_run = yaml_run_block(raw)
            i += 1
            continue
        j = 0
        n = len(raw)
        while j < n:
            if raw[j] in "'\"":
                quote = raw[j]
                j += 1
                while j < n:
                    if quote == '"' and raw[j] == "\\":
                        j += 2
                        continue
                    if raw[j] == quote:
                        if quote == "'" and j + 1 < n and raw[j + 1] == "'":
                            j += 2
                            continue
                        j += 1
                        break
                    j += 1
                continue
            if raw[j] == "#" and (j == 0 or raw[j - 1] in " \t"):
                hits.append(i + 1)
                break
            j += 1
        i += 1
    return hits


def scan_cargo_lock(text):
    lines = text.splitlines(keepends=True)
    i = 0
    while i < len(lines) and lines[i].lstrip(" \t").startswith("#"):
        i += 1
    hits = scan_toml("".join(lines[i:]))
    return [line + i for line in hits]


def scan_shell(text):
    hits = []
    i = 0
    n = len(text)
    if text.startswith("#!"):
        nl = text.find("\n")
        i = n if nl < 0 else nl + 1
    while i < n:
        if text[i] == "'":
            i = skip_quoted(text, i, "'", True, False)
            continue
        if text[i] == '"':
            i = skip_quoted(text, i, '"', False, False)
            continue
        if text[i] == "\\":
            i += 2
            continue
        if text[i] == "#" and (i == 0 or text[i - 1] in " \t\n;|&()"):
            hits.append(line_of(text, i))
            while i < n and text[i] != "\n":
                i += 1
            continue
        i += 1
    return hits


def scan_gitignore(text):
    hits = []
    lines = text.splitlines()
    for idx, line in enumerate(lines, 1):
        stripped = line.lstrip(" \t")
        if stripped.startswith("#"):
            hits.append(idx)
    return hits


def scan_file(path, text):
    name = os.path.basename(path)
    if name == "Cargo.lock":
        return scan_cargo_lock(text)
    ext = os.path.splitext(name)[1]
    if ext == ".rs":
        return scan_rust(text)
    if ext == ".lean":
        return scan_lean(text)
    if ext == ".toml":
        return scan_toml(text)
    if ext in {".yml", ".yaml"}:
        return scan_yaml(text)
    if ext == ".sh":
        return scan_shell(text)
    if ext == ".py":
        return scan_python(text)
    if name == ".gitignore":
        return scan_gitignore(text)
    return []


def should_scan(path):
    name = os.path.basename(path)
    if name == "Cargo.lock":
        return True
    if name in SCAN_NAMES:
        return True
    return os.path.splitext(name)[1] in SCAN_EXTS


def main():
    failed = 0
    for dirpath, dirnames, filenames in os.walk(ROOT):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for filename in filenames:
            path = os.path.join(dirpath, filename)
            if not should_scan(path):
                continue
            with open(path, "r", encoding="utf-8") as handle:
                text = handle.read()
            hits = scan_file(path, text)
            rel = os.path.relpath(path, ROOT)
            for line in hits:
                sys.stderr.write("%s:%d: comment\n" % (rel, line))
                failed = 1
    return failed


if __name__ == "__main__":
    sys.exit(main())
