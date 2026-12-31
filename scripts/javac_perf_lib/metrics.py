from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

from javac_compat_lib.common import run_checked

LIBRARY_DIRECTORY = Path(__file__).resolve().parent


def find_executable(name: str) -> str | None:
    return shutil.which(name)


def run_command(
    command: list[str],
    *,
    cwd: Path | None = None,
    env: dict[str, str] | None = None,
    timeout: int | None = None,
) -> dict[str, Any]:
    """Run a command and capture output, wall time, and child rusage."""
    with tempfile.TemporaryFile() as stdout_file, tempfile.TemporaryFile() as stderr_file:
        started = time.perf_counter_ns()
        process = subprocess.Popen(
            command,
            cwd=cwd,
            env=env,
            stdout=stdout_file,
            stderr=stderr_file,
        )
        deadline = None if timeout is None else time.monotonic() + timeout
        status = None
        usage = None
        while True:
            try:
                pid, status, usage = os.wait4(process.pid, os.WNOHANG)
            except ChildProcessError:
                pid = process.pid
                status = None
                usage = None
                break
            if pid == process.pid:
                break
            if deadline is not None and time.monotonic() >= deadline:
                process.kill()
                _, status, usage = os.wait4(process.pid, 0)
                process.returncode = -9
                raise SystemExit(
                    f"command timed out after {timeout}s: {' '.join(command)}"
                )
            time.sleep(0.001)
        finished = time.perf_counter_ns()
        if status is None or usage is None:
            raise SystemExit(f"failed to collect process status for {command[0]}")
        returncode = os.waitstatus_to_exitcode(status)
        process.returncode = returncode
        stdout_file.seek(0)
        stderr_file.seek(0)
        stdout = stdout_file.read().decode("utf-8", errors="replace")
        stderr = stderr_file.read().decode("utf-8", errors="replace")
    return {
        "returncode": returncode,
        "stdout": stdout,
        "stderr": stderr,
        "wall_time_ns": finished - started,
        "rusage": {
            "cpu_time_ns": int((usage.ru_utime + usage.ru_stime) * 1_000_000_000),
            "max_rss_bytes": int(
                usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
            ),
            "disk_read_bytes": int(getattr(usage, "ru_inblock", 0) * 512),
            "disk_write_bytes": int(getattr(usage, "ru_oublock", 0) * 512),
            "minor_page_faults": int(getattr(usage, "ru_minflt", 0)),
            "major_page_faults": int(getattr(usage, "ru_majflt", 0)),
            "voluntary_context_switches": int(getattr(usage, "ru_nvcsw", 0)),
            "involuntary_context_switches": int(getattr(usage, "ru_nivcsw", 0)),
        },
    }


def check_outcome(outcome: dict[str, Any], label: str) -> None:
    if outcome["returncode"] == 0:
        return
    details = outcome["stderr"].strip() or outcome["stdout"].strip()
    if not details:
        details = f"exit status {outcome['returncode']}"
    raise SystemExit(f"{label} failed:\n{details}")


def parse_batch_results(stdout: str, expected_count: int) -> None:
    results: dict[int, bool] = {}
    for line in stdout.splitlines():
        if not line:
            continue
        status, separator, raw_index = line.partition("\t")
        if (
            not separator
            or status not in ("OK", "FAIL")
            or not raw_index.isdigit()
        ):
            raise SystemExit(f"unexpected compiler batch output line: {line!r}")
        index = int(raw_index)
        if index in results or index < 0 or index >= expected_count:
            raise SystemExit(f"invalid compiler batch result index: {line!r}")
        results[index] = status == "OK"
    if len(results) != expected_count:
        raise SystemExit(
            f"compiler batch returned {len(results)} results for {expected_count} files"
        )
    failed = sorted(index for index, ok in results.items() if not ok)
    if failed:
        raise SystemExit(
            f"compiler failed on {len(failed)} benchmark file(s), first indexes: {failed[:5]}"
        )


def find_c_compiler() -> str:
    candidates = [os.environ.get("CC"), "cc", "gcc", "clang"]
    for candidate in candidates:
        if not candidate:
            continue
        found = shutil.which(candidate)
        if found:
            return found
    raise SystemExit("C compiler not found; install a C toolchain to build measurement helpers")


def build_shim(work_directory: Path) -> Path:
    compiler = find_c_compiler()
    source = LIBRARY_DIRECTORY / "measure_shim.c"
    output = work_directory / "measure_shim.so"
    work_directory.mkdir(parents=True, exist_ok=True)
    if sys.platform == "darwin":
        command = [
            compiler,
            "-O2",
            "-dynamiclib",
            "-o",
            str(output),
            str(source),
        ]
    else:
        command = [
            compiler,
            "-O2",
            "-shared",
            "-fPIC",
            "-o",
            str(output),
            str(source),
        ]
    run_checked(command)
    return output


def find_jdk_root(java: Path) -> Path | None:
    candidates: list[Path] = []
    java_home = os.environ.get("JAVA_HOME")
    if java_home:
        candidates.append(Path(java_home))
    try:
        resolved = java.resolve()
        candidates.append(resolved.parent.parent)
    except OSError:
        pass
    candidates.append(java.parent.parent)
    for candidate in candidates:
        include = candidate / "include"
        if (include / "jni.h").is_file() and (include / "jvmti.h").is_file():
            return candidate
    return None


def build_alloc_agent(work_directory: Path, java: Path) -> Path:
    jdk_root = find_jdk_root(java)
    if jdk_root is None:
        raise SystemExit(
            "JDK headers (include/jni.h and include/jvmti.h) not found; "
            "set JAVA_HOME to a full JDK to build the allocation agent"
        )
    compiler = find_c_compiler()
    source = LIBRARY_DIRECTORY / "alloc_agent.c"
    extension = ".dylib" if sys.platform == "darwin" else ".so"
    output = work_directory / f"libsprocket_alloc{extension}"
    platform_include = "darwin" if sys.platform == "darwin" else "linux"
    include = jdk_root / "include"
    work_directory.mkdir(parents=True, exist_ok=True)
    command = [
        compiler,
        "-O2",
        "-shared",
        "-fPIC",
        f"-I{include}",
        f"-I{include / platform_include}",
        "-o",
        str(output),
        str(source),
    ]
    if sys.platform == "darwin":
        command.insert(2, "-dynamiclib")
        command.remove("-shared")
    run_checked(command)
    return output


def parse_measurement_stats(
    text: str, required: tuple[str, ...], label: str
) -> dict[str, int]:
    values: dict[str, int] = {}
    for line in text.splitlines():
        if not line.strip():
            continue
        key, separator, raw_value = line.partition("=")
        if not separator or not key or not raw_value.lstrip("-").isdigit():
            raise SystemExit(f"unexpected {label} output line: {line!r}")
        values[key] = int(raw_value)
    for key in required:
        if key not in values:
            raise SystemExit(f"{label} output is missing `{key}`")
    return values


def parse_shim_stats(text: str) -> dict[str, int]:
    return parse_measurement_stats(
        text,
        ("allocations", "allocation_bytes", "read_bytes", "write_bytes"),
        "measurement shim",
    )


def parse_allocation_stats(text: str) -> dict[str, int]:
    return parse_measurement_stats(
        text,
        ("allocations", "allocation_bytes"),
        "allocation agent",
    )


def measure_instrumented(
    command: list[str],
    *,
    cwd: Path | None,
    output_path: Path,
    shim: Path,
    timeout: int | None,
) -> tuple[dict[str, Any], dict[str, int]]:
    output_path.parent.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    previous = env.get("LD_PRELOAD")
    env["LD_PRELOAD"] = str(shim) if not previous else f"{shim}:{previous}"
    env["SPROCKET_PERF_SHIM_OUT"] = str(output_path)
    outcome = run_command(command, cwd=cwd, env=env, timeout=timeout)
    check_outcome(outcome, "instrumented compiler run")
    if not output_path.is_file():
        raise SystemExit(f"measurement shim did not write stats to {output_path}")
    return outcome, parse_shim_stats(output_path.read_text(encoding="utf-8"))


def parse_callgrind_ir(text: str) -> int:
    events: list[str] | None = None
    summaries: list[int] = []
    totals: int | None = None
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if line.startswith("events:"):
            events = line.split(":", 1)[1].split()
        elif line.startswith("summary:"):
            values = line.split(":", 1)[1].split()
            if events and "Ir" in events and len(values) >= len(events):
                try:
                    summaries.append(int(values[events.index("Ir")]))
                except ValueError:
                    pass
        elif line.startswith("totals:"):
            values = line.split(":", 1)[1].split()
            if events and "Ir" in events and len(values) >= len(events):
                try:
                    totals = int(values[events.index("Ir")])
                except ValueError:
                    pass
    if summaries:
        return sum(summaries)
    if totals is not None:
        return totals
    raise SystemExit("could not find Ir event in callgrind output")


def parse_perf_stat_instructions(text: str) -> int:
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        tokens = stripped.split()
        if (
            len(tokens) >= 2
            and tokens[0].replace(",", "").isdigit()
            and tokens[1].split(":", 1)[0] == "instructions"
        ):
            return int(tokens[0].replace(",", ""))
        if "," in stripped:
            fields = [field.strip() for field in stripped.split(",")]
            if len(fields) >= 3:
                event = fields[2].split(":", 1)[0]
                if event == "instructions":
                    raw_value = fields[0].replace(",", "")
                    if raw_value.isdigit():
                        return int(raw_value)
                    raise SystemExit(f"perf did not count instructions: {stripped}")
        if "instructions" in stripped:
            raise SystemExit(f"perf did not count instructions: {stripped}")
    raise SystemExit(f"could not find instructions count in perf output:\n{text.strip()}")


def measure_instructions(
    command: list[str],
    *,
    cwd: Path,
    output_path: Path,
    timeout: int | None,
) -> tuple[int, dict[str, Any]]:
    valgrind = find_executable("valgrind")
    if valgrind:
        output_path.parent.mkdir(parents=True, exist_ok=True)
        outcome = run_command(
            [
                valgrind,
                "--tool=callgrind",
                "--quiet",
                f"--callgrind-out-file={output_path}",
                "--cache-sim=no",
                "--branch-sim=no",
                "--",
                *command,
            ],
            cwd=cwd,
            timeout=timeout,
        )
        check_outcome(outcome, "valgrind callgrind compiler run")
        if not output_path.is_file():
            raise SystemExit(f"callgrind did not write output to {output_path}")
        instructions = parse_callgrind_ir(
            output_path.read_text(encoding="utf-8", errors="replace")
        )
        return instructions, outcome

    perf = find_executable("perf")
    if perf:
        outcome = run_command(
            [perf, "stat", "-x", ",", "-e", "instructions", "--", *command],
            cwd=cwd,
            timeout=timeout,
        )
        check_outcome(outcome, "perf stat compiler run")
        return parse_perf_stat_instructions(outcome["stderr"]), outcome
    raise SystemExit(
        "neither valgrind nor perf is available; install valgrind to measure CPU instructions"
    )
