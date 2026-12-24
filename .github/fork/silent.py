# /// script
# requires-python = ">=3.13,<3.14"
# dependencies = [
#   "aiosendspin[server]==14.0.0",
#   "aiohttp==3.14.5",
#   "av==19.1.0",
#   "numpy==2.5.5",
# ]
# ///
"""Run the checked-out SDK on loopback with disposable, silent players."""

import argparse
import asyncio
from contextlib import AsyncExitStack, suppress
from importlib.metadata import version
import json
import logging
from pathlib import Path
import platform
import struct
import subprocess
import tempfile
import time

from aiohttp import web
from aiohttp.test_utils import TestServer
from aiosendspin.models.types import AudioCodec
from aiosendspin.noise.keys import Identity
from aiosendspin.noise.trust_store import InMemoryServerPairingStore
from aiosendspin.server.audio import AudioFormat
from aiosendspin.server.roles.player.v1 import PlayerV1Role
from aiosendspin.server.server import SendspinServer

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "tests" / "data"
PCM = AudioFormat(sample_rate=48_000, channels=2, bit_depth=16)
RAW = (DATA / "48k_16bit_stereo.expected.raw").read_bytes()


def build_player():
    """Use Cargo's artifact from this build, never a preselected binary."""

    def output(*args):
        return subprocess.check_output(args, cwd=ROOT, text=True).strip()

    revision = output("git", "rev-parse", "HEAD")
    dirty = " (modified)" if output("git", "status", "--porcelain") else ""
    print(f"SDK {ROOT} at {revision}{dirty}")
    print("Loopback, guest approval, legacy compatibility enabled")
    print(
        output("rustc", "--version"),
        "Python",
        platform.python_version(),
        "aiosendspin",
        version("aiosendspin"),
        flush=True,
    )
    if not (ROOT / "Cargo.lock").exists():
        output("cargo", "generate-lockfile")
    report = output(
        "cargo",
        "build",
        "--locked",
        "--example",
        "silent_player",
        "--manifest-path",
        str(ROOT / "Cargo.toml"),
        "--target-dir",
        str(ROOT / "target"),
        "--message-format=json-render-diagnostics",
    )
    binaries = [
        item["executable"]
        for item in map(json.loads, report.splitlines())
        if item["reason"] == "compiler-artifact"
        and item["target"]["name"] == "silent_player"
        and Path(item["manifest_path"]).resolve() == ROOT / "Cargo.toml"
        and item["executable"]
    ]
    if len(binaries) != 1:
        raise RuntimeError("Expected exactly one player from the selected SDK")
    return binaries[0]


async def wait_for(condition, label):
    try:
        async with asyncio.timeout(6):
            while not condition():
                await asyncio.sleep(0.01)
    except TimeoutError as exc:
        raise TimeoutError(label) from exc
    print("ok", label)


def frames(chunks):
    return sum(len(samples) // 2 for _, samples in chunks)


class Sink:
    """Observe the Rust output. A full clear forgets every pending buffer."""

    def __init__(self, proc):
        self.proc = proc
        self.events = []
        self.chunks = []
        self.pending = []
        self.stopping = False

    async def read(self):
        async for line in self.proc.stdout:
            if line.startswith(b"buffer "):
                _, ts, samples = line.split(b" ", 2)
                chunk = (int(ts), json.loads(samples))
                self.chunks.append(chunk)
                self.pending.append(chunk)
            else:
                self.events.append(line.decode().strip())
                if self.events[-1] == "clear":
                    self.pending.clear()
        if not self.stopping:
            raise RuntimeError(f"Unexpected player exit ({await self.proc.wait()})")

    async def stop(self):
        if self.stopping:
            return
        self.stopping = True
        if self.proc.returncode is not None:
            raise RuntimeError(f"Player exited early ({self.proc.returncode})")
        with suppress(ProcessLookupError):
            self.proc.terminate()
        try:
            await asyncio.wait_for(self.proc.wait(), 3)
        except TimeoutError:
            self.proc.kill()
            await self.proc.wait()
            raise


def player(client):
    return next((r for r in client.active_roles if isinstance(r, PlayerV1Role)), None)


class Lab:
    def __init__(self, binary, root, server, port, readers, children):
        self.binary = binary
        self.root = root
        self.server = server
        self.port = port
        self.readers = readers
        self.children = children

    async def start(self, name, old=None):
        existing = {c.client_id for c in self.server.clients}
        proc = await asyncio.create_subprocess_exec(
            self.binary,
            str(self.port),
            self.root / name,
            stdout=asyncio.subprocess.PIPE,
            limit=2_000_000,
        )
        sink = Sink(proc)
        self.children.push_async_callback(sink.stop)
        self.readers.create_task(sink.read())

        def connected():
            return next(
                (
                    c
                    for c in self.server.clients
                    if c.is_connected
                    and (c.client_id == old if old else c.client_id not in existing)
                ),
                None,
            )

        await wait_for(
            connected, "same identity reconnected" if old else f"connected {name}"
        )
        client = connected()
        if old is None:
            await self.server.approve_unpaired(client.client_id)
        await wait_for(
            lambda: player(client) and player(client).volume == 10,
            "guest approval reused" if old else f"guest active {name}",
        )
        assert player(client).set_preferred_format(PCM, AudioCodec.PCM)
        return client, sink


async def controls(a, b, sa, sb):
    ga, gb = player(a), player(b)
    gr = a.group.group_role("player")
    ga.set_player_volume(20)
    await wait_for(
        lambda: (ga.volume, gb.volume) == (20, 10) and "volume 20" in sa.events,
        "individual volume 20/10",
    )
    gb.set_player_mute(True)
    await wait_for(
        lambda: (ga.muted, gb.muted) == (False, True) and "mute true" in sb.events,
        "individual mute",
    )
    gr.set_group_muted(True)
    await wait_for(
        lambda: ga.muted and gb.muted and "mute true" in sa.events, "group mute"
    )
    gr.set_group_volume(25)
    await wait_for(
        lambda: (
            (ga.volume, gb.volume) == (30, 20)
            and "volume 30" in sa.events
            and "volume 20" in sb.events
            and ga.muted
            and gb.muted
        ),
        "group volume 30/20, both stay muted",
    )
    gr.set_group_muted(False)
    await wait_for(
        lambda: (
            not ga.muted
            and not gb.muted
            and sa.events[-1:] == sb.events[-1:] == ["mute false"]
        ),
        "group unmute",
    )


async def membership(srv, g, b, sa, sb):
    stream = g.start_stream()
    stream.prepare_audio(RAW, PCM)
    ts = await stream.commit_audio(play_start_us=srv.clock.now_us() + 1600000)

    await wait_for(
        lambda: frames(sa.chunks) >= 9600 and frames(sb.chunks) >= 9600,
        "both sinks received fixture",
    )
    assert (
        sa.chunks == sb.chunks and frames(sa.chunks) == 9600 and sa.chunks[0][0] == ts
    )
    expected_samples = [sample << 16 for (sample,) in struct.iter_unpack("<h", RAW)]
    assert [s for _, samples in sa.chunks for s in samples] == expected_samples
    print("ok equal timestamps and samples for 9600 frames")
    await g.remove_client(b)
    await wait_for(
        lambda: "end" in sb.events and b.group is not g and "end" not in sa.events,
        "B ended, A remained",
    )
    n = len(sb.chunks)
    stream.prepare_audio(RAW, PCM)
    await stream.commit_audio()
    await wait_for(lambda: frames(sa.chunks) == 19200, "A continued")
    assert len(sb.chunks) == n
    await g.add_client(b)
    stream.prepare_audio(RAW, PCM)
    last = await stream.commit_audio()
    await wait_for(
        lambda: frames(sa.chunks) == 28800 and any(t >= last for t, _ in sb.chunks),
        "B rejoined active stream",
    )
    expected = [(t, d) for t, d in sa.chunks if t >= last]
    await wait_for(
        lambda: sb.chunks[-1][0] == sa.chunks[-1][0], "rejoined through final chunk"
    )
    assert [(t, d) for t, d in sb.chunks[n:] if t >= last] == expected
    print(
        "ok matching post-rejoin tail",
        sum(len(d) // 2 for t, d in expected),
        "frames",
    )
    g.stop_stream()
    await wait_for(
        lambda: "end" in sa.events and sb.events.count("end") == 2, "both ended"
    )


async def late_join(srv, g, b, sa, sb):
    """Join after the server playhead has passed the first chunk."""
    await g.remove_client(b)
    before = len(sb.chunks)
    late = g.start_stream()
    late.prepare_audio(RAW * 8, PCM)
    t0 = await late.commit_audio(play_start_us=srv.clock.now_us() + 800000)
    await asyncio.sleep(max(0, (t0 + 150000 - srv.clock.now_us()) / 1e6))
    join_time = srv.clock.now_us()
    assert t0 < join_time < t0 + 1600000
    await g.add_client(b)
    late.prepare_audio(RAW * 5, PCM)
    t1 = await late.commit_audio()
    await wait_for(
        lambda: (
            len(sb.chunks) > before
            and sa.chunks[-1][0] == sb.chunks[-1][0]
            and sa.chunks[-1][0] >= t1 + 950000
        ),
        "late join caught up",
    )
    recent = sb.chunks[before:]
    assert recent[0][0] >= join_time
    assert recent == sa.chunks[-len(recent) :]
    print("ok future timestamps and matching samples after late join")
    g.stop_stream()
    await wait_for(
        lambda: sa.events.count("end") == 2 and sb.events.count("end") == 3,
        "late stream ended",
    )


async def resample(g, sa, sb):
    raw44 = (DATA / "44k_16bit_stereo_b576.expected.raw").read_bytes()
    src = AudioFormat(sample_rate=44100, channels=2, bit_depth=16)
    mixed = g.start_stream()
    ai, bi = len(sa.chunks), len(sb.chunks)
    mixed.prepare_audio(raw44, src)
    await mixed.commit_audio()
    await mixed.flush_audio()

    await wait_for(
        lambda: min(frames(sa.chunks[ai:]), frames(sb.chunks[bi:])) >= 9600,
        "44.1 kHz source to 48 kHz players",
    )
    assert sa.chunks[ai:] == sb.chunks[bi:] and frames(sa.chunks[ai:]) == 9600
    assert any(v for _, data in sa.chunks[ai:] for v in data)
    for sink in (sa, sb):
        starts = [event for event in sink.events if event.startswith("start ")]
        assert starts and set(starts) == {"start pcm 48000 2 16"}
    print("ok matching 9600 resampled frames")
    g.stop_stream()
    await wait_for(
        lambda: sa.events.count("end") == 3 and sb.events.count("end") == 4,
        "resampled stream ended",
    )


async def group(lab):
    a, sa = await lab.start("A")
    b, sb = await lab.start("B")
    g = a.group
    await g.add_client(b)
    await wait_for(lambda: b.group is g and len(g.clients) == 2, "two members")
    await controls(a, b, sa, sb)
    await membership(lab.server, g, b, sa, sb)
    await late_join(lab.server, g, b, sa, sb)
    await resample(g, sa, sb)

    old = b.client_id
    await sb.stop()
    await wait_for(lambda: not b.is_connected, "B disconnected")
    c, sc = await lab.start("B", old)
    player(c).set_player_volume(12)
    await wait_for(
        lambda: player(c).volume == 12 and "volume 12" in sc.events,
        "fresh process accepted control",
    )
    await lab.server.revoke_unpaired(c.client_id)
    await wait_for(
        lambda: not player(c) and player(a),
        "B guest access revoked, A still active",
    )


async def cutoff(lab):
    """All frames are still pending when a partial clear replaces the last 400 ms."""
    a, sa = await lab.start("A")
    stream = a.group.start_stream()
    stream.prepare_audio(RAW * 3, PCM)
    first = await stream.commit_audio(
        play_start_us=lab.server.clock.now_us() + 2_500_000
    )
    await wait_for(lambda: frames(sa.pending) == 28_800, "queued 600 ms of audio")
    boundary = first + 200_000
    prefix = [(t, d) for t, d in sa.pending if t < boundary]
    assert frames(prefix) == 9_600 and any(t == boundary for t, _ in sa.pending)
    clears = sa.events.count("clear")
    assert await stream.clear_from(boundary)
    await wait_for(lambda: sa.events.count("clear") > clears, "clear reached output")
    # Replace the old non-silent tail with zeros so stale samples cannot pass.
    stream.prepare_audio(bytes(len(RAW) * 2), PCM)
    assert await stream.commit_audio() == boundary

    def replacements():
        return [(t, d) for t, d in sa.pending if t >= boundary]

    await wait_for(lambda: frames(replacements()) >= 19_200, "received replacement")
    assert lab.server.clock.now_us() < first
    tail = replacements()
    assert tail[0][0] == boundary and frames(tail) == 19_200
    assert all(sample == 0 for _, samples in tail for sample in samples)
    kept = [(t, d) for t, d in sa.pending if t < boundary]
    assert kept == prefix, f"Retained {frames(kept)} of 9600 prefix frames (issue #3)"
    assert sa.pending == prefix + tail
    a.group.stop_stream()


async def exercise(binary, root, suite):
    server = SendspinServer(
        loop=asyncio.get_running_loop(),
        identity=Identity.generate(),
        server_name="silent-test",
        pairing_store=InMemoryServerPairingStore(),
        allow_noncompliant_clients=True,
    )
    app = web.Application()
    app.router.add_get(server.API_PATH, server.on_client_connect)
    async with TestServer(app, host="127.0.0.1") as http:
        try:
            async with asyncio.TaskGroup() as readers, AsyncExitStack() as children:
                lab = Lab(binary, root, server, http.port, readers, children)
                await suite(lab)
        finally:
            await server.close()


def main():
    if not __debug__:
        raise RuntimeError("The silent suite requires enabled Python assertions")
    # Compatibility warnings include disposable client IDs. Keep errors visible.
    logging.getLogger("aiosendspin").setLevel(logging.ERROR)
    suites = {"group": group, "cutoff": cutoff}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=suites)
    args = parser.parse_args()
    binary = build_player()
    start = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="silent-players-") as scratch:
        asyncio.run(
            asyncio.wait_for(exercise(binary, Path(scratch), suites[args.suite]), 25)
        )
    print(f"PASS {args.suite} in {time.monotonic() - start:.2f}s")


if __name__ == "__main__":
    main()
