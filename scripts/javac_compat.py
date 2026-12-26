#!/usr/bin/env python3
"""Measure sprocket-javac compatibility against the OpenJDK javac test corpus.

The OpenJDK checkout is pinned by the `vendor/openjdk` git submodule. The
benchmark scans every `.java` file under the configured
`test/langtools/tools/javac` directory, compiles each file in isolation with
OpenJDK javac, and repeats the compilation with the built-in sprocket-javac.
Only files that OpenJDK javac compiles standalone form the compatibility
denominator. A file is compatible when sprocket-javac succeeds and produces
the exact same set of class files with byte-for-byte identical contents.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import os
import sys
import tempfile
from pathlib import Path

from javac_compat_lib.common import (
    JAVA_HELPER,
    SCHEMA_VERSION,
    class_files,
    compare_class_files,
    load_config,
    load_history,
    percentage,
    rate,
    run_checked,
    update_history,
    utc_now,
    write_json,
)
from javac_compat_lib.compiler import compile_builtin, compile_native
from javac_compat_lib.environment import (
    fetch_corpus,
    find_java,
    git_head,
    java_version,
    repository_state,
    submodule_commit,
    submodule_url,
)
from javac_compat_lib.report import render_command, render_reports
from javac_compat_lib.report_markdown import render_markdown
from javac_compat_lib.report_svg import nice_axis_max, render_svg


__all__ = [
    "JAVA_HELPER",
    "SCHEMA_VERSION",
    "benchmark",
    "class_files",
    "compare_class_files",
    "compile_builtin",
    "compile_native",
    "fetch_corpus",
    "find_java",
    "git_head",
    "java_version",
    "load_config",
    "load_history",
    "main",
    "nice_axis_max",
    "parse_args",
    "percentage",
    "rate",
    "render_command",
    "render_markdown",
    "render_reports",
    "render_svg",
    "repository_state",
    "run_checked",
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
    files = sorted(path.relative_to(corpus_root) for path in corpus_root.rglob("*.java"))
    if not files:
        raise SystemExit(f"no .java files found under {corpus_root}")

    compiler = args.compiler.resolve()
    if not compiler.is_file():
        raise SystemExit(f"compiler binary not found: {compiler}")
    java = find_java(args.java)
    version = java_version(java)
    commit, dirty = repository_state()
    if args.commit is not None:
        commit, dirty = args.commit, False
    workers = args.workers if args.workers > 0 else max(1, os.cpu_count() or 1)

    print(f"Measuring {len(files)} Java files against {config['path']} ({actual_ref})", flush=True)
    with tempfile.TemporaryDirectory(prefix="sprocket-javac-compat-") as temporary:
        work_directory = Path(temporary)
        native_root = work_directory / "openjdk"
        native_root.mkdir()
        print(f"Compiling with OpenJDK javac ({version})...", flush=True)
        reference_ok = compile_native(java, corpus_root, files, native_root, work_directory)
        reference_indexes = [index for index, ok in enumerate(reference_ok) if ok]
        print(
            f"OpenJDK javac compiled {len(reference_indexes)}/{len(files)} files; "
            f"compiling with sprocket-javac using {workers} worker(s)...",
            flush=True,
        )

        builtin_root = work_directory / "sprocket"
        builtin_root.mkdir()

        def run_builtin(index: int) -> tuple[int, bool, str, str, dict[str, bytes]]:
            relative = files[index]
            ok, outcome, message, classes = compile_builtin(
                compiler,
                relative.as_posix(),
                corpus_root,
                builtin_root / str(index),
            )
            return index, ok, outcome, message, classes

        with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as executor:
            builtin_results = list(executor.map(run_builtin, reference_indexes))

        outcomes = {
            "compatible": 0,
            "class_set_mismatch": 0,
            "class_bytes_mismatch": 0,
            "compile_failed": 0,
            "compiler_crash": 0,
            "compiler_timeout": 0,
        }
        compatible_files: list[str] = []
        failure_samples: list[dict[str, Any]] = []
        builtin_compiled = 0

        for index, ok, outcome, message, actual_classes in builtin_results:
            relative = files[index].as_posix()
            if not ok:
                outcomes[outcome] += 1
                if len(failure_samples) < 25:
                    failure_samples.append(
                        {"file": relative, "outcome": outcome, "message": message}
                    )
                continue
            builtin_compiled += 1
            reference_classes = class_files(native_root / str(index))
            detail_outcome, detail = compare_class_files(reference_classes, actual_classes)
            outcomes[detail_outcome] += 1
            if detail_outcome == "compatible":
                compatible_files.append(relative)
            elif len(failure_samples) < 25:
                failure_samples.append({"file": relative, "outcome": detail_outcome, **detail})

    compatible = outcomes["compatible"]
    reference_compiled = len(reference_indexes)
    summary = {
        "total_files": len(files),
        "reference_compiled": reference_compiled,
        "builtin_compiled": builtin_compiled,
        "compatible": compatible,
        "compile_rate": rate(builtin_compiled, reference_compiled),
        "compatibility_rate": rate(compatible, reference_compiled),
        "outcomes": outcomes,
    }
    recorded_at = utc_now()
    entry = {
        "schema_version": SCHEMA_VERSION,
        "recorded_at": recorded_at,
        "commit": commit,
        "dirty": dirty,
        "openjdk_ref": actual_ref,
        "jdk_version": version,
        **summary,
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
            "total_files": len(files),
        },
        "options": {
            "openjdk_javac": ["-proc:none", "-d", "<out>"],
            "sprocket_javac": ["-d", "<out>"],
        },
        "summary": summary,
        "compatible_files": sorted(compatible_files),
        "failure_samples": failure_samples,
    }

    write_json(args.latest, report)
    update_history(args.history, entry)
    render_reports(args.history, args.latest, args.docs_dir)

    print(
        f"Compatibility: {percentage(summary['compatibility_rate'])} "
        f"({compatible}/{reference_compiled}); compile success: "
        f"{percentage(summary['compile_rate'])} ({builtin_compiled}/{reference_compiled})"
    )
    print(f"Wrote {args.latest}, {args.history}, and reports under {args.docs_dir}")



def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)

    fetch = subparsers.add_parser(
        "fetch", help="sparse-checkout the pinned OpenJDK git submodule"
    )
    fetch.add_argument("--config", type=Path, default=Path("compat/config.json"))

    measure = subparsers.add_parser("benchmark", help="measure compiler compatibility")
    measure.add_argument("--config", type=Path, default=Path("compat/config.json"))
    measure.add_argument("--corpus", type=Path)
    measure.add_argument("--compiler", type=Path, required=True)
    measure.add_argument("--latest", type=Path, default=Path("compat/latest.json"))
    measure.add_argument("--history", type=Path, default=Path("compat/history.jsonl"))
    measure.add_argument("--docs-dir", type=Path, default=Path("docs"))
    measure.add_argument("--java", type=Path)
    measure.add_argument("--workers", type=int, default=0)
    measure.add_argument("--commit")
    measure.set_defaults(handler=benchmark)

    render = subparsers.add_parser(
        "render", help="render the compatibility graph and report from saved history"
    )
    render.add_argument("--history", type=Path, default=Path("compat/history.jsonl"))
    render.add_argument("--latest", type=Path, default=Path("compat/latest.json"))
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
