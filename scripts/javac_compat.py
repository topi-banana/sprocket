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
import datetime
import json
import os
import shutil
import subprocess
import sys
import tempfile
import xml.sax.saxutils
from pathlib import Path
from typing import Any


SCHEMA_VERSION = 1
JAVA_HELPER = Path(__file__).resolve().with_name("JavacBatch.java")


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


def submodule_commit(submodule: str) -> str:
    output = run_checked(["git", "ls-files", "--stage", "--", submodule])
    for line in output.splitlines():
        if "\t" not in line:
            continue
        metadata, path = line.split("\t", 1)
        fields = metadata.split()
        if len(fields) == 3 and fields[0] == "160000" and path == submodule:
            commit = fields[1]
            # SHA-256 superprojects store SHA-1 gitlinks zero-padded to 64 hex.
            if len(commit) == 64 and commit.endswith("0" * 24):
                commit = commit[:40]
            return commit
    raise SystemExit(
        f"gitlink for submodule `{submodule}` not found; add it to the repository first"
    )


def submodule_url(submodule: str) -> str:
    entries = run_checked(
        ["git", "config", "-f", ".gitmodules", "--get-regexp", r"^submodule\..*\.path$"]
    )
    for line in entries.splitlines():
        key, path = line.split(" ", 1)
        if path.strip() != submodule:
            continue
        name = key.removeprefix("submodule.").removesuffix(".path")
        return run_checked(
            ["git", "config", "-f", ".gitmodules", "--get", f"submodule.{name}.url"]
        ).strip()
    raise SystemExit(f".gitmodules has no entry for submodule `{submodule}`")


def find_java(explicit: Path | None) -> Path:
    if explicit is not None:
        return explicit.resolve()
    suffix = ".exe" if os.name == "nt" else ""
    java_home = os.environ.get("JAVA_HOME")
    if java_home:
        candidate = Path(java_home) / "bin" / f"java{suffix}"
        if candidate.is_file():
            return candidate
    sprocket_root = Path.home() / ".sprocket" / "jdk"
    default = sprocket_root / "default"
    if default.is_file():
        version = default.read_text(encoding="utf-8").strip()
        candidate = sprocket_root / version / "bin" / f"java{suffix}"
        if candidate.is_file():
            return candidate
    if sprocket_root.is_dir():
        candidates = sorted(
            (
                path / "bin" / f"java{suffix}"
                for path in sprocket_root.iterdir()
                if path.is_dir()
            ),
            key=lambda path: path.as_posix(),
            reverse=True,
        )
        for candidate in candidates:
            if candidate.is_file():
                return candidate
    found = shutil.which("java")
    if found:
        return Path(found)
    raise SystemExit("java not found; set JAVA_HOME or pass --java")


def java_version(java: Path) -> str:
    process = subprocess.run(
        [str(java), "-version"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )
    if process.returncode != 0:
        raise SystemExit(f"failed to run {java} -version:\n{process.stderr.strip()}")
    output = (process.stderr or process.stdout).strip()
    return output.splitlines()[0] if output else "unknown"


def git_head(repository: Path) -> str | None:
    try:
        output = run_checked(["git", "-C", str(repository), "rev-parse", "HEAD"])
    except SystemExit:
        return None
    return output.strip()


def repository_state() -> tuple[str, bool]:
    try:
        commit = run_checked(["git", "rev-parse", "HEAD"]).strip()
        status = run_checked(["git", "status", "--porcelain"])
    except SystemExit:
        return "unknown", False
    return commit, bool(status.strip())


def fetch_corpus(config: dict[str, Any]) -> None:
    submodule = config["submodule"].strip("/")
    corpus_path = config["path"].strip("/")
    expected_ref = submodule_commit(submodule)
    url = submodule_url(submodule)
    run_checked(["git", "submodule", "init", "--", submodule])
    destination = Path(submodule).resolve()
    if (destination / ".git").exists():
        head = git_head(destination)
        if head == expected_ref and (destination / corpus_path).is_dir():
            print(f"OpenJDK submodule already available at {destination} ({expected_ref})")
            return
        run_checked(["git", "-C", str(destination), "remote", "set-url", "origin", url])
    else:
        if destination.exists() and any(destination.iterdir()):
            raise SystemExit(f"{destination} is not empty; choose an empty submodule path")
        destination.mkdir(parents=True, exist_ok=True)
        run_checked(["git", "-C", str(destination), "init", "-q"])
        run_checked(["git", "-C", str(destination), "remote", "add", "origin", url])

    run_checked(
        [
            "git",
            "-C",
            str(destination),
            "fetch",
            "--depth",
            "1",
            "--filter=blob:none",
            "origin",
            expected_ref,
        ]
    )
    run_checked(["git", "-C", str(destination), "sparse-checkout", "init", "--no-cone"])
    run_checked(
        [
            "git",
            "-C",
            str(destination),
            "sparse-checkout",
            "set",
            "--no-cone",
            f"/{corpus_path}/",
        ]
    )
    run_checked(["git", "-C", str(destination), "checkout", "--quiet", "--detach", "FETCH_HEAD"])
    print(f"Checked out OpenJDK submodule at {destination} ({expected_ref})")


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


def rate(numerator: int, denominator: int) -> float:
    return round(numerator / denominator, 6) if denominator else 0.0


def percentage(value: float) -> str:
    return f"{value * 100:.2f}%"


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


def render_reports(history: Path, latest: Path, docs_directory: Path) -> None:
    entries = load_history(history)
    if not entries:
        raise SystemExit(f"history file is empty: {history}")
    report = json.loads(latest.read_text(encoding="utf-8"))
    docs_directory.mkdir(parents=True, exist_ok=True)
    (docs_directory / "javac-compatibility.svg").write_text(
        render_svg(entries), encoding="utf-8"
    )
    (docs_directory / "javac-compatibility.md").write_text(
        render_markdown(entries, report), encoding="utf-8"
    )


def render_command(args: argparse.Namespace) -> None:
    render_reports(args.history, args.latest, args.docs_dir)
    print(f"Rendered compatibility graph and report under {args.docs_dir}")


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


def nice_axis_max(max_percentage: float) -> float:
    for limit in (1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0):
        if max_percentage <= limit:
            return limit
    return 100.0


def render_svg(entries: list[dict[str, Any]]) -> str:
    width = 960
    height = 420
    left = 72
    right = 28
    top = 86
    bottom = 72
    plot_width = width - left - right
    plot_height = height - top - bottom
    plot_bottom = top + plot_height

    compatibility_series = [float(item.get("compatibility_rate", 0.0)) * 100.0 for item in entries]
    compile_series = [float(item.get("compile_rate", 0.0)) * 100.0 for item in entries]
    max_value = max(compatibility_series + compile_series + [0.0])
    y_max = nice_axis_max(max_value)

    def x_position(index: int) -> float:
        if len(entries) == 1:
            return left + plot_width / 2
        return left + plot_width * index / (len(entries) - 1)

    def y_position(value: float) -> float:
        return plot_bottom - plot_height * value / y_max

    def coordinate(value: float) -> str:
        return f"{value:.2f}"

    blue = "#0969da"
    green = "#1a7f37"
    muted = "#57606a"
    border = "#d0d7de"
    text = "#1f2328"

    lines = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" role="img" aria-labelledby="title desc">',
        '<title id="title">sprocket-javac compatibility with OpenJDK javac</title>',
        '<desc id="desc">Line chart of byte-for-byte class file compatibility and compile '
        "success rates over recorded runs against the OpenJDK javac test corpus.</desc>",
        '<rect width="100%" height="100%" fill="#ffffff"/>',
        '<g font-family="-apple-system, BlinkMacSystemFont, Segoe UI, Helvetica, Arial, sans-serif">',
        f'<text x="{left}" y="34" font-size="19" font-weight="600" fill="{text}">'
        "sprocket-javac compatibility with OpenJDK javac</text>",
        f'<text x="{left}" y="56" font-size="12" fill="{muted}">'
        "OpenJDK test/langtools/tools/javac &#183; byte-for-byte class file parity"
        " vs. compile success</text>",
    ]

    # Legend
    legend_y = 56
    lines.append(
        f'<line x1="{width - 280}" y1="{legend_y - 4}" x2="{width - 258}" y2="{legend_y - 4}" '
        f'stroke="{blue}" stroke-width="2.5"/>'
        f'<circle cx="{width - 269}" cy="{legend_y - 4}" r="3.5" fill="{blue}"/>'
        f'<text x="{width - 250}" y="{legend_y}" font-size="12" fill="{text}">Byte-exact</text>'
    )
    lines.append(
        f'<line x1="{width - 160}" y1="{legend_y - 4}" x2="{width - 138}" y2="{legend_y - 4}" '
        f'stroke="{green}" stroke-width="2.5" stroke-dasharray="5 3"/>'
        f'<circle cx="{width - 149}" cy="{legend_y - 4}" r="3.5" fill="{green}"/>'
        f'<text x="{width - 130}" y="{legend_y}" font-size="12" fill="{text}">Compile success</text>'
    )

    # Horizontal grid and y-axis labels
    ticks = 4
    for tick in range(ticks + 1):
        value = y_max * tick / ticks
        y = y_position(value)
        lines.append(
            f'<line x1="{left}" y1="{coordinate(y)}" x2="{width - right}" y2="{coordinate(y)}" '
            f'stroke="{border}" stroke-width="1"'
            + (' stroke-dasharray="3 4"' if tick else "")
            + "/>"
        )
        label = f"{value:g}%"
        lines.append(
            f'<text x="{left - 10}" y="{coordinate(y + 4)}" font-size="11" '
            f'text-anchor="end" fill="{muted}">{label}</text>'
        )

    # Axis lines
    lines.append(
        f'<line x1="{left}" y1="{top}" x2="{left}" y2="{plot_bottom}" stroke="{muted}" stroke-width="1"/>'
        f'<line x1="{left}" y1="{plot_bottom}" x2="{width - right}" y2="{plot_bottom}" '
        f'stroke="{muted}" stroke-width="1"/>'
    )

    if entries:
        blue_points = [
            (x_position(index), y_position(value))
            for index, value in enumerate(compatibility_series)
        ]
        green_points = [
            (x_position(index), y_position(value))
            for index, value in enumerate(compile_series)
        ]
        if len(entries) > 1:
            lines.append(
                f'<polyline fill="none" stroke="{green}" stroke-width="2.5" '
                'stroke-dasharray="5 3" points="'
                + " ".join(f"{coordinate(x)},{coordinate(y)}" for x, y in green_points)
                + '"/>'
            )
            lines.append(
                f'<polyline fill="none" stroke="{blue}" stroke-width="2.5" points="'
                + " ".join(f"{coordinate(x)},{coordinate(y)}" for x, y in blue_points)
                + '"/>'
            )
        for index, item in enumerate(entries):
            x = x_position(index)
            compat_y = y_position(compatibility_series[index])
            compile_y = y_position(compile_series[index])
            tooltip = (
                f"{item.get('recorded_at', '')} · commit {str(item.get('commit', ''))[:8]}"
                f"{' (dirty)' if item.get('dirty') else ''} · "
                f"byte-exact {percentage(float(item.get('compatibility_rate', 0.0)))} "
                f"({item.get('compatible', 0)}/{item.get('reference_compiled', 0)}) · "
                f"compiled {percentage(float(item.get('compile_rate', 0.0)))} "
                f"({item.get('builtin_compiled', 0)}/{item.get('reference_compiled', 0)})"
            )
            tooltip_escaped = xml.sax.saxutils.escape(tooltip)
            lines.append(f'<g><title>{tooltip_escaped}</title>')
            lines.append(
                f'<circle cx="{coordinate(x)}" cy="{coordinate(compile_y)}" r="4" '
                f'fill="{green}" stroke="#ffffff" stroke-width="1.5"/>'
            )
            lines.append(
                f'<circle cx="{coordinate(x)}" cy="{coordinate(compat_y)}" r="4" '
                f'fill="{blue}" stroke="#ffffff" stroke-width="1.5"/>'
            )
            lines.append("</g>")

        # Annotate the latest point.
        last_x = x_position(len(entries) - 1)
        anchor = "end" if last_x > width - right - 100 else "start"
        dx = -8 if anchor == "end" else 8
        last_compat = compatibility_series[-1]
        last_compile = compile_series[-1]
        lines.append(
            f'<text x="{coordinate(last_x + dx)}" y="{coordinate(y_position(last_compat) - 8)}" '
            f'font-size="11" font-weight="600" text-anchor="{anchor}" fill="{blue}">'
            f"{percentage(last_compat / 100.0)}</text>"
        )
        lines.append(
            f'<text x="{coordinate(last_x + dx)}" y="{coordinate(y_position(last_compile) + 15)}" '
            f'font-size="11" font-weight="600" text-anchor="{anchor}" fill="{green}">'
            f"{percentage(last_compile / 100.0)}</text>"
        )

        # Sparse x-axis date labels.
        count = len(entries)
        if count == 1:
            indices = [0]
        else:
            stride = max(1, (count + 4) // 5)
            indices = sorted(set(list(range(0, count, stride)) + [count - 1]))
        for index in indices:
            date = str(entries[index].get("recorded_at", ""))[:10]
            x = x_position(index)
            if count == 1:
                anchor = "middle"
            else:
                anchor = "start" if index == 0 else "end" if index == count - 1 else "middle"
            lines.append(
                f'<text x="{coordinate(x)}" y="{height - 36}" font-size="11" '
                f'text-anchor="{anchor}" fill="{muted}">{xml.sax.saxutils.escape(date)}</text>'
            )
    else:
        lines.append(
            f'<text x="{left + plot_width / 2}" y="{top + plot_height / 2}" font-size="13" '
            f'text-anchor="middle" fill="{muted}">No compatibility history yet</text>'
        )

    lines.append(
        f'<text x="{left + plot_width / 2}" y="{height - 12}" font-size="11" '
        f'text-anchor="middle" fill="{muted}">Recorded runs (newest at right)</text>'
    )
    lines.append("</g>")
    lines.append("</svg>")
    return "\n".join(lines) + "\n"


def render_markdown(entries: list[dict[str, Any]], report: dict[str, Any]) -> str:
    summary = report["summary"]
    corpus = report["corpus"]
    short_ref = corpus["ref"][:12]
    repository_url = corpus["repository"].removesuffix(".git")
    corpus_url = f"{repository_url}/tree/{corpus['ref']}/{corpus['path']}"
    outcomes = summary["outcomes"]
    commit = report["commit"]
    dirty = " (dirty working tree)" if report.get("dirty") else ""

    lines = [
        "# OpenJDK javac compatibility",
        "",
        "![sprocket-javac compatibility history](javac-compatibility.svg)",
        "",
        "This report is generated by `scripts/javac_compat.py` in CI. The benchmark",
        "scans every `.java` file in the pinned",
        f"[`openjdk/jdk` `{corpus['path']}`]({corpus_url}) directory from the",
        f"`{corpus.get('submodule', 'vendor/openjdk')}` git submodule and compiles each",
        "file in isolation with both OpenJDK `javac` and `sprocket-javac` using default",
        "class-file options. Files that OpenJDK `javac` cannot compile standalone",
        "(negative tests, multi-file tests, and harness-dependent tests) are excluded",
        "from the compatibility denominator.",
        "",
        "| Metric | Value |",
        "| --- | ---: |",
        f"| OpenJDK corpus revision | [`{short_ref}`]({corpus_url}) |",
        f"| JDK | {report['jdk']['version']} |",
        f"| `.java` files scanned | {summary['total_files']} |",
        f"| OpenJDK `javac` compiled | {summary['reference_compiled']} |",
        f"| `sprocket-javac` compiled | {summary['builtin_compiled']} "
        f"({percentage(summary['compile_rate'])}) |",
        f"| **Byte-for-byte identical** | **{summary['compatible']} "
        f"({percentage(summary['compatibility_rate'])})** |",
        f"| Latest run | {report['generated_at']} · `{commit[:12]}`{dirty} |",
        "",
        "## Outcomes",
        "",
        "| Outcome | Files |",
        "| --- | ---: |",
        f"| Byte-for-byte identical | {outcomes['compatible']} |",
        f"| Class bytes differ | {outcomes['class_bytes_mismatch']} |",
        f"| Class set differs | {outcomes['class_set_mismatch']} |",
        f"| Compile failed | {outcomes['compile_failed']} |",
        f"| Compiler crash | {outcomes['compiler_crash']} |",
        f"| Compiler timeout | {outcomes['compiler_timeout']} |",
        "",
        "Rates use the OpenJDK-compiled file count as the denominator:",
        "",
        "- **Compile success** — `sprocket-javac` succeeds and emits class files.",
        "- **Compatibility** — every emitted class file matches OpenJDK `javac` byte-for-byte.",
        "",
        f"Full details and failure samples are recorded in `compat/latest.json`; history is",
        f"stored in `compat/history.jsonl` ({len(entries)} recorded run(s)).",
        "",
    ]
    compatible_files = report.get("compatible_files", [])
    if compatible_files:
        shown = compatible_files[:100]
        lines.extend(
            [
                "<details>",
                f"<summary>Byte-identical files ({len(compatible_files)})</summary>",
                "",
            ]
        )
        lines.extend(f"- `{path}`" for path in shown)
        if len(compatible_files) > len(shown):
            lines.extend(["", f"... and {len(compatible_files) - len(shown)} more."])
        lines.extend(["", "</details>", ""])
    return "\n".join(lines)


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
