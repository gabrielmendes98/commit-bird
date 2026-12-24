"""The proof that the calls of the rooms work: rust/docs/ROOMS.md, "The gate".

    python e2e/rooms_gate.py <livekit-server.exe> <new folder> [address of this PC]

Builds rust/room-helper, runs its tests (the echo check is one of them), then lets two and more
helpers talk through a LiveKit server on this PC. Microphones and speakers are WAV files with
made-up voices. Run nothing beside it: the delay is measured.

The server comes from https://github.com/livekit/livekit/releases (compare it with the
checksums.txt of the release). It listens on this PC only, with the key of its `--dev` mode.
`address` is where the sound goes: best the address of a virtual adapter (Hyper-V, WSL), which no
other computer can reach. 127.0.0.1 does not work, the library skips it.
"""
import os
import pathlib
import subprocess
import sys
import time

RUST = pathlib.Path(__file__).resolve().parents[1]
HELPER = RUST / "room-helper"
# The headers of the library have long paths. Windows takes 260 characters.
TARGET_MAX = 68


def step(name, command, folder, log):
    began = time.time()
    with open(log, "wb") as out:
        done = subprocess.run([str(c) for c in command], cwd=folder, stdout=out, stderr=subprocess.STDOUT)
    print(f"{name}: {'ok' if done.returncode == 0 else 'FAILED'}, {time.time() - began:.0f} s", flush=True)
    return done.returncode == 0


def lines(log, *starts):
    return [line for line in log.read_text("utf-8", "replace").splitlines() if line.startswith(starts)]


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    server, out = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", HELPER / "target"))
    if len(str(target)) > TARGET_MAX:
        sys.exit(f"The build folder {target} is too long for the headers of the library. Set CARGO_TARGET_DIR to one of at most {TARGET_MAX} characters.")
    out.mkdir(parents=True)
    # From its own folder: Cargo reads .cargo/config.toml there, which links the C runtime in.
    ok = step("build the helper", ["cargo", "build", "--release"], HELPER, out / "build.log")
    ok = ok and step("tests of the helper", ["cargo", "test", "--release", "--", "--nocapture"], HELPER, out / "test.log")
    print("\n".join(lines(out / "test.log", "echo", "test ")) if (out / "test.log").exists() else "")
    # The app has another build folder than the helper.
    others = {k: v for k, v in os.environ.items() if k != "CARGO_TARGET_DIR"}
    built = ok and subprocess.run(["cargo", "build", "--release", "-p", "commit-bird-rooms", "--example", "gate"], cwd=RUST, env=others).returncode == 0
    if not built:
        sys.exit("The build or a test failed. The logs are in " + str(out))
    gate = [RUST / "target/release/examples/gate.exe", server, target / "release/commit-bird-room.exe", out / "calls", *sys.argv[3:]]
    ok = step("the gate", gate, RUST, out / "gate.log")
    print("\n".join(lines(out / "gate.log", "PASS", "FAIL")))
    print((out / "gate.log").read_text("utf-8", "replace").splitlines()[-1])
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
