import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import javac_compat as compat


def history_entry(commit: str, compatible: int, compiled: int, total: int) -> dict:
    return {
        "schema_version": 1,
        "recorded_at": "2026-12-23T00:00:00Z",
        "commit": commit,
        "dirty": False,
        "openjdk_ref": "abc123",
        "jdk_version": 'openjdk version "27"',
        "total_files": total,
        "reference_compiled": 100,
        "builtin_compiled": compiled,
        "compatible": compatible,
        "compile_rate": compiled / 100,
        "compatibility_rate": compatible / 100,
        "outcomes": {
            "compatible": compatible,
            "class_set_mismatch": 0,
            "class_bytes_mismatch": compiled - compatible,
            "compile_failed": 100 - compiled,
            "compiler_crash": 0,
            "compiler_timeout": 0,
        },
    }


class CompatibilityReportTests(unittest.TestCase):
    def test_compare_class_files(self) -> None:
        self.assertEqual(
            compat.compare_class_files({"A.class": b"abc"}, {"A.class": b"abc"}),
            ("compatible", {}),
        )
        outcome, detail = compat.compare_class_files(
            {"A.class": b"abc"}, {"B.class": b"abc"}
        )
        self.assertEqual(outcome, "class_set_mismatch")
        self.assertEqual(detail["missing"], ["A.class"])
        self.assertEqual(detail["extra"], ["B.class"])
        outcome, detail = compat.compare_class_files(
            {"A.class": b"abc"}, {"A.class": b"abx"}
        )
        self.assertEqual(outcome, "class_bytes_mismatch")
        self.assertEqual(detail["first_difference_offset"], 2)

    def test_render_svg_handles_single_and_multiple_entries(self) -> None:
        single = compat.render_svg([history_entry("a", 1, 3, 500)])
        self.assertIn("<svg", single)
        self.assertIn("Byte-exact", single)
        self.assertIn("1.00%", single)
        self.assertNotIn("<polyline", single)
        multiple = compat.render_svg(
            [
                history_entry("a", 1, 3, 500),
                history_entry("b", 2, 5, 500),
            ]
        )
        self.assertEqual(multiple.count("<polyline"), 2)
        self.assertIn("2.00%", multiple)
        self.assertIn("5.00%", multiple)

    def test_update_history_appends_and_replaces_same_commit(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "history.jsonl"
            first = history_entry("a", 1, 3, 500)
            compat.update_history(path, first)
            second = history_entry("b", 2, 5, 500)
            entries = compat.update_history(path, second)
            self.assertEqual([entry["commit"] for entry in entries], ["a", "b"])

            replacement = history_entry("b", 3, 5, 500)
            entries = compat.update_history(path, replacement)
            self.assertEqual([entry["commit"] for entry in entries], ["a", "b"])
            self.assertEqual(entries[-1]["compatible"], 3)

    def test_benchmark_writes_history_reports_and_graph(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            corpus = root / "corpus"
            corpus_root = corpus / "test/langtools/tools/javac/pkg"
            corpus_root.mkdir(parents=True)
            (corpus_root / "Hello.java").write_text(
                "class Hello {}\n", encoding="utf-8"
            )
            config_path = root / "config.json"
            config_path.write_text(
                '{"submodule":"vendor/openjdk","path":"test/langtools/tools/javac"}',
                encoding="utf-8",
            )
            compiler = root / "sprocket-javac"
            compiler.write_text("", encoding="utf-8")
            latest = root / "latest.json"
            history = root / "history.jsonl"
            docs = root / "docs"

            def fake_native(java, corpus_root, files, output_root, work_directory):
                for index in range(len(files)):
                    output = output_root / str(index)
                    output.mkdir(parents=True)
                    (output / "Hello.class").write_bytes(b"\xca\xfe\xba\xbe")
                return [True for _ in files]

            def fake_builtin(compiler, source, cwd, output, timeout=20):
                output.mkdir(parents=True, exist_ok=True)
                (output / "Hello.class").write_bytes(b"\xca\xfe\xba\xbe")
                return True, "compiled", "", {"Hello.class": b"\xca\xfe\xba\xbe"}

            args = SimpleNamespace(
                config=config_path,
                corpus=corpus,
                compiler=compiler,
                latest=latest,
                history=history,
                docs_dir=docs,
                java=None,
                workers=1,
                commit="deadbeef",
            )
            with (
                mock.patch.object(compat, "git_head", return_value="abc123"),
                mock.patch.object(compat, "submodule_commit", return_value="abc123"),
                mock.patch.object(
                    compat, "submodule_url", return_value="https://example.invalid/jdk.git"
                ),
                mock.patch.object(compat, "repository_state", return_value=("deadbeef", False)),
                mock.patch.object(compat, "find_java", return_value=Path("/usr/bin/java")),
                mock.patch.object(compat, "java_version", return_value="openjdk 27"),
                mock.patch.object(compat, "compile_native", side_effect=fake_native),
                mock.patch.object(compat, "compile_builtin", side_effect=fake_builtin),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                compat.benchmark(args)

            self.assertTrue(latest.is_file())
            self.assertTrue((docs / "javac-compatibility.svg").is_file())
            self.assertTrue((docs / "javac-compatibility.md").is_file())
            entries = compat.load_history(history)
            self.assertEqual(len(entries), 1)
            self.assertEqual(entries[0]["compatible"], 1)
            self.assertEqual(entries[0]["compatibility_rate"], 1.0)

    def test_render_markdown_uses_reference_denominator(self) -> None:
        entry = history_entry("abcdef0123456789", 1, 3, 500)
        report = {
            "generated_at": entry["recorded_at"],
            "commit": entry["commit"],
            "dirty": False,
            "jdk": {"version": entry["jdk_version"]},
            "corpus": {
                "repository": "https://github.com/openjdk/jdk.git",
                "ref": entry["openjdk_ref"],
                "path": "test/langtools/tools/javac",
                "total_files": 500,
            },
            "summary": {
                "total_files": 500,
                "reference_compiled": 100,
                "builtin_compiled": 3,
                "compatible": 1,
                "compile_rate": 0.03,
                "compatibility_rate": 0.01,
                "outcomes": entry["outcomes"],
            },
            "compatible_files": ["demo/Hello.java"],
        }
        markdown = compat.render_markdown([entry], report)
        self.assertIn("**1 (1.00%)**", markdown)
        self.assertIn("3.00%", markdown)
        self.assertIn("`demo/Hello.java`", markdown)


if __name__ == "__main__":
    unittest.main()
