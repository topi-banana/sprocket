from __future__ import annotations

import os
import shutil
import statistics
from pathlib import Path
from typing import Any, Callable

from javac_compat_lib.common import JAVA_HELPER, run_checked

from .common import TIMING_KEYS
from .metrics import (
    check_outcome,
    measure_instructions,
    measure_instrumented,
    parse_allocation_stats,
    parse_batch_results,
    run_command,
)


def find_javac(java: Path) -> Path:
    suffix = ".exe" if os.name == "nt" else ""
    candidate = java.with_name(f"javac{suffix}")
    if candidate.is_file():
        return candidate
    java_home = os.environ.get("JAVA_HOME")
    if java_home:
        candidate = Path(java_home) / "bin" / f"javac{suffix}"
        if candidate.is_file():
            return candidate
    found = shutil.which("javac")
    if found:
        return Path(found)
    raise SystemExit("javac not found; set JAVA_HOME or pass --java pointing at a JDK")


def compile_java_helper(javac: Path, directory: Path) -> Path:
    classes = directory / "classes"
    classes.mkdir(parents=True, exist_ok=True)
    run_checked([str(javac), "-d", str(classes), str(JAVA_HELPER)])
    return classes


def prepare_manifest(
    manifest: Path,
    files: list[Path],
    corpus_root: Path,
    output_root: Path,
) -> None:
    manifest.parent.mkdir(parents=True, exist_ok=True)
    output_root.mkdir(parents=True, exist_ok=True)
    with manifest.open("w", encoding="utf-8", newline="\n") as handle:
        for index, relative in enumerate(files):
            handle.write(
                f"{index}\t{(corpus_root / relative).resolve()}\t{output_root / str(index)}\n"
            )


def directory_size(directory: Path) -> int:
    if not directory.is_dir():
        return 0
    return sum(
        path.stat().st_size for path in directory.rglob("*") if path.is_file()
    )


def aggregate_samples(samples: list[dict[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key in TIMING_KEYS:
        values = [sample[key] for sample in samples if key in sample]
        if not values:
            continue
        median = statistics.median(values)
        if isinstance(values[0], int):
            result[key] = int(round(median))
        else:
            result[key] = round(float(median), 3)
    return result


def measure_compiler(
    kind: str,
    files: list[Path],
    corpus_root: Path,
    work_root: Path,
    *,
    command_factory: Callable[[Path], list[str]],
    allocation_command_factory: Callable[[Path], list[str]] | None,
    allocation_agent: Path | None,
    instruction_command_factory: Callable[[Path], list[str]] | None = None,
    shim: Path,
    runs: int,
    timeout: int,
    instruction_timeout: int,
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    compiler_root = work_root / kind
    compiler_root.mkdir(parents=True, exist_ok=True)

    def prepare_run(label: str) -> tuple[Path, Path, Path]:
        run_directory = compiler_root / label
        run_directory.mkdir(parents=True, exist_ok=True)
        manifest = run_directory / "manifest.tsv"
        output_root = run_directory / "out"
        prepare_manifest(manifest, files, corpus_root, output_root)
        return run_directory, manifest, output_root

    def run_clean(
        label: str, factory: Callable[[Path], list[str]]
    ) -> tuple[dict[str, Any], Path]:
        run_directory, manifest, output_root = prepare_run(label)
        command = factory(manifest)
        outcome = run_command(
            command, cwd=run_directory, timeout=timeout
        )
        check_outcome(outcome, f"{kind} compiler run ({label})")
        parse_batch_results(outcome["stdout"], len(files))
        return outcome, output_root

    run_clean("warmup", command_factory)

    samples: list[dict[str, Any]] = []
    output_root: Path | None = None
    for index in range(runs):
        outcome, output_root = run_clean(f"timing-{index}", command_factory)
        rusage = outcome["rusage"]
        sample = {
            "wall_time_ms": round(outcome["wall_time_ns"] / 1_000_000, 3),
            "cpu_time_ms": round(rusage["cpu_time_ns"] / 1_000_000, 3),
            "max_rss_bytes": rusage["max_rss_bytes"],
            "disk_read_bytes": rusage["disk_read_bytes"],
            "disk_write_bytes": rusage["disk_write_bytes"],
            "minor_page_faults": rusage["minor_page_faults"],
            "major_page_faults": rusage["major_page_faults"],
            "voluntary_context_switches": rusage["voluntary_context_switches"],
            "involuntary_context_switches": rusage["involuntary_context_switches"],
        }
        samples.append(sample)

    metrics = aggregate_samples(samples)
    if output_root is not None:
        metrics["output_bytes"] = directory_size(output_root)

    run_directory, manifest, _ = prepare_run("shim")
    shim_out = run_directory / "shim.txt"
    command = command_factory(manifest)
    outcome, shim_stats = measure_instrumented(
        command,
        cwd=run_directory,
        output_path=shim_out,
        shim=shim,
        timeout=timeout,
    )
    parse_batch_results(outcome["stdout"], len(files))
    metrics["io_read_bytes"] = shim_stats["read_bytes"]
    metrics["io_write_bytes"] = shim_stats["write_bytes"]
    metrics["io_bytes"] = shim_stats["read_bytes"] + shim_stats["write_bytes"]
    metrics["native_allocations"] = shim_stats["allocations"]
    metrics["native_allocation_bytes"] = shim_stats["allocation_bytes"]
    if kind == "sprocket":
        metrics["allocations"] = shim_stats["allocations"]
        metrics["allocation_bytes"] = shim_stats["allocation_bytes"]
    elif kind == "openjdk":
        if allocation_command_factory is None or allocation_agent is None:
            raise SystemExit("allocation agent is required for OpenJDK javac measurements")
        run_directory, manifest, _ = prepare_run("allocations")
        allocation_out = run_directory / "allocations.txt"
        env = os.environ.copy()
        env["SPROCKET_PERF_ALLOC_OUT"] = str(allocation_out)
        command = allocation_command_factory(manifest)
        outcome = run_command(
            command, cwd=run_directory, env=env, timeout=timeout
        )
        check_outcome(outcome, "openjdk javac allocation measurement")
        parse_batch_results(outcome["stdout"], len(files))
        if not allocation_out.is_file():
            raise SystemExit(
                f"allocation agent did not write stats to {allocation_out}"
            )
        allocation_stats = parse_allocation_stats(
            allocation_out.read_text(encoding="utf-8")
        )
        metrics["allocations"] = allocation_stats["allocations"]
        metrics["allocation_bytes"] = allocation_stats["allocation_bytes"]
    else:
        raise SystemExit(f"unknown compiler kind: {kind}")

    run_directory, manifest, _ = prepare_run("instructions")
    instruction_factory = instruction_command_factory or command_factory
    command = instruction_factory(manifest)
    instructions, outcome = measure_instructions(
        command,
        cwd=run_directory,
        output_path=run_directory / "callgrind.out",
        timeout=instruction_timeout,
    )
    parse_batch_results(outcome["stdout"], len(files))
    metrics["instructions"] = instructions
    return metrics, samples
