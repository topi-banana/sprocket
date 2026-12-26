from __future__ import annotations

import subprocess
from pathlib import Path

from .common import JAVA_HELPER, class_files


def compile_native(
    java: Path,
    corpus_root: Path,
    files: list[Path],
    output_root: Path,
    work_directory: Path,
) -> list[bool]:
    manifest = work_directory / "javac-batch.tsv"
    with manifest.open("w", encoding="utf-8", newline="\n") as handle:
        for index, relative in enumerate(files):
            handle.write(
                f"{index}\t{(corpus_root / relative).resolve()}\t{output_root / str(index)}\n"
            )
    process = subprocess.run(
        [str(java), str(JAVA_HELPER), str(manifest)],
        cwd=work_directory,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=1800,
        check=False,
    )
    if process.returncode != 0:
        raise SystemExit(
            f"OpenJDK javac batch failed ({process.returncode}):\n"
            f"{process.stderr.strip() or process.stdout.strip()}"
        )
    results: dict[int, bool] = {}
    for line in process.stdout.splitlines():
        if not line:
            continue
        status, _, raw_index = line.partition("\t")
        if status not in ("OK", "FAIL") or not raw_index.isdigit():
            raise SystemExit(f"unexpected javac batch output line: {line!r}")
        results[int(raw_index)] = status == "OK"
    if len(results) != len(files):
        raise SystemExit(
            f"OpenJDK javac batch returned {len(results)} results for {len(files)} files"
        )
    return [results[index] for index in range(len(files))]



def compile_builtin(
    compiler: Path,
    source: str,
    working_directory: Path,
    output_directory: Path,
    timeout: int = 20,
) -> tuple[bool, str, str, dict[str, bytes]]:
    output_directory.mkdir(parents=True, exist_ok=True)
    try:
        process = subprocess.run(
            [str(compiler), "-d", str(output_directory), source],
            cwd=working_directory,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return False, "compiler_timeout", f"timed out after {timeout}s", {}
    except OSError as error:
        return False, "compiler_crash", f"failed to launch compiler: {error}", {}

    stderr = process.stderr.strip()
    if process.returncode != 0:
        is_crash = process.returncode == 101 or "panicked at" in stderr
        outcome = "compiler_crash" if is_crash else "compile_failed"
        message = stderr.splitlines()[0][:300] if stderr else f"exit status {process.returncode}"
        return False, outcome, message, {}
    return True, "compiled", "", class_files(output_directory)

