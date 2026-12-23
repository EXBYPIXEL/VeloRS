#!/usr/bin/env python3
"""Scan chunks through the sidecar IPC until block entities with loot
and entity spawn records are found in each dimension. Proves the
BE/entity/tick paths carry real data, not just empty lists.

Usage: scan_ipc.py [path-to-bedrock-sidecar] [seed]
"""
import json
import struct
import subprocess
import sys
import time
from collections import Counter

BIN = sys.argv[1] if len(sys.argv) > 1 else "./bedrock-sidecar"
SEED = int(sys.argv[2]) if len(sys.argv) > 2 else 12345


class Reader:
    def __init__(self, buf):
        self.buf = buf
        self.pos = 0

    def take(self, n):
        b = self.buf[self.pos:self.pos + n]
        assert len(b) == n
        self.pos += n
        return b

    def u8(self): return self.take(1)[0]
    def u16(self): return struct.unpack("<H", self.take(2))[0]
    def i16(self): return struct.unpack("<h", self.take(2))[0]
    def u32(self): return struct.unpack("<I", self.take(4))[0]
    def i32(self): return struct.unpack("<i", self.take(4))[0]
    def i64(self): return struct.unpack("<q", self.take(8))[0]
    def f32(self): return struct.unpack("<f", self.take(4))[0]
    def f64(self): return struct.unpack("<d", self.take(8))[0]
    def s(self):
        return self.take(self.u16()).decode()
    def s32(self):
        return self.take(self.u32()).decode()


def skip_layer(rd):
    plen = rd.u16()
    palette = [rd.i32() for _ in range(plen)]
    bits = rd.u8()
    if bits:
        rd.take((4096 * bits + 7) // 8)
    return palette


def skip_biome_layer(rd):
    plen = rd.u16()
    for _ in range(plen):
        rd.u16()
    bits = rd.u8()
    if bits:
        rd.take((4096 * bits + 7) // 8)


def parse_chunk(body):
    rd = Reader(body)
    assert rd.u8() == 0x82
    rd.u32()
    dim = rd.u8(); cx = rd.i32(); cz = rd.i32()
    rd.i16(); subs = rd.u8()
    for _ in range(subs):
        skip_layer(rd)
    for _ in range(subs):
        skip_biome_layer(rd)
    rd.take(rd.u32())  # water
    bes = []
    for _ in range(rd.u32()):
        x, y, z = rd.i32(), rd.i32(), rd.i32()
        loot = rd.s(); has_seed = rd.u8(); seed = rd.i64()
        data = json.loads(rd.s32())
        bes.append((x, y, z, loot, seed if has_seed else None, data))
    ents = []
    for _ in range(rd.u32()):
        x, y, z = rd.f64(), rd.f64(), rd.f64()
        rd.f32(); rd.f32()
        ident = rd.s(); event = rd.s(); persistent = rd.u8()
        source = rd.s(); one_in = rd.i32(); loot = rd.s(); nbt = rd.s32()
        ents.append((ident, x, y, z, event, persistent, source, one_in, loot, nbt))
    ticks = rd.u32()
    for _ in range(ticks):
        rd.i32(); rd.i32(); rd.i32(); rd.i32(); rd.i32()
    assert rd.pos == len(body), (rd.pos, len(body))
    return dim, cx, cz, bes, ents, ticks


class Pipelined:
    """Send many generate requests, read responses as they land."""

    def __init__(self):
        self.p = subprocess.Popen([BIN], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE)
        self.next_id = 1
        self.inflight = {}

    def send(self, dim, cx, cz):
        rid = self.next_id
        self.next_id += 1
        payload = bytes([2]) + struct.pack("<I", rid) + bytes([dim]) + \
            struct.pack("<qii", SEED, cx, cz)
        self.p.stdin.write(struct.pack("<I", len(payload)) + payload)
        self.inflight[rid] = (dim, cx, cz)

    def flush(self):
        self.p.stdin.flush()

    def recv(self):
        hdr = self.p.stdout.read(4)
        assert len(hdr) == 4, "sidecar closed stdout"
        (n,) = struct.unpack("<I", hdr)
        body = self.p.stdout.read(n)
        assert len(body) == n
        assert body[0] != 0xFF, body[5:].decode(errors="replace")
        rid = struct.unpack("<I", body[1:5])[0]
        self.inflight.pop(rid, None)
        return parse_chunk(body)

    def close(self):
        self.p.stdin.write(struct.pack("<I", 5) + bytes([4]) + struct.pack("<I", 0))
        self.p.stdin.flush()
        assert self.p.wait(timeout=10) == 0


def scan(sc, dim, name, radius, want_loot_be, want_entities, max_chunks):
    coords = [(cx, cz) for cx in range(-radius, radius + 1)
              for cz in range(-radius, radius + 1)]
    coords.sort(key=lambda c: max(abs(c[0]), abs(c[1])))
    coords = coords[:max_chunks]
    found_loot = found_ent = None
    scanned = 0
    total_be = total_ent = total_ticks = 0
    ent_kinds = Counter()
    t0 = time.time()
    idx = 0
    window = 8
    while idx < len(coords) and len(sc.inflight) < window:
        sc.send(dim, *coords[idx]); idx += 1
    sc.flush()
    while sc.inflight:
        d, cx, cz, bes, ents, ticks = sc.recv()
        scanned += 1
        total_be += len(bes); total_ent += len(ents); total_ticks += ticks
        for e in ents:
            ent_kinds[e[0]] += 1
        if found_loot is None:
            for be in bes:
                if be[3]:
                    found_loot = (cx, cz, be)
                    break
        if found_ent is None and ents:
            found_ent = (cx, cz, ents[0])
        if (not want_loot_be or found_loot) and (not want_entities or found_ent):
            # drain inflight so the next scan starts clean
            while sc.inflight:
                sc.recv()
            break
        if idx < len(coords):
            sc.send(dim, *coords[idx]); idx += 1
            sc.flush()
    dt = time.time() - t0
    print(f"{name}: scanned {scanned} chunks in {dt:.1f}s "
          f"({dt*1000/max(scanned,1):.0f} ms/chunk pipelined), "
          f"total BE={total_be} entities={total_ent} ticks={total_ticks}")
    if ent_kinds:
        print(f"    entity kinds: {dict(ent_kinds)}")
    if found_loot:
        cx, cz, be = found_loot
        print(f"    loot BE chunk({cx},{cz}) at {be[0]},{be[1]},{be[2]} "
              f"table={be[3]} seed={be[4]} data_keys={sorted(be[5].keys())}")
    elif want_loot_be:
        print("    loot BE: NOT FOUND in scan range")
    if found_ent:
        cx, cz, e = found_ent
        print(f"    entity chunk({cx},{cz}): {e[0]} at {e[1]:.1f},{e[2]:.1f},{e[3]:.1f} "
              f"event={e[4]!r} persistent={e[5]} source={e[6]!r} one_in={e[7]} loot={e[8]!r}")
    elif want_entities:
        print("    entities: NOT FOUND in scan range")
    return found_loot, found_ent


def main():
    sc = Pipelined()
    scan(sc, 0, "overworld", radius=16, want_loot_be=True,
         want_entities=True, max_chunks=1089)
    scan(sc, 1, "nether", radius=12, want_loot_be=True,
         want_entities=True, max_chunks=625)
    scan(sc, 2, "end", radius=8, want_loot_be=False,
         want_entities=True, max_chunks=289)
    sc.close()
    print("OK")


if __name__ == "__main__":
    main()
