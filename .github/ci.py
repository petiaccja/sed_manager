# Copyright (C) Péter Kardos
# SPDX-License-Identifier: MIT
#
# This CI helper script is licensed under the MIT License, separately from
# the rest of SEDManager, which is distributed under its own license.

"""CI tasks for SEDManager, runnable both on GitHub Actions and locally.

Usage: python .github/ci.py <command> [options]   (see --help)

Standard library only: the script must run on a bare Python 3.12+ without
installing packages, on both Linux and Windows.
"""

import argparse
import contextlib
import hashlib
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import tarfile
import time
import urllib.error
import urllib.request
from collections.abc import Iterator
from glob import glob
from pathlib import Path

if sys.version_info < (3, 12):
    sys.exit("ci.py requires Python 3.12 or newer")

REPO_ROOT = Path(__file__).resolve().parent.parent
# Scratch space for downloads, traces, and packaged binaries. Not under target/,
# so it doesn't end up in the Rust build cache.
CI_DIR = REPO_ROOT / "ci-out"

IS_WINDOWS = sys.platform == "win32"
ON_GITHUB = os.environ.get("GITHUB_ACTIONS") == "true"

OTELCOL_VERSION = "0.165.0"
OTELCOL_SHA256 = {
    "linux": "bd6e73d94bf3359ad6fac25529a8ee308adb9b0b8a0e8af034ed3891fbe5aa33",
    "windows": "e728b24c23f54ec304845112a3e3c7a555c9a19d5edc6417afc9819d2ab892b0",
}
OTLP_ENDPOINT = "http://127.0.0.1:4318"

GUI_BINARY = "sed_manager_gui"

# Each folder in here is a Slint library with its own project file.
SLINT_LIBRARIES_DIR = REPO_ROOT / "sed_manager_gui" / "sed_manager_gui_slint" / "ui"
SLINT_PATH_REGEX = re.compile(
    r"""(?:\bfrom|\bimport|@image-url\()\s*"(?P<path>[^"]*)\""""
)


# --- Helpers ------------------------------------------------------------------


@contextlib.contextmanager
def group(title: str) -> Iterator[None]:
    """Collapsible log section on GitHub, a plain header locally."""
    print(f"::group::{title}" if ON_GITHUB else f"==> {title}", flush=True)
    try:
        yield
    finally:
        if ON_GITHUB:
            print("::endgroup::", flush=True)


def run(
    cmd: list[str], *, check: bool = True, env: dict[str, str] | None = None
) -> int:
    """Run a command from the repository root, echoing it first."""
    print("$ " + subprocess.list2cmdline(cmd), flush=True)
    result = subprocess.run(cmd, cwd=REPO_ROOT, env=env, check=False)
    if check and result.returncode != 0:
        sys.exit(result.returncode)
    return result.returncode


def target_folder(profile: str) -> str:
    """Name of the folder under target/ that Cargo uses for a profile."""
    return {"dev": "debug"}.get(profile, profile)


def target_dir() -> Path:
    return Path(os.environ.get("CARGO_TARGET_DIR", REPO_ROOT / "target"))


def gui_wrapper() -> list[str]:
    """On a headless Linux machine, run GUI tests under a virtual X server."""
    if IS_WINDOWS or os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"):
        return []
    if shutil.which("xvfb-run"):
        return ["xvfb-run", "-a"]
    print("warning: no display and no xvfb-run, GUI tests may fail", flush=True)
    return []


# --- OpenTelemetry collector --------------------------------------------------


def download_otelcol() -> Path:
    os_name = "windows" if IS_WINDOWS else "linux"
    archive_name = f"otelcol-contrib_{OTELCOL_VERSION}_{os_name}_amd64.tar.gz"
    url = (
        "https://github.com/open-telemetry/opentelemetry-collector-releases/"
        f"releases/download/v{OTELCOL_VERSION}/{archive_name}"
    )
    out_dir = CI_DIR / "otelcol"
    exe = out_dir / ("otelcol-contrib.exe" if IS_WINDOWS else "otelcol-contrib")
    if exe.exists():
        return exe

    out_dir.mkdir(parents=True, exist_ok=True)
    archive = out_dir / archive_name
    print(f"Downloading {url}", flush=True)
    with urllib.request.urlopen(url) as response, archive.open("wb") as f:
        shutil.copyfileobj(response, f)

    with archive.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    if digest != OTELCOL_SHA256[os_name]:
        archive.unlink()
        sys.exit(f"checksum mismatch for {archive_name}: got {digest}")

    with tarfile.open(archive) as tar:
        tar.extractall(out_dir, filter="data")
    archive.unlink()
    return exe


def wait_for_http(url: str, timeout: float) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            urllib.request.urlopen(url, timeout=1).close()
            return True
        except urllib.error.HTTPError:
            return True  # Any HTTP response means the server is listening.
        except OSError:
            time.sleep(0.5)
    return False


def stop_process(process: subprocess.Popen[bytes], timeout: float) -> None:
    """Ask the process to shut down gracefully, kill it if it doesn't."""
    if process.poll() is not None:
        return
    try:
        if IS_WINDOWS:
            # Delivered as os.Interrupt to Go programs, triggering a clean shutdown.
            process.send_signal(signal.CTRL_BREAK_EVENT)
        else:
            process.terminate()
        process.wait(timeout)
    except (OSError, subprocess.TimeoutExpired):
        # Graceful shutdown failed: the file exporter flushes every second,
        # so the traces are still on disk except for the last moment.
        print("warning: collector did not shut down gracefully, killing it", flush=True)
        process.kill()
        process.wait()


@contextlib.contextmanager
def otel_collector() -> Iterator[dict[str, str]]:
    """Run a collector that writes traces to ci-out/traces/traces.jsonl.

    Yields the environment variables that make the tests export to it.
    """
    with group("Start OpenTelemetry collector"):
        exe = download_otelcol()
        (CI_DIR / "traces").mkdir(parents=True, exist_ok=True)

    log_path = CI_DIR / "otelcol.log"
    with log_path.open("wb") as log:
        flags = subprocess.CREATE_NEW_PROCESS_GROUP if IS_WINDOWS else 0
        process = subprocess.Popen(
            [str(exe), "--config", str(REPO_ROOT / ".github" / "otelcol.yaml")],
            cwd=CI_DIR,  # The config writes to ./traces relative to this.
            stdout=log,
            stderr=subprocess.STDOUT,
            creationflags=flags,
        )
        try:
            # If the tests start before the receiver is up, they silently fall
            # back to tracing to STDOUT, so this must not be skipped.
            if not wait_for_http(OTLP_ENDPOINT, timeout=30):
                log.flush()
                print(log_path.read_text(errors="replace"))
                sys.exit("OpenTelemetry collector did not start")
            yield {
                "OTEL_EXPORTER_OTLP_ENDPOINT": OTLP_ENDPOINT,
                "OTEL_EXPORTER_OTLP_PROTOCOL": "http/protobuf",
            }
        finally:
            with group("Stop OpenTelemetry collector"):
                stop_process(process, timeout=15)


# --- Commands -----------------------------------------------------------------


def cmd_fmt_rust(args: argparse.Namespace) -> None:
    with group("fmt rust (rustfmt)"):
        run(["cargo", "fmt", "--check"])


def cmd_fmt_json(args: argparse.Namespace) -> None:
    with group("fmt json (prettier)"):
        run(["npx", "--yes", "prettier", "./**/*.json", "--check"])


def cmd_fmt_slint(args: argparse.Namespace) -> None:
    with group("fmt slint (slint-lsp)"):
        slint_files = glob(f"{REPO_ROOT}/**/*.slint", recursive=True)
        mismatch = False
        for slint_file in slint_files:
            result = subprocess.run(
                ["slint-lsp", "format", slint_file], capture_output=True, check=False
            )
            if result.returncode != 0:
                print(f"slint-lsp returned an error for `{slint_file}`:")
                print(result.stderr.decode(encoding="utf-8"))
                sys.exit(result.returncode)
            formatted = result.stdout
            original = pathlib.Path(slint_file).read_bytes()
            if formatted != original:
                print(f"[warn] `{slint_file}` is not formatted")
                mismatch = True
        if mismatch:
            sys.exit(1)
        else:
            print("All Slint files are formatted!")


def cmd_license(args: argparse.Namespace) -> None:
    with group("licensesnip"):
        run(["licensesnip", "check"])


def cmd_slint(args: argparse.Namespace) -> None:
    """Reject relative paths that reach into another Slint library.

    The Slint compiler makes the inner files of a library private when it's
    imported as `@library`, but it doesn't check relative paths.
    """
    with group("slint library boundaries"):
        errors = []
        files = sorted(SLINT_LIBRARIES_DIR.rglob("*.slint"))
        for file in files:
            location = file.relative_to(REPO_ROOT).as_posix()
            folders = file.relative_to(SLINT_LIBRARIES_DIR).parts[:-1]
            library = SLINT_LIBRARIES_DIR.joinpath(*folders[:1])
            if not folders or not (library / "slint-project.json").is_file():
                errors.append(f"{location}: not part of a Slint library")
                continue
            text = file.read_text(encoding="utf-8")
            for match in SLINT_PATH_REGEX.finditer(text):
                path = match["path"]
                if path.startswith("@"):
                    continue
                target = Path(os.path.normpath(file.parent / path))
                if not target.is_relative_to(library):
                    line = text.count("\n", 0, match.start()) + 1
                    errors.append(
                        f'{location}:{line}: "{path}" is outside of the library, '
                        "import it as @library instead"
                    )
        if not files:
            errors.append(f"no Slint files found in {SLINT_LIBRARIES_DIR}")
        for error in errors:
            print(error, flush=True)
        if errors:
            sys.exit(1)
        print(f"Checked {len(files)} files.", flush=True)


def cmd_clippy(args: argparse.Namespace) -> None:
    with group("cargo clippy"):
        run(["cargo", "clippy", "--locked", "--all-targets", "--", "-Dwarnings"])


def cmd_build(args: argparse.Namespace) -> None:
    with group(f"cargo build ({args.profile})"):
        run(["cargo", "build", "--locked", "--profile", args.profile, "--all-targets"])


def cmd_test(args: argparse.Namespace) -> None:
    with contextlib.ExitStack() as stack:
        env = dict(os.environ)
        if args.otel:
            env |= stack.enter_context(otel_collector())

        wrapper = gui_wrapper()
        # Run everything even if something fails, and report failure at the end.
        failed = []
        with group(f"cargo nextest ({args.profile})"):
            nextest = [
                "cargo",
                "nextest",
                "run",
                "--locked",
                "--cargo-profile",
                args.profile,
                "--failure-output",
                "final",
                "--no-fail-fast",
            ]
            if ON_GITHUB:
                nextest += ["--show-progress", "none"]
            if run(wrapper + nextest, check=False, env=env) != 0:
                failed.append("nextest")
        with group(f"cargo test --doc ({args.profile})"):
            doctest = ["cargo", "test", "--locked", "--doc", "--profile", args.profile]
            if run(wrapper + doctest, check=False, env=env) != 0:
                failed.append("doctests")

    if failed:
        sys.exit(f"failed: {', '.join(failed)}")


def cmd_docs(args: argparse.Namespace) -> None:
    with group("cargo doc"):
        env = {**os.environ, "RUSTDOCFLAGS": "-D warnings"}
        run(["cargo", "doc", "--locked", "--no-deps"], env=env)


def cmd_package(args: argparse.Namespace) -> None:
    """Copy the GUI executable into ci-out/dist for uploading."""
    src_dir = target_dir() / target_folder(args.profile)
    dist = CI_DIR / "dist"
    shutil.rmtree(dist, ignore_errors=True)
    dist.mkdir(parents=True)
    name = GUI_BINARY + (".exe" if IS_WINDOWS else "")
    src = src_dir / name
    if not src.is_file():
        sys.exit(f"{src} not found, build the {args.profile} profile first")
    shutil.copy2(src, dist / name)
    print(f"Packaged {src} -> {dist / name}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(required=True, metavar="command")

    sub.add_parser("fmt-rust", help="check formatting").set_defaults(func=cmd_fmt_rust)
    sub.add_parser("fmt-json", help="check formatting").set_defaults(func=cmd_fmt_json)
    sub.add_parser("fmt-slint", help="check formatting").set_defaults(
        func=cmd_fmt_slint
    )
    sub.add_parser("license", help="check license headers").set_defaults(
        func=cmd_license
    )
    sub.add_parser("slint", help="check Slint library boundaries").set_defaults(
        func=cmd_slint
    )
    sub.add_parser("clippy", help="run clippy").set_defaults(func=cmd_clippy)
    sub.add_parser("docs", help="run cargo doc").set_defaults(func=cmd_docs)

    def profile_command(name: str, func, description: str) -> argparse.ArgumentParser:
        p = sub.add_parser(name, help=description)
        p.add_argument("--profile", default="dev", help="cargo profile (default: dev)")
        p.set_defaults(func=func)
        return p

    profile_command("build", cmd_build, "build all targets")
    test = profile_command("test", cmd_test, "run unit, integration, and doc tests")
    test.add_argument(
        "--otel",
        action="store_true",
        help="export traces to a local collector (writes ci-out/traces)",
    )
    profile_command("package", cmd_package, "copy the GUI executable to ci-out/dist")

    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
