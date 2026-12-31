#!/usr/bin/env python3
"""Measure sprocket-javac performance relative to OpenJDK javac.

The benchmark compiles a fixed set of Java files from the pinned OpenJDK
`vendor/openjdk` corpus with both compilers and records wall time, CPU time,
peak RSS, CPU instructions, allocations, allocated bytes, I/O bytes, and page
faults. Results are appended to a history file and rendered as an SVG graph
and Markdown report, mirroring the compatibility benchmark.
"""

from __future__ import annotations

import argparse
import sys
import tempfile
from pathlib import Path

from javac_compat_lib.common import (
    load_history,
    percentage,
    rate,
    update_history,
    utc_now,
    write_json,
)
from javac_compat_lib.environment import (
    fetch_corpus,
    find_java,
    git_head,
    java_version,
    repository_state,
    submodule_commit,
    submodule_url,
)

from javac_perf_lib.common import (
    SCHEMA_VERSION,
    compute_ratios,
    load_config,
)
from javac_perf_lib.metrics import (
    build_alloc_agent,
    build_shim,
    measure_instructions,
    measure_instrumented,
    parse_allocation_stats,
    parse_batch_results,
    parse_callgrind_ir,
    parse_perf_stat_instructions,
    parse_shim_stats,
    run_command,
)
from javac_perf_lib.report import render_command, render_reports
from javac_perf_lib.report_markdown import format_ratio, render_markdown
from javac_perf_lib.report_svg import format_metric_value, nice_axis_max, render_svg
from javac_perf_lib.runner import (
    aggregate_samples,
    compile_java_helper,
    directory_size,
    find_javac,
    measure_compiler,
    prepare_manifest,
)


__all__ = [
    "SCHEMA_VERSION",
    "aggregate_samples",
    "benchmark",
    "build_alloc_agent",
    "build_shim",
    "compile_java_helper",
    "compute_ratios",
    "directory_size",
    "fetch_corpus",
    "find_java",
    "find_javac",
    "format_metric_value",
    "format_ratio",
    "git_head",
    "java_version",
    "load_config",
    "load_history",
    "main",
    "measure_compiler",
    "measure_instructions",
    "measure_instrumented",
    "nice_axis_max",
    "parse_allocation_stats",
    "parse_args",
    "parse_batch_results",
    "parse_callgrind_ir",
    "parse_perf_stat_instructions",
    "parse_shim_stats",
    "percentage",
    "prepare_manifest",
    "rate",
    "render_command",
    "render_markdown",
    "render_reports",
    "render_svg",
    "repository_state",
    "run_command",
    "submodule_commit",
    "submodule_url",
    "update_history",
    "utc_now",
    "write_json",
]


def benchmark(args: argparse.Namespace) -> None:
    config = load_config(args.config)
    submodule = config["submodule"].strip("/")
    expected_ref = submodule_commit(submodule)
    repository_url = submodule_url(submodule)
    corpus = (args.corpus if args.corpus is not None else Path(submodule)).resolve()
    actual_ref = git_head(corpus)
    if actual_ref != expected_ref:
        raise SystemExit(
            f"OpenJDK corpus at {corpus} is {actual_ref or 'not a git checkout'}; "
            f"expected pinned submodule commit {expected_ref}. Run the `fetch` command first."
        )
    corpus_root = corpus / config["path"].strip("/")
    if not corpus_root.is_dir():
        raise SystemExit(f"corpus directory not found: {corpus_root}")

    relative_files = [Path(item) for item in config["files"]]
    for relative in relative_files:
        if relative.is_absolute() or ".." in relative.parts:
            raise SystemExit(f"{args.config}: benchmark file must be a relative path: {relative}")
        if not (corpus_root / relative).is_file():
            raise SystemExit(f"benchmark source not found in corpus: {relative}")

    compiler = args.compiler.resolve()
    if not compiler.is_file():
        raise SystemExit(f"compiler binary not found: {compiler}")
    java = find_java(args.java)
    javac = find_javac(java)
    version = java_version(java)
    commit, dirty = repository_state()
    if args.commit is not None:
        commit, dirty = args.commit, False
    runs_override = getattr(args, "runs", None)
    runs = runs_override if runs_override is not None else int(config.get("runs", 5))
    if runs < 1:
        raise SystemExit("--runs must be a positive integer")
    timeout = int(config.get("timeout_seconds", 300))
    instruction_timeout = int(config.get("instruction_timeout_seconds", 1800))

    print(
        f"Benchmarking {len(relative_files)} Java files against {config['path']} "
        f"({actual_ref}) using {runs} timed run(s) per compiler",
        flush=True,
    )
    with tempfile.TemporaryDirectory(prefix="sprocket-javac-perf-") as temporary:
        work_directory = Path(temporary)
        helper_classes = compile_java_helper(javac, work_directory / "helper")
        shim = build_shim(work_directory / "helpers")
        allocation_agent = build_alloc_agent(work_directory / "helpers", java)

        def openjdk_command(manifest: Path) -> list[str]:
            return [
                str(java),
                "-XX:+UseSerialGC",
                "-cp",
                str(helper_classes),
                "JavacBatch",
                str(manifest),
            ]

        def openjdk_allocation_command(manifest: Path) -> list[str]:
            return [
                str(java),
                "-XX:+UseSerialGC",
                "-XX:-UseTLAB",
                f"-agentpath:{allocation_agent}",
                "-cp",
                str(helper_classes),
                "JavacBatch",
                str(manifest),
            ]

        def openjdk_instruction_command(manifest: Path) -> list[str]:
            return [
                str(java),
                "-XX:+UseSerialGC",
                "-XX:TieredStopAtLevel=1",
                "-cp",
                str(helper_classes),
                "JavacBatch",
                str(manifest),
            ]

        def sprocket_command(manifest: Path) -> list[str]:
            return [str(compiler), "--batch", str(manifest)]

        print(f"Measuring OpenJDK javac ({version})...", flush=True)
        openjdk_metrics, openjdk_samples = measure_compiler(
            "openjdk",
            relative_files,
            corpus_root,
            work_directory,
            command_factory=openjdk_command,
            allocation_command_factory=openjdk_allocation_command,
            allocation_agent=allocation_agent,
            instruction_command_factory=openjdk_instruction_command,
            shim=shim,
            runs=runs,
            timeout=timeout,
            instruction_timeout=instruction_timeout,
        )
        print("Measuring sprocket-javac...", flush=True)
        sprocket_metrics, sprocket_samples = measure_compiler(
            "sprocket",
            relative_files,
            corpus_root,
            work_directory,
            command_factory=sprocket_command,
            allocation_command_factory=None,
            allocation_agent=None,
            shim=shim,
            runs=runs,
            timeout=timeout,
            instruction_timeout=instruction_timeout,
        )

    ratios = compute_ratios(sprocket_metrics, openjdk_metrics)
    summary = {
        "files": len(relative_files),
        "runs": runs,
        "sprocket": sprocket_metrics,
        "openjdk": openjdk_metrics,
        "ratios": ratios,
    }
    recorded_at = utc_now()
    entry = {
        "schema_version": SCHEMA_VERSION,
        "recorded_at": recorded_at,
        "commit": commit,
        "dirty": dirty,
        "openjdk_ref": actual_ref,
        "jdk_version": version,
        "files": len(relative_files),
        "runs": runs,
        "sprocket": sprocket_metrics,
        "openjdk": openjdk_metrics,
        "ratios": ratios,
    }
    report = {
        "schema_version": SCHEMA_VERSION,
        "generated_at": recorded_at,
        "commit": commit,
        "dirty": dirty,
        "jdk": {"version": version},
        "corpus": {
            "repository": repository_url,
            "submodule": submodule,
            "ref": actual_ref,
            "path": config["path"],
            "total_files": len(relative_files),
        },
        "options": {
            "openjdk_javac": [
                "-XX:+UseSerialGC",
                "-proc:none",
                "-d",
                "<out>",
            ],
            "sprocket_javac": ["-d", "<out>"],
            "runs": runs,
            "instructions": (
                "valgrind callgrind Ir (perf stat fallback); "
                "OpenJDK javac uses -XX:TieredStopAtLevel=1"
            ),
            "allocations_openjdk": "JVMTI VMObjectAlloc with -XX:-UseTLAB",
            "allocations_sprocket": "LD_PRELOAD libc allocator shim",
            "io": "LD_PRELOAD libc read/write shim",
        },
        "summary": summary,
        "files": [relative.as_posix() for relative in relative_files],
        "samples": {
            "openjdk": openjdk_samples,
            "sprocket": sprocket_samples,
        },
    }

    write_json(args.latest, report)
    update_history(args.history, entry)
    render_reports(args.history, args.latest, args.docs_dir)

    print(
        "sprocket / OpenJDK ratios: "
        f"wall {format_ratio(ratios.get('wall_time_ms'))}, "
        f"instructions {format_ratio(ratios.get('instructions'))}, "
        f"allocations {format_ratio(ratios.get('allocations'))}, "
        f"I/O {format_ratio(ratios.get('io_bytes'))}"
    )
    print(f"Wrote {args.latest}, {args.history}, and reports under {args.docs_dir}")


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    fetch = subparsers.add_parser(
        "fetch", help="sparse-checkout the pinned OpenJDK git submodule"
    )
    fetch.add_argument("--config", type=Path, default=Path("perf/config.json"))

    measure = subparsers.add_parser("benchmark", help="measure compiler performance")
    measure.add_argument("--config", type=Path, default=Path("perf/config.json"))
    measure.add_argument("--corpus", type=Path)
    measure.add_argument("--compiler", type=Path, required=True)
    measure.add_argument("--latest", type=Path, default=Path("perf/latest.json"))
    measure.add_argument("--history", type=Path, default=Path("perf/history.jsonl"))
    measure.add_argument("--docs-dir", type=Path, default=Path("docs"))
    measure.add_argument("--java", type=Path)
    measure.add_argument("--runs", type=int)
    measure.add_argument("--commit")
    measure.set_defaults(handler=benchmark)

    render = subparsers.add_parser(
        "render", help="render the performance graph and report from saved history"
    )
    render.add_argument("--history", type=Path, default=Path("perf/history.jsonl"))
    render.add_argument("--latest", type=Path, default=Path("perf/latest.json"))
    render.add_argument("--docs-dir", type=Path, default=Path("docs"))
    render.set_defaults(handler=render_command)

    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.command == "fetch":
        fetch_corpus(load_config(args.config))
        return 0
    args.handler(args)
    return 0


if __name__ == "__main__":
    sys.exit(main())
