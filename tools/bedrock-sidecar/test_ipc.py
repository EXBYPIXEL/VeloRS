#!/usr/bin/env python3
"""Drive the bedrock-sidecar over its stdin/stdout IPC and print real numbers.

Usage: test_ipc.py [path-to-bedrock-sidecar] [seed]
Exits non-zero on any protocol violation.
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
        assert len(b) == n, "short payload"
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
        n = self.u16()
        return self.take(n).decode()
    def s32(self):
        n = self.u32()
        return self.take(n).decode()
    def done(self):
        assert self.pos == len(self.buf), f"{len(self.buf)-self.pos} trailing bytes"


def unpack_indices(rd, bits):
    if bits == 0:
        return [0] * 4096
    raw = rd.take((4096 * bits + 7) // 8)
    out = []
    mask = (1 << bits) - 1
    for i in range(4096):
        bit = i * bits
        byte = bit >> 3
        shift = bit & 7
        v = raw[byte] >> shift
        if shift + bits > 8:
            v |= raw[byte + 1] << (8 - shift)
        if shift + bits > 16:
            v |= raw[byte + 2] << (16 - shift)
        out.append(v & mask)
    return out


class Sidecar:
    def __init__(self):
        self.p = subprocess.Popen([BIN], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE)
        self.next_id = 1

    def call(self, payload):
        self.p.stdin.write(struct.pack("<I", len(payload)) + payload)
        self.p.stdin.flush()
        hdr = self.p.stdout.read(4)
        assert len(hdr) == 4, "sidecar closed stdout (crash?)"
        (n,) = struct.unpack("<I", hdr)
        body = self.p.stdout.read(n)
        assert len(body) == n
        return body

    def request(self, typ, extra=b""):
        rid = self.next_id
        self.next_id += 1
        body = self.call(bytes([typ]) + struct.pack("<I", rid) + extra)
        rd = Reader(body)
        rtyp = rd.u8()
        rrid = rd.u32()
        assert rrid == rid, (rrid, rid)
        if rtyp == 0xFF:
            raise RuntimeError("sidecar error: " + rd.s32())
        return rtyp, rd

    def close(self):
        self.p.stdin.write(struct.pack("<I", 5) + bytes([4]) + struct.pack("<I", 0))
        self.p.stdin.flush()
        rc = self.p.wait(timeout=10)
        assert rc == 0, f"exit code {rc}"


def main():
    sc = Sidecar()
    t0 = time.time()
    typ, rd = sc.request(0x01)
    assert typ == 0x81
    proto = rd.u16(); ver = rd.s(); commit = rd.s()
    states = rd.u32(); names = rd.u32(); biomes = rd.u32()
    rd.done()
    print(f"hello: protocol={proto} bedrock_game={ver} commit={commit[:12]} "
          f"states={states} names={names} biomes={biomes} startup+hello={time.time()-t0:.2f}s")

    typ, rd = sc.request(0x03)
    assert typ == 0x83
    n = rd.u32()
    hash_name = {}
    defaults = 0
    for _ in range(n):
        h = rd.i32(); name = rd.s(); is_def = rd.u8(); pc = rd.u8()
        defaults += is_def
        for _ in range(pc):
            rd.s(); tag = rd.u8()
            if tag == 1: rd.u8()
            elif tag == 3: rd.i32()
            elif tag == 8: rd.s()
            else: raise AssertionError(tag)
        hash_name[h] = name
    nb = rd.u32()
    biome_names = {}
    for _ in range(nb):
        bid = rd.u32(); biome_names[bid] = rd.s()
    rd.done()
    print(f"registry: {n} states, {defaults} defaults, {nb} biomes, "
          f"unique hashes={len(hash_name)}")
    air = [h for h, nm in hash_name.items() if nm == "minecraft:air"]
    assert len(air) == 1
    air = air[0]

    for dim, dname in [(0, "overworld"), (1, "nether"), (2, "end")]:
        for (cx, cz) in [(0, 0), (3, -2)]:
            t0 = time.time()
            typ, rd = sc.request(0x02, bytes([dim]) + struct.pack("<qii", SEED, cx, cz))
            dt = time.time() - t0
            assert typ == 0x82
            rdim = rd.u8(); rcx = rd.i32(); rcz = rd.i32()
            min_y = rd.i16(); subs = rd.u8()
            assert (rdim, rcx, rcz) == (dim, cx, cz)
            solid = 0
            top_y = None
            block_counter = Counter()
            payload_blocks = 0
            for sub in range(subs):
                plen = rd.u16()
                palette = [rd.i32() for _ in range(plen)]
                bits = rd.u8()
                idx = unpack_indices(rd, bits)
                assert all(i < plen for i in idx)
                for entry, pi in enumerate(idx):
                    h = palette[pi]
                    if h != air:
                        solid += 1
                        block_counter[hash_name[h]] += 1
                        y = min_y + sub * 16 + (entry & 15)
                        if top_y is None or y > top_y:
                            top_y = y
            biome_counter = Counter()
            for sub in range(subs):
                plen = rd.u16()
                palette = [rd.u16() for _ in range(plen)]
                bits = rd.u8()
                idx = unpack_indices(rd, bits)
                for pi in idx:
                    biome_counter[biome_names[palette[pi]]] += 1
            wlen = rd.u32()
            water = rd.take(wlen)
            waterlogged = sum(bin(b).count("1") for b in water)
            be_count = rd.u32()
            loot_bes = 0
            for _ in range(be_count):
                rd.i32(); rd.i32(); rd.i32()
                loot = rd.s(); has_seed = rd.u8(); rd.i64()
                data = json.loads(rd.s32())
                if loot:
                    loot_bes += 1
                    assert has_seed or "LootTableSeed" not in data
            ent_count = rd.u32()
            ent_ids = Counter()
            for _ in range(ent_count):
                rd.f64(); rd.f64(); rd.f64(); rd.f32(); rd.f32()
                ent_ids[rd.s()] += 1
                rd.s(); rd.u8(); rd.s(); rd.i32(); rd.s()
                nbt = rd.s32()
                if nbt:
                    json.loads(nbt)
            tick_count = rd.u32()
            for _ in range(tick_count):
                rd.i32(); rd.i32(); rd.i32()
                th = rd.i32(); rd.i32()
                assert th in hash_name
            rd.done()
            top_blocks = ", ".join(f"{k.replace('minecraft:','')}={v}"
                                   for k, v in block_counter.most_common(5))
            top_biomes = ", ".join(f"{k.replace('minecraft:','')}={v}"
                                   for k, v in biome_counter.most_common(3))
            print(f"{dname} chunk({cx},{cz}) seed={SEED}: {dt*1000:.0f}ms "
                  f"min_y={min_y} subs={subs} non_air={solid} top_y={top_y} "
                  f"waterlogged={waterlogged} BE={be_count}(loot {loot_bes}) "
                  f"entities={ent_count}{dict(ent_ids) if ent_ids else ''} ticks={tick_count}")
            print(f"    blocks: {top_blocks}")
            print(f"    biomes: {top_biomes}")

    # error path: bad dimension must come back as 0xFF, not a crash
    try:
        sc.request(0x02, bytes([9]) + struct.pack("<qii", SEED, 0, 0))
        raise AssertionError("bad dimension accepted")
    except RuntimeError as e:
        print("bad dimension correctly rejected:", e)

    # timing: 8x8 overworld batch through IPC
    t0 = time.time()
    for cx in range(-4, 4):
        for cz in range(-4, 4):
            typ, rd = sc.request(0x02, bytes([0]) + struct.pack("<qii", SEED, cx, cz))
            assert typ == 0x82
    dt = time.time() - t0
    print(f"overworld 8x8 batch via IPC: {dt:.2f}s = {dt*1000/64:.1f} ms/chunk")

    sc.close()
    print("OK")


if __name__ == "__main__":
    main()
