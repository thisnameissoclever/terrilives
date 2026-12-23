"""Tests for check-doc-ids.py fence handling, root resolution, and id checks."""

import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "check-doc-ids.py"
WIN_HIDE = {"creationflags": subprocess.CREATE_NO_WINDOW} if os.name == "nt" else {}


def load_module():
    spec = importlib.util.spec_from_file_location("check_doc_ids", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


doc_ids = load_module()


class CheckDocIdsTests(unittest.TestCase):
    def write_doc(self, folder: Path, name: str, text: str) -> None:
        target = folder / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")

    def test_live_repository_passes_and_runs_from_outside_root(self):
        self.assertEqual(doc_ids.main(), 0)
        result = subprocess.run(
            [sys.executable, "-B", str(SCRIPT)],
            cwd=tempfile.gettempdir(),
            capture_output=True,
            text=True,
            **WIN_HIDE,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Documentation ids are unique and allocation-free.", result.stdout)

    def test_nested_and_inline_code_fences_follow_commonmark_rules(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.write_doc(
                root,
                "docs/lessons-learned.md",
                "\n".join([
                    "## [L1] Valid",
                    "````markdown",
                    "```",
                    "## [L99] Inside nested backticks",
                    "~~~",
                    "## [L100] Inside tilde line",
                    "```",
                    "````",
                    "```example``` inline code stays on one line",
                    "## [L75] Exposed after inline triple backticks",
                ]) + "\n",
            )
            problems = doc_ids.check("docs/lessons-learned.md", "L", 74, root=root)
            self.assertEqual(len(problems), 1, problems)
            self.assertIn("[L75]", problems[0])
            self.assertIn(":10:", problems[0])

    def test_unclosed_code_fence_fails_at_opening_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.write_doc(
                root,
                "docs/lessons-learned.md",
                "\n".join([
                    "## [L1] Valid",
                    "~~~markdown",
                    "## [L99] Hidden behind unclosed fence",
                ]) + "\n",
            )
            problems = doc_ids.check("docs/lessons-learned.md", "L", 74, root=root)
            self.assertTrue(any(":2: unclosed code fence" in item for item in problems), problems)

    def test_invalid_numeric_slug_and_duplicate_ids_are_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.write_doc(
                root,
                "docs/lessons-learned.md",
                "\n".join([
                    "## [L1] First",
                    "## [L01] Leading zero collision",
                    "## [L0] Zero id",
                    "## [L75] Past closed series",
                    "## [L74-extra] Starts with a digit",
                    "## [L74extra] Distinct non-hyphenated invalid id",
                    "## [L\u00b2] Unicode superscript digit",
                    "## [L\u0663] Arabic-Indic digit",
                    "## [L--75] Double dash non-slug",
                    "## [L-valid-slug] Valid slug",
                ]) + "\n",
            )
            raw_problems = doc_ids.check("docs/lessons-learned.md", "L", 74, root=root)
            problems = "\n".join(raw_problems)
            self.assertIn("[L01] is not a valid historical number", problems)
            self.assertIn("[L01] is already used at line 1 (as [L1])", problems)
            self.assertIn("[L0] is not a valid historical number", problems)
            self.assertIn("[L75] reaches for the counter", problems)
            self.assertIn("[L74-extra] starts with a number", problems)
            self.assertIn("[L74extra] starts with a number", problems)
            self.assertFalse(any("[L74extra]" in item and "already used" in item for item in raw_problems))
            self.assertIn("[L\u00b2] is not a valid slug id", problems)
            self.assertIn("[L\u0663] is not a valid slug id", problems)
            self.assertIn("[L--75] is not a valid slug id", problems)
            self.assertNotIn("[L-valid-slug]", problems)

            self.write_doc(
                root,
                "docs/alpha-feel-notes.md",
                "\n".join([
                    "## [A-24] Dashed",
                    "## [A24] Undashed duplicate",
                    "## [A--25] Bad double dash",
                ]) + "\n",
            )
            alpha_problems = "\n".join(doc_ids.check("docs/alpha-feel-notes.md", "A", 25, root=root))
            self.assertIn("[A24] is already used at line 1 (as [A-24])", alpha_problems)
            self.assertIn("[A--25] is not a valid slug id", alpha_problems)


if __name__ == "__main__":
    unittest.main()
