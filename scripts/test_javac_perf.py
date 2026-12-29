import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import javac_perf as perf
from javac_perf_lib import runner as perf_runner


def metric_set(scale: float) -> dict:
    return {
        "wall_time_ms": 1000.0 * scale,
        "cpu_time_ms": 900.0 * scale,
        "max_rss_bytes": int(100_000_000 * scale),
        "instructions": int(1_000_000_000 * scale),
        "allocations": int(500_000 * scale),
        "allocation_bytes": int(50_000_000 * scale),
        "io_read_bytes": int(10_000_000 * scale),
        "io_write_bytes": int(100_000 * scale),
        "io_bytes": int(10_100_000 * scale),
        "disk_read_bytes": int(1_000_000 * scale),
        "disk_write_bytes": int(50_000 * scale),
        "minor_page_faults": int(1000 * scale),
        "major_page_faults": 1,
        "voluntary_context_switches": 20,
        "involuntary_context_switches": 2,
        "output_bytes": 5000,
    }


def history_entry(commit: str, scale: float) -> dict:
    openjdk = metric_set(1.0)
    sprocket = metric_set(scale)
    return {
        "schema_version": 1,
        "recorded_at": "2026-12-29T00:00:00Z",
        "commit": commit,
        "dirty": False,
        "openjdk_ref": "abc123",
        "jdk_version": 'openjdk version "27"',
        "files": 24,
        "runs": 5,
        "sprocket": sprocket,
        "openjdk": openjdk,
        "ratios": perf.compute_ratios(sprocket, openjdk),
    }


class PerformanceReportTests(unittest.TestCase):
    def test_parse_callgrind_ir(self) -> None:
        text = (
            "version: 1\n"
            "events: Ir Dr Dw\n"
            "fn=main\n"
            "0 10 20 30\n"
            "summary: 12345 100 200\n"
        )
        self.assertEqual(perf.parse_callgrind_ir(text), 12345)
        totals = "events: Ir\n" + "totals: 777\n"
        self.assertEqual(perf.parse_callgrind_ir(totals), 777)
        with self.assertRaises(SystemExit):
            perf.parse_callgrind_ir("events: Dr\nsummary: 1\n")

    def test_parse_perf_stat_instructions(self) -> None:
        output = " 1,234,567      instructions:u\n"
        self.assertEqual(perf.parse_perf_stat_instructions(output), 1234567)
        csv_output = "12345,,instructions,100.00,1.00\n"
        self.assertEqual(perf.parse_perf_stat_instructions(csv_output), 12345)
        with self.assertRaises(SystemExit):
            perf.parse_perf_stat_instructions("not supported,,instructions\n")

    def test_parse_batch_results(self) -> None:
        perf.parse_batch_results("OK\t0\nOK\t1\n", 2)
        with self.assertRaises(SystemExit):
            perf.parse_batch_results("OK\t0\nFAIL\t1\n", 2)
        with self.assertRaises(SystemExit):
            perf.parse_batch_results("OK\t0\n", 2)
        with self.assertRaises(SystemExit):
            perf.parse_batch_results("wat\t0\n", 1)
        with self.assertRaises(SystemExit):
            perf.parse_batch_results("OK\t0\nOK\t0\n", 2)

    def test_parse_shim_and_allocation_stats(self) -> None:
        shim = (
            "allocations=10\nallocation_bytes=2000\n"
            "read_bytes=300\nwrite_bytes=400\n"
        )
        parsed = perf.parse_shim_stats(shim)
        self.assertEqual(parsed["allocations"], 10)
        self.assertEqual(parsed["write_bytes"], 400)
        with self.assertRaises(SystemExit):
            perf.parse_shim_stats("allocations=10\n")
        allocation = perf.parse_allocation_stats(
            "allocations=5\nallocation_bytes=123\n"
        )
        self.assertEqual(allocation["allocation_bytes"], 123)

    def test_prepare_manifest_and_aggregate_samples(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            corpus = root / "corpus"
            source = corpus / "pkg/Hello.java"
            source.parent.mkdir(parents=True)
            source.write_text("class Hello {}\n", encoding="utf-8")
            manifest = root / "manifest.tsv"
            output = root / "out"
            perf.prepare_manifest(manifest, [Path("pkg/Hello.java")], corpus, output)
            line = manifest.read_text(encoding="utf-8").strip()
            fields = line.split("\t")
            self.assertEqual(fields[0], "0")
            self.assertEqual(Path(fields[1]), source.resolve())
            self.assertEqual(Path(fields[2]), output / "0")

        samples = [
            {"wall_time_ms": 10.0, "cpu_time_ms": 5.0, "max_rss_bytes": 100},
            {"wall_time_ms": 30.0, "cpu_time_ms": 7.0, "max_rss_bytes": 300},
            {"wall_time_ms": 20.0, "cpu_time_ms": 6.0, "max_rss_bytes": 200},
        ]
        aggregate = perf.aggregate_samples(samples)
        self.assertEqual(aggregate["wall_time_ms"], 20.0)
        self.assertEqual(aggregate["cpu_time_ms"], 6.0)
        self.assertEqual(aggregate["max_rss_bytes"], 200)

    def test_render_svg_single_multiple_and_empty(self) -> None:
        empty = perf.render_svg([])
        self.assertIn("No performance history yet", empty)
        single = perf.render_svg([history_entry("a", 0.5)])
        self.assertIn("<svg", single)
        self.assertIn("Wall time", single)
        self.assertIn("CPU instructions", single)
        self.assertIn("Allocations", single)
        self.assertIn("I/O bytes", single)
        self.assertIn("0.500x", single)
        self.assertNotIn("<polyline", single)
        multiple = perf.render_svg(
            [history_entry("a", 0.5), history_entry("b", 0.25)]
        )
        self.assertEqual(multiple.count("<polyline"), 16)
        self.assertIn("0.250x", multiple)

    def test_update_history_appends_and_replaces_same_commit(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "history.jsonl"
            first = history_entry("a", 0.5)
            perf.update_history(path, first)
            second = history_entry("b", 0.4)
            entries = perf.update_history(path, second)
            self.assertEqual([entry["commit"] for entry in entries], ["a", "b"])
            replacement = history_entry("b", 0.3)
            entries = perf.update_history(path, replacement)
            self.assertEqual([entry["commit"] for entry in entries], ["a", "b"])
            self.assertEqual(entries[-1]["sprocket"]["wall_time_ms"], 300.0)

    def test_render_markdown(self) -> None:
        entry = history_entry("abcdef0123456789", 0.5)
        report = {
            "generated_at": entry["recorded_at"],
            "commit": entry["commit"],
            "dirty": False,
            "jdk": {"version": entry["jdk_version"]},
            "corpus": {
                "repository": "https://github.com/openjdk/jdk.git",
                "ref": entry["openjdk_ref"],
                "path": "test/langtools/tools/javac",
                "total_files": 24,
            },
            "summary": {
                "files": 24,
                "runs": 5,
                "sprocket": entry["sprocket"],
                "openjdk": entry["openjdk"],
                "ratios": entry["ratios"],
            },
            "files": ["demo/Hello.java"],
        }
        markdown = perf.render_markdown([entry], report)
        self.assertIn("javac-performance.svg", markdown)
        self.assertIn("0.500x", markdown)
        self.assertIn("`demo/Hello.java`", markdown)
        self.assertIn("Callgrind", markdown)
        self.assertIn("JVMTI", markdown)

    def test_measure_compiler_collects_all_metrics(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            corpus = root / "corpus"
            source = corpus / "Hello.java"
            source.parent.mkdir(parents=True)
            source.write_text("class Hello {}\n", encoding="utf-8")

            def outcome() -> dict:
                return {
                    "returncode": 0,
                    "stdout": "OK\t0\n",
                    "stderr": "",
                    "wall_time_ns": 2_000_000,
                    "rusage": {
                        "cpu_time_ns": 1_000_000,
                        "max_rss_bytes": 1024,
                        "disk_read_bytes": 10,
                        "disk_write_bytes": 20,
                        "minor_page_faults": 3,
                        "major_page_faults": 0,
                        "voluntary_context_switches": 4,
                        "involuntary_context_switches": 0,
                    },
                }

            def fake_run_command(command, **kwargs):
                env = kwargs.get("env") or {}
                allocation_out = env.get("SPROCKET_PERF_ALLOC_OUT")
                if allocation_out:
                    Path(allocation_out).write_text(
                        "allocations=7\nallocation_bytes=700\n",
                        encoding="utf-8",
                    )
                return outcome()

            def fake_instrumented(command, **kwargs):
                Path(kwargs["output_path"]).write_text(
                    "allocations=11\nallocation_bytes=1100\n"
                    "read_bytes=300\nwrite_bytes=400\n",
                    encoding="utf-8",
                )
                return outcome(), {
                    "allocations": 11,
                    "allocation_bytes": 1100,
                    "read_bytes": 300,
                    "write_bytes": 400,
                }

            instruction_commands: list[list[str]] = []

            def fake_instructions(command, **kwargs):
                instruction_commands.append(command)
                return 999, outcome()

            with (
                mock.patch.object(perf_runner, "run_command", side_effect=fake_run_command),
                mock.patch.object(
                    perf_runner, "measure_instrumented", side_effect=fake_instrumented
                ),
                mock.patch.object(
                    perf_runner, "measure_instructions", side_effect=fake_instructions
                ),
            ):
                openjdk, openjdk_samples = perf.measure_compiler(
                    "openjdk",
                    [Path("Hello.java")],
                    corpus,
                    root / "work",
                    command_factory=lambda manifest: ["java", str(manifest)],
                    allocation_command_factory=lambda manifest: ["java", str(manifest)],
                    allocation_agent=root / "agent.so",
                    instruction_command_factory=lambda manifest: [
                        "java-instruction",
                        str(manifest),
                    ],
                    shim=root / "shim.so",
                    runs=2,
                    timeout=10,
                    instruction_timeout=10,
                )
                sprocket, sprocket_samples = perf.measure_compiler(
                    "sprocket",
                    [Path("Hello.java")],
                    corpus,
                    root / "work",
                    command_factory=lambda manifest: ["sprocket-javac", str(manifest)],
                    allocation_command_factory=None,
                    allocation_agent=None,
                    shim=root / "shim.so",
                    runs=2,
                    timeout=10,
                    instruction_timeout=10,
                )

            self.assertEqual(len(openjdk_samples), 2)
            self.assertEqual(len(sprocket_samples), 2)
            self.assertEqual(openjdk["wall_time_ms"], 2.0)
            self.assertEqual(openjdk["allocations"], 7)
            self.assertEqual(openjdk["allocation_bytes"], 700)
            self.assertEqual(openjdk["io_bytes"], 700)
            self.assertEqual(openjdk["instructions"], 999)
            self.assertEqual(sprocket["allocations"], 11)
            self.assertEqual(sprocket["allocation_bytes"], 1100)
            self.assertEqual(sprocket["instructions"], 999)
            self.assertEqual(instruction_commands[0][0], "java-instruction")
            self.assertEqual(instruction_commands[1][0], "sprocket-javac")

    def test_benchmark_writes_history_reports_and_graph(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            corpus = root / "corpus"
            source = corpus / "test/langtools/tools/javac/pkg/Hello.java"
            source.parent.mkdir(parents=True)
            source.write_text("class Hello {}\n", encoding="utf-8")
            config_path = root / "config.json"
            config_path.write_text(
                '{"submodule":"vendor/openjdk",'
                '"path":"test/langtools/tools/javac",'
                '"files":["pkg/Hello.java"],"runs":2}',
                encoding="utf-8",
            )
            compiler = root / "sprocket-javac"
            compiler.write_text("", encoding="utf-8")
            java = root / "bin/java"
            java.parent.mkdir(parents=True)
            java.write_text("", encoding="utf-8")
            latest = root / "latest.json"
            history = root / "history.jsonl"
            docs = root / "docs"

            def fake_measure_compiler(kind, *args, **kwargs):
                if kind == "openjdk":
                    metrics = metric_set(1.0)
                else:
                    metrics = metric_set(0.5)
                return metrics, [
                    {
                        "wall_time_ms": metrics["wall_time_ms"],
                        "cpu_time_ms": metrics["cpu_time_ms"],
                        "max_rss_bytes": metrics["max_rss_bytes"],
                    }
                ]

            args = SimpleNamespace(
                config=config_path,
                corpus=corpus,
                compiler=compiler,
                latest=latest,
                history=history,
                docs_dir=docs,
                java=None,
                runs=None,
                commit="deadbeef",
            )
            with (
                mock.patch.object(perf, "git_head", return_value="abc123"),
                mock.patch.object(perf, "submodule_commit", return_value="abc123"),
                mock.patch.object(
                    perf, "submodule_url", return_value="https://example.invalid/jdk.git"
                ),
                mock.patch.object(
                    perf, "repository_state", return_value=("deadbeef", False)
                ),
                mock.patch.object(perf, "find_java", return_value=java),
                mock.patch.object(perf, "find_javac", return_value=java),
                mock.patch.object(perf, "java_version", return_value="openjdk 27"),
                mock.patch.object(
                    perf, "compile_java_helper", return_value=root / "helper"
                ),
                mock.patch.object(perf, "build_shim", return_value=root / "shim.so"),
                mock.patch.object(
                    perf, "build_alloc_agent", return_value=root / "agent.so"
                ),
                mock.patch.object(
                    perf, "measure_compiler", side_effect=fake_measure_compiler
                ) as measure_mock,
                contextlib.redirect_stdout(io.StringIO()),
            ):
                perf.benchmark(args)

            self.assertEqual(measure_mock.call_count, 2)
            self.assertTrue(latest.is_file())
            self.assertTrue((docs / "javac-performance.svg").is_file())
            self.assertTrue((docs / "javac-performance.md").is_file())
            entries = perf.load_history(history)
            self.assertEqual(len(entries), 1)
            self.assertEqual(entries[0]["files"], 1)
            self.assertEqual(entries[0]["ratios"]["wall_time_ms"], 0.5)


if __name__ == "__main__":
    unittest.main()
