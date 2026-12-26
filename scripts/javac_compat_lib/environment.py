from __future__ import annotations

import os
import shutil
import subprocess
from pathlib import Path
from typing import Any

from .common import run_checked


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

