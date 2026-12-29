from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from javac_compat_lib.common import (
    load_history,
    percentage,
    rate,
    update_history,
    utc_now,
    write_json,
)

SCHEMA_VERSION = 1
METRIC_KEYS = (
    "wall_time_ms",
    "cpu_time_ms",
    "max_rss_bytes",
    "instructions",
    "allocations",
    "allocation_bytes",
    "io_read_bytes",
    "io_write_bytes",
    "io_bytes",
    "disk_read_bytes",
    "disk_write_bytes",
    "minor_page_faults",
    "major_page_faults",
    "voluntary_context_switches",
    "involuntary_context_switches",
    "output_bytes",
)
TIMING_KEYS = (
    "wall_time_ms",
    "cpu_time_ms",
    "max_rss_bytes",
    "disk_read_bytes",
    "disk_write_bytes",
    "minor_page_faults",
    "major_page_faults",
    "voluntary_context_switches",
    "involuntary_context_switches",
)
RATIO_KEYS = (
    "wall_time_ms",
    "cpu_time_ms",
    "max_rss_bytes",
    "instructions",
    "allocations",
    "allocation_bytes",
    "io_bytes",
    "io_read_bytes",
    "io_write_bytes",
    "disk_read_bytes",
    "disk_write_bytes",
    "minor_page_faults",
    "major_page_faults",
    "output_bytes",
)


def load_config(path: Path) -> dict[str, Any]:
    config = json.loads(path.read_text(encoding="utf-8"))
    for key in ("submodule", "path"):
        if not isinstance(config.get(key), str) or not config[key]:
            raise SystemExit(f"{path}: missing string field `{key}`")
    files = config.get("files")
    if not isinstance(files, list) or not files or not all(
        isinstance(item, str) and item for item in files
    ):
        raise SystemExit(f"{path}: missing non-empty string list field `files`")
    runs = config.get("runs", 5)
    if not isinstance(runs, int) or runs < 1:
        raise SystemExit(f"{path}: `runs` must be a positive integer")
    return config


def safe_ratio(numerator: Any, denominator: Any) -> float | None:
    if numerator is None or denominator is None:
        return None
    try:
        numerator_value = float(numerator)
        denominator_value = float(denominator)
    except (TypeError, ValueError):
        return None
    if denominator_value == 0:
        return None
    return round(numerator_value / denominator_value, 6)


def compute_ratios(
    sprocket: dict[str, Any], openjdk: dict[str, Any]
) -> dict[str, float | None]:
    return {
        key: safe_ratio(sprocket.get(key), openjdk.get(key)) for key in RATIO_KEYS
    }
