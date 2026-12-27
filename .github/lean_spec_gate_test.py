import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
GATE = ROOT / ".github" / "lean_spec_gate.py"


class LeanSpecGateTest(unittest.TestCase):
    def run_gate(self, cwd):
        return subprocess.run(
            [sys.executable, str(GATE)],
            cwd=str(cwd),
            capture_output=True,
            text=True,
        )

    def copy_spec(self):
        tmp = tempfile.TemporaryDirectory()
        dest = pathlib.Path(tmp.name)
        shutil.copytree(ROOT / "spec", dest / "spec")
        self.addCleanup(tmp.cleanup)
        return dest

    def assert_passes(self, cwd):
        result = self.run_gate(cwd)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertEqual(result.stderr, "")

    def assert_fails(self, cwd, needle):
        result = self.run_gate(cwd)
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(needle, result.stderr)

    def test_locked_spec_passes(self):
        self.assert_passes(ROOT)

    def test_copied_locked_spec_passes(self):
        self.assert_passes(self.copy_spec())

    def test_extra_root_file_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "notes.txt").write_text("x\n", encoding="utf-8")
        self.assert_fails(dest, "spec inventory mismatch")

    def test_extra_lean_dir_file_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "lean" / "notes.txt").write_text("x\n", encoding="utf-8")
        self.assert_fails(dest, "spec inventory mismatch")

    def test_lake_manifest_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "lake-manifest.json").write_text("{}\n", encoding="utf-8")
        self.assert_fails(dest, "spec inventory mismatch")

    def test_uppercase_lean_suffix_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "lean" / "Extra.LEAN").write_text("def x := 1\n", encoding="utf-8")
        self.assert_fails(dest, "spec inventory mismatch")

    def test_olean_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "lean" / "Frame.olean").write_bytes(b"olean")
        self.assert_fails(dest, "spec inventory mismatch")

    def test_extra_subdirectory_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "extra").mkdir()
        self.assert_fails(dest, "spec inventory mismatch")

    def test_nested_subdirectory_rejected(self):
        dest = self.copy_spec()
        nested = dest / "spec" / "lean" / "nested"
        nested.mkdir()
        (nested / "Hidden.lean").write_text("def x := 1\n", encoding="utf-8")
        self.assert_fails(dest, "spec inventory mismatch")

    def test_hidden_file_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / ".hidden").write_text("x\n", encoding="utf-8")
        self.assert_fails(dest, "spec inventory mismatch")

    def test_missing_contract_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "CONTRACT.md").unlink()
        self.assert_fails(dest, "spec inventory mismatch")

    def test_missing_toolchain_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "lean-toolchain").unlink()
        self.assert_fails(dest, "spec inventory mismatch")

    def test_missing_module_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "lean" / "Frame.lean").unlink()
        self.assert_fails(dest, "spec inventory mismatch")

    def test_lakefile_rejected(self):
        dest = self.copy_spec()
        (dest / "spec" / "lakefile.toml").write_text("name = \"x\"\n", encoding="utf-8")
        self.assert_fails(dest, "spec inventory mismatch")

    def test_tab_separated_extra_import_rejected(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text("import\tLean\n" + path.read_text(encoding="utf-8"), encoding="utf-8")
        self.assert_fails(dest, "extra import Lean")

    def test_tab_separated_public_import_rejected(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text("public\timport\tLean\n" + path.read_text(encoding="utf-8"), encoding="utf-8")
        self.assert_fails(dest, "extra import Lean")

    def test_tab_separated_allowed_import_passes(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "R2Facts.lean"
        text = path.read_text(encoding="utf-8")
        self.assertTrue(text.startswith("import R1Rules\n"))
        path.write_text("import\tR1Rules\n" + text[len("import R1Rules\n"):], encoding="utf-8")
        self.assert_passes(dest)

    def test_space_separated_extra_import_rejected(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text("import Lean\n" + path.read_text(encoding="utf-8"), encoding="utf-8")
        self.assert_fails(dest, "extra import Lean")

    def test_opaque_rejected(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text(path.read_text(encoding="utf-8") + "\nopaque hidden : Nat := 0\n", encoding="utf-8")
        self.assert_fails(dest, "forbidden token opaque")

    def test_skip_kernel_tc_rejected(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text(
            path.read_text(encoding="utf-8") + "\nset_option debug.skipKernelTC true\n",
            encoding="utf-8",
        )
        self.assert_fails(dest, "forbidden token skipKernelTC")

    def test_sorry_ax_rejected(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text(path.read_text(encoding="utf-8") + "\ntheorem t : True := sorryAx True true\n", encoding="utf-8")
        self.assert_fails(dest, "forbidden token sorryAx")

    def test_add_decl_without_checking_rejected(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text(
            path.read_text(encoding="utf-8") + "\ndef bypass := addDeclWithoutChecking\n",
            encoding="utf-8",
        )
        self.assert_fails(dest, "forbidden token addDeclWithoutChecking")

    def test_sorry_still_rejected(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text(path.read_text(encoding="utf-8") + "\ntheorem t : True := sorry\n", encoding="utf-8")
        self.assert_fails(dest, "forbidden token sorry")

    def test_forbidden_token_inside_string_passes(self):
        dest = self.copy_spec()
        path = dest / "spec" / "lean" / "Frame.lean"
        path.write_text(
            path.read_text(encoding="utf-8") + '\ndef label := "opaque debug.skipKernelTC sorryAx"\n',
            encoding="utf-8",
        )
        self.assert_passes(dest)


if __name__ == "__main__":
    unittest.main()
