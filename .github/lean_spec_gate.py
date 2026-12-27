import os
import pathlib
import re
import sys

SPEC = pathlib.Path("spec")
EXPECTED_FILES = [
    "CONTRACT.md",
    "lean-toolchain",
    "lean/Frame.lean",
    "lean/Observers.lean",
    "lean/R1Rules.lean",
    "lean/R2Facts.lean",
    "lean/R3Codec.lean",
    "lean/R4Replay.lean",
    "lean/R5Store.lean",
    "lean/R7Header.lean",
    "lean/R8Trace.lean",
]
EXPECTED_DIRS = [
    "lean",
]
MODULES = [
    "Frame",
    "R1Rules",
    "R2Facts",
    "R3Codec",
    "R4Replay",
    "R7Header",
    "R5Store",
    "Observers",
    "R8Trace",
]
CHECKER_ROOTS = ["R7Header", "R8Trace", "R5Store"]
FORBIDDEN = {
    "sorry",
    "admit",
    "axiom",
    "partial",
    "unsafe",
    "implemented_by",
    "extern",
    "native_decide",
    "opaque",
    "skipKernelTC",
    "sorryAx",
    "addDeclWithoutChecking",
}
FORBIDDEN_DOTTED = [
    "debug.skipKernelTC",
]
IMPORT_RE = re.compile(
    r"^(?:(?:public|private|meta)\s+)*import\s+(?:all\s+)?([A-Za-z_][A-Za-z0-9_']*(?:\.[A-Za-z_][A-Za-z0-9_']*)*)\s*$"
)
IMPORT_TOKEN_RE = re.compile(r"(^|\s)import(\s|$)")
TOKEN_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_']*")
DOTTED_RE = re.compile(
    r"(?<![A-Za-z0-9_'])("
    + "|".join(re.escape(name) for name in FORBIDDEN_DOTTED)
    + r")(?![A-Za-z0-9_'])"
)


def fail(message):
    sys.stderr.write(message + "\n")
    sys.exit(1)


def strip_lean_strings(text):
    out = []
    i = 0
    n = len(text)
    while i < n:
        if text[i] == '"':
            out.append(" ")
            i += 1
            while i < n:
                if text[i] == "\\":
                    i += 2
                    continue
                if text[i] == '"':
                    i += 1
                    break
                i += 1
            continue
        if text[i] == "'":
            if i + 2 < n and text[i + 2] == "'":
                out.append(" ")
                i += 3
                continue
            if i + 1 < n and text[i + 1] == "\\":
                out.append(" ")
                i += 2
                while i < n and text[i] != "'" and text[i] != "\n":
                    i += 1
                if i < n and text[i] == "'":
                    i += 1
                continue
        out.append(text[i])
        i += 1
    return "".join(out)


def module_imports(path, text):
    found = []
    for line_no, raw in enumerate(text.splitlines(), 1):
        stripped = raw.strip()
        if not stripped:
            continue
        if IMPORT_TOKEN_RE.search(stripped) is None:
            continue
        match = IMPORT_RE.match(stripped)
        if match is None:
            fail("%s:%d: unparsed import" % (path, line_no))
        found.append(match.group(1))
    return found


def closure(imports, root):
    seen = set()
    stack = [root]
    while stack:
        current = stack.pop()
        if current in seen:
            continue
        seen.add(current)
        stack.extend(imports.get(current, []))
    return seen


def spec_inventory(spec):
    files = []
    dirs = []
    for dirpath, dirnames, filenames in os.walk(spec, followlinks=False):
        base = pathlib.Path(dirpath)
        kept = []
        for name in dirnames:
            path = base / name
            if path.is_symlink():
                fail("spec inventory mismatch")
            dirs.append(path.relative_to(spec).as_posix())
            kept.append(name)
        dirnames[:] = kept
        for name in filenames:
            path = base / name
            if path.is_symlink() or not path.is_file():
                fail("spec inventory mismatch")
            files.append(path.relative_to(spec).as_posix())
    return sorted(files), sorted(dirs)


def main():
    if not SPEC.is_dir():
        fail("spec directory missing")
    files, dirs = spec_inventory(SPEC)
    if files != EXPECTED_FILES or dirs != EXPECTED_DIRS:
        fail("spec inventory mismatch")
    lakefiles = sorted(path.relative_to(SPEC).as_posix() for path in SPEC.rglob("lakefile.*"))
    if lakefiles:
        fail("lakefile is forbidden under spec")
    imports = {}
    errors = []
    for module in MODULES:
        path = SPEC / "lean" / (module + ".lean")
        text = path.read_text(encoding="utf-8")
        stripped = strip_lean_strings(text)
        for token in TOKEN_RE.findall(stripped):
            if token in FORBIDDEN:
                errors.append("%s: forbidden token %s" % (path.as_posix(), token))
        for match in DOTTED_RE.finditer(stripped):
            errors.append("%s: forbidden token %s" % (path.as_posix(), match.group(1)))
        parsed = module_imports(path.as_posix(), text)
        for name in parsed:
            if name not in MODULES:
                errors.append("%s: extra import %s" % (path.as_posix(), name))
        imports[module] = parsed
    covered = set()
    for root in CHECKER_ROOTS:
        covered |= closure(imports, root)
    if covered != set(MODULES):
        errors.append("checker roots do not cover every spec module")
    imported = set()
    for names in imports.values():
        imported.update(names)
    computed_roots = [module for module in MODULES if module not in imported]
    extra_roots = [module for module in computed_roots if module not in CHECKER_ROOTS]
    if extra_roots:
        errors.append("unchecked root modules: %s" % " ".join(extra_roots))
    if errors:
        fail("\n".join(errors))


if __name__ == "__main__":
    main()
