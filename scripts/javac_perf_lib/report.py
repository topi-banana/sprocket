from __future__ import annotations

import argparse
import json
from pathlib import Path

from javac_compat_lib.common import load_history

from .report_markdown import render_markdown
from .report_svg import render_svg


def render_reports(history: Path, latest: Path, docs_directory: Path) -> None:
    entries = load_history(history)
    if not entries:
        raise SystemExit(f"history file is empty: {history}")
    report = json.loads(latest.read_text(encoding="utf-8"))
    docs_directory.mkdir(parents=True, exist_ok=True)
    (docs_directory / "javac-performance.svg").write_text(
        render_svg(entries), encoding="utf-8"
    )
    (docs_directory / "javac-performance.md").write_text(
        render_markdown(entries, report), encoding="utf-8"
    )


def render_command(args: argparse.Namespace) -> None:
    render_reports(args.history, args.latest, args.docs_dir)
    print(f"Rendered performance graphs and report under {args.docs_dir}")
