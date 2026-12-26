from __future__ import annotations

import datetime
import json
import subprocess
from pathlib import Path
from typing import Any

SCHEMA_VERSION = 1
JAVA_HELPER = Path(__file__).resolve().parent.parent / "JavacBatch.java"


def utc_now() -> str:
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")



def run_checked(command: list[str], *, cwd: Path | None = None, timeout: int | None = None) -> str:
    process = subprocess.run(
        command,
        cwd=cwd,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=timeout,
        check=False,
    )
    if process.returncode != 0:
        stderr = process.stderr.strip()
        stdout = process.stdout.strip()
        details = stderr or stdout or f"exit status {process.returncode}"
        raise SystemExit(f"command failed ({' '.join(command)}):\n{details}")
    return process.stdout



def load_config(path: Path) -> dict[str, Any]:
    config = json.loads(path.read_text(encoding="utf-8"))
    for key in ("submodule", "path"):
        if not isinstance(config.get(key), str) or not config[key]:
            raise SystemExit(f"{path}: missing string field `{key}`")
    return config



def rate(numerator: int, denominator: int) -> float:
    return round(numerator / denominator, 6) if denominator else 0.0



def percentage(value: float) -> str:
    return f"{value * 100:.2f}%"



def class_files(output_directory: Path) -> dict[str, bytes]:
    if not output_directory.is_dir():
        return {}
    return {
        path.relative_to(output_directory).as_posix(): path.read_bytes()
        for path in sorted(output_directory.rglob("*.class"))
    }



def compare_class_files(
    reference: dict[str, bytes], actual: dict[str, bytes]
) -> tuple[str, dict[str, Any]]:
    if reference.keys() != actual.keys():
        return "class_set_mismatch", {
            "missing": sorted(reference.keys() - actual.keys())[:5],
            "extra": sorted(actual.keys() - reference.keys())[:5],
        }
    for name in sorted(reference):
        expected = reference[name]
        observed = actual[name]
        if expected != observed:
            limit = min(len(expected), len(observed))
            offset = next(
                (index for index in range(limit) if expected[index] != observed[index]),
                limit,
            )
            return "class_bytes_mismatch", {
                "class": name,
                "first_difference_offset": offset,
                "openjdk_length": len(expected),
                "sprocket_length": len(observed),
            }
    return "compatible", {}



def write_json(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n", encoding="utf-8")



def load_history(path: Path) -> list[dict[str, Any]]:
    if not path.is_file():
        return []
    entries = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.strip():
            entries.append(json.loads(line))
    return entries



def update_history(path: Path, entry: dict[str, Any]) -> list[dict[str, Any]]:
    entries = load_history(path)
    key = (entry["commit"], entry["openjdk_ref"], entry["dirty"])
    if entries and (
        entries[-1].get("commit"),
        entries[-1].get("openjdk_ref"),
        entries[-1].get("dirty"),
    ) == key:
        entries[-1] = entry
    else:
        entries.append(entry)
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = [
        json.dumps(item, sort_keys=True, separators=(",", ":"), ensure_ascii=True)
        for item in entries
    ]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return entries

