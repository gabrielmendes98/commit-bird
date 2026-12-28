"""Run the Windows desktop checks against an immutable copy of a workspace build.

From rust/ run cargo build --workspace and cargo test --workspace first.
python e2e/run_regression.py target/debug target/new-run [case ...]
A case is a short name such as direct, main, people or home.
"""
from concurrent.futures import ThreadPoolExecutor
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys

# Keep tests that register the same Windows shortcuts together. Run the
# frame-rate check before any parallel fixtures, then the other timing checks
# and newly discovered scripts alone after all workers have exited.
GROUPS = (
    ("pulls",),
    ("people", "github", "projects", "notes"),
    ("code", "main", "codex"),
    ("direct", "rooms", "agent", "audio", "onboarding", "listener", "recovery", "live", "listening"),
    ("shared", "recap", "review", "projection", "terminal"),
)
FIRST = ("stage",)
TIMED = ("workbench", "home", "speed")


def main():
    source = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("cases", nargs="*")
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    scripts = {p.stem.removeprefix("hidden_desktop_"): p.name for p in source.glob("hidden_desktop_*.py")}
    scripts["main"] = "hidden_desktop.py"
    selected = set(args.cases or scripts)
    if selected - scripts.keys():
        parser.error("unknown checks " + ", ".join(sorted(selected - scripts.keys())))
    out = args.output.resolve()
    bins = args.binaries.resolve()
    if os.name != "nt" or args.jobs < 1 or out.exists():
        parser.error("use Windows, a positive worker count and a new output folder")
    for exe in ("commit-bird.exe", "commit-bird-mock.exe", "commit-bird-fake-gh.exe"):
        if not (bins / exe).is_file():
            parser.error("missing " + exe + ", run cargo build --workspace first")
    # Hosted Windows desktops can be narrower than the wide layout under test.
    import ctypes
    metric = ctypes.windll.user32.GetSystemMetrics
    print(f"Desktop {metric(0)}x{metric(1)}, max tracking size {metric(59)}x{metric(60)}", flush=True)
    out.mkdir(parents=True)
    if "updates" in selected:
        shutil.copy2(source.parents[1] / "scripts" / "sign-desktop-release.cjs", out)
    for path in [*source.glob("*.py"), *bins.glob("*.exe")]:
        shutil.copy2(path, out)
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1", COMMIT_BIRD_TEST_AUDIO="synthetic")

    def group(cases):
        failures = []
        for name in cases:
            if name not in selected:
                continue
            other = "commit-bird-fake-gh.exe" if name == "pulls" else "commit-bird-mock.exe"
            command = [sys.executable, "-u", out / scripts[name], out / "commit-bird.exe", out / other, out / ("work-" + name)]
            log = out / (name + ".log")
            with log.open("wb") as stream:
                result = subprocess.run(command, env=env, stdout=stream, stderr=subprocess.STDOUT)
            lines = log.read_text(encoding="utf8", errors="replace").splitlines()
            if result.returncode or any(line.startswith("FAIL") for line in lines):
                failures.append(name)
                # Include assertion labels in CI without dumping the profile or fixture contents.
                for line in lines:
                    if line.startswith("FAIL "):
                        print(f"{name}  {line.split('  [', 1)[0]}", flush=True)
            print(f"{name}  {result.returncode}  {lines[-1] if lines else 'empty log'}", flush=True)
        return failures

    failed = group(FIRST)
    # The agent and restart checks both use F21.
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        failed += [case for batch in pool.map(group, GROUPS) for case in batch]
    extra = selected.difference(FIRST, *GROUPS, TIMED)
    failed += group([*sorted(extra), *TIMED])
    if failed:
        print("Failed checks in", out, ", ".join(failed))
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())
