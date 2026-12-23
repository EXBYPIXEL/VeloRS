//! End gateway placement + configured-exit store, live
//! from vendored Horizon. Production audit re-grep
//! 2026-12-16 (this lane, no cargo/phone run): the full
//! path below is wired in server.rs/dimensions.rs; the
//! remaining gaps are named at the end, not hidden.
//!
//! The 3x5x3 stamp is NOT reimplemented here: every cell
//! is written by Horizon's own
//! `horizon_world::worldgen::end_gateway::EndGatewayFeature::
//! place` (crates/horizon-world/src/worldgen/end_gateway.rs,
//! LGPL-3.0-or-later, see NOTICE.md), decoded through its
//! real `EndGatewayFeature::from_json(json,
//! &FeatureBlockBindings)` entry point. This module is
//! only the Bedrock boundary adapter: a minimal synthetic
//! Java registry (air/cave_air/void_air, which
//! `FeatureBlockBindings::new` requires, plus bedrock/
//! end_gateway, the only other names `from_json`
//! resolves) and a recording `FeatureWorld +
//! PlacementContext` world capturing Horizon's
//! `set_block` writes and its `configure_end_gateway`
//! call as Bedrock `((x, y, z), name)` cells + a
//! `ConfiguredExit`. Java state ids become the identical
//! Bedrock names (all three exist in Bedrock 1.21.50).
//! `end_gateway_placement` validates the result
//! fail-closed (45 distinct in-box cells, 12 bedrock /
//! 1 gateway at the centre / 32 air, configured exit
//! exactly as requested); a failed/vendored-changed
//! placement returns EMPTY cells + no exit, never a
//! partial stamp or a foreign exit. Callers treat empty
//! as "stamp nothing": dimensions generation guards the
//! centre, server `stamp_end_gateway` stamps only
//! `is_stampable()` placements (gap 5 closed 2026-12-16).
//!
//! PRODUCTION PATH (grep-verified callers, 2026-12-16):
//! * Ring cells: `dimensions::build_end_main_island_for_
//!   fight` generation overlay (only dragon-earned
//!   gateways, shape-guarded) via the `dimensions::
//!   end_gateway_cells` re-export; server
//!   `ensure_end_entities` (between-fights heal) and the
//!   dragon-death arm via `stamp_end_gateway(pos, None,
//!   false)`, which also clears any stale stored exit.
//! * Return gateway: server `travel_gateway` (and
//!   entity travel, gap 2), only for unconfigured
//!   main-island (1 <= r < 500) travel to the computed
//!   outer arrival, ensures the return gateway BEFORE
//!   teleport via `ensure_outer_return_gateway` ->
//!   `stamp_end_gateway(centre, Some((100, 50, 0)), true)`
//!   (spawn-platform feet, exact). Gap 4 closed
//!   2026-12-16 (unrun): an existing gateway within 16
//!   is adopted (correct exit untouched, missing exit
//!   configured store-only, different exit left alone);
//!   creation picks the nearest centre within 8 whose
//!   stamp box overwrites no edited block and no
//!   container, else stamps nothing.
//! * Store: `Game.end_gateway_exits: ConfiguredExitMap`;
//!   loaded in `Game::new` from `end-gateway-exits.bin`
//!   (missing = empty, rejected = log + empty, all-or-
//!   nothing), saved in `write_snapshot` inside the same
//!   snapshot-set generation as `block-edits.txt`.
//! * Send: `stamp_end_gateway` broadcasts
//!   `block_actor_data_packet_raw` when an exit is
//!   stored; `materialise_chunk` (both chunk-send paths
//!   append its packets right after the LevelChunk)
//!   first reconciles (`retain_live_gateways` against
//!   the live centre block), then sends one
//!   BlockActorData per `chunk_entries` entry. No-exit
//!   gateways send no bytes (absent = ray probe). The
//!   LevelChunk-tail route (`chunk_block_entity_tail`)
//!   has no production caller and is not needed today.
//! * Travel: `tick_portals` (players) ->
//!   `travel_gateway`, and `tick_gateway_entities`
//!   (mobs/items/projectiles/XP orbs, gap 2 closed
//!   2026-12-16 unrun, 100-tick per-entity cooldown,
//!   dragon/crystals/attached/vehicle excluded), both
//!   find the centre cell (feet/head/below scan), then
//!   the shared resolver runs
//!   `resolve_gateway_travel_checked`
//!   BEFORE any probe (stale centre pruned): `Exact`
//!   teleports to the stored feet target, `NearExit`
//!   surface-probes the stored exit column (fallback:
//!   the exit block, never a guessed Y), `Unconfigured`
//!   uses the radial `dimensions::end_gateway_exit`
//!   probe (outer r >= 500 returns to the spawn
//!   platform). One `gate_portal` -> optional return
//!   stamp -> `teleport` -> `fire_portal_after` ->
//!   `portal_cooldown = 100` sequence for every branch.
//!   Plugin position AND dimension retargets are
//!   honoured via `resolve_gateway_destination`
//!   (gap 8 closed 2026-12-16, unrun).
//!
//! EXIT STORE CONTRACT (this module owns the shapes):
//! * Codec: `ConfiguredExit::block_entity_nbt_bytes` /
//!   `from_block_entity_nbt_bytes` -- network NBT, id
//!   "EndGateway", x/y/z, isMovable, ExactTeleport byte,
//!   ExitPortal compound. Decode is strict: canonical
//!   varuints only, ExactTeleport in {0, 1}, no
//!   duplicate id/coords/ExactTeleport/ExitPortal,
//!   ExitPortal exactly x/y/z, no trailing bytes.
//!   `from_stored_bytes(pos, bytes)` also rejects an
//!   embedded pos != the key pos (no production caller;
//!   the snapshot codec is the live decode path).
//! * Store: key `(dimension, pos)`, dimension storage-
//!   side only. Only dims 0..=2 (overworld/nether/end)
//!   may be put: the reference map rejects a foreign
//!   dim, `persist_into` stores nothing for one, and
//!   `snapshot_bytes` drops one from a foreign store
//!   implementation instead of poisoning the whole
//!   snapshot into bytes restore would reject whole;
//!   duplicate `(dim, pos)` keys from such a store are
//!   likewise canonicalised to one deterministic entry.
//!   Restore still rejects a crafted foreign-dim entry
//!   (fail-closed, never half-loads). Default hooks (send/
//!   travel/reconcile/snapshot) are the contract; only
//!   the six storage primitives are implementor-supplied.
//! * Disk: `snapshot_bytes` / `restore_snapshot_bytes`
//!   (magic `BHGE`, version, count, entries sorted by
//!   `(dim, pos)`, length-prefixed block-entity NBT).
//!   Restore validates everything before touching the
//!   live store; any corruption rejects the WHOLE
//!   snapshot and leaves the store untouched.
//! * Stamp: `placement.persist_into(store, dim)` in the
//!   same edit batch as the cells. Exit-carrying
//!   stores/replaces; no-exit removes any stale entry at
//!   the centre; a configured pos that is not the unique
//!   gateway centre stores nothing and clears both.
//! * Removal: generic `World::set_block` writes whose
//!   old/new block is a gateway queue the centre;
//!   Game drains via `on_gateway_centre_replaced`
//!   before travel/materialise/snapshot (gap 1 closed
//!   2026-12-16, unrun); stamps clear their own centre
//!   after persisting. Reconcile + checked travel
//!   remain as backstops.
//!
//! REMAINING GAPS (outside this file unless noted;
//! cargo + EXBY phone test still owed for all of it --
//! nothing here is phone-proven or claimed vanilla):
//! 1. CLOSED 2026-12-16 (unrun): generic centre writes
//!    queue in World and drain through
//!    `on_gateway_centre_replaced` (above). Writes that
//!    bypass `World::set_block` entirely (generation
//!    overlay) are stamps, not generic writes.
//! 2. CLOSED 2026-12-16 (unrun): `tick_gateway_
//!    entities` teleports mobs/items/projectiles/XP
//!    orbs through the shared resolver (above).
//! 3. NBT wire shape is repo-asserted, not BDS/phone-
//!    captured: Bedrock `ExitPortal` compound here vs
//!    Java/Horizon `exit_portal` int-array + `Age` long
//!    (crates/horizon-world generator_decoration). If
//!    the client ignores it, travel still works (store-
//!    side) but the beam/exit render may not. Verify on
//!    phone/BDS before claiming the send path vanilla.
//! 4. CLOSED 2026-12-16 (unrun): return-gateway
//!    ensure searches/adopts first and never overwrites
//!    edited blocks or containers (above); exact
//!    vanilla search radii/position not BDS-proven.
//! 5. CLOSED 2026-12-16: server `stamp_end_gateway`
//!    stamps only `placement.is_stampable()`, persists
//!    via `persist_into_at(store, dim, pos)` (clears the
//!    stale centre exit on failure), and broadcasts only
//!    the returned entry. Unrun until next TEST.
//! 6. CLOSED 2026-12-16 (unrun): unreadable/rejected
//!    exits file is quarantined aside, never
//!    overwritten; missing still = empty.
//! 7. NearExit probing now searches expanding rings
//!    (radius <= 8, nearest safe column `top > 40`);
//!    not claimed vanilla-exact, BDS diff owed.
//! 8. CLOSED 2026-12-16 (unrun): `travel_gateway`
//!    feeds `gate_portal`'s whole verdict to
//!    `resolve_gateway_destination`, stamps only on
//!    `may_stamp_return_gateway`, routes same-dim to
//!    `teleport` and dimension-change to
//!    `change_dimension(..., 100)`, fires
//!    `fire_portal_after` with the gated dimension,
//!    and keeps explicit `portal_cooldown = 100`.

use std::collections::HashMap;

use horizon_world::registry::BlockStateId;
use horizon_world::worldgen::end_gateway::{
    EndGatewayFeature, bedrock_gateway_cell, bedrock_stamp_fits,
};
use horizon_world::worldgen::feature::FeatureWorld;
use horizon_world::worldgen::placement::{
    PlacementContext, PlacementQueryError,
};

/// Synthetic-registry state ids, in build order below. A
/// test pins each to the registry's own default-state
/// lookup, so a reordered registry fails loudly instead of
/// silently stamping the wrong block.
const AIR: BlockStateId = BlockStateId(0);
const CAVE_AIR: BlockStateId = BlockStateId(1);
const VOID_AIR: BlockStateId = BlockStateId(2);
const BEDROCK: BlockStateId = BlockStateId(3);
const GATEWAY: BlockStateId = BlockStateId(4);

/// What one Horizon gateway placement produced: the cells
/// to stamp, in Horizon's write order, and the exit
/// configuration Horizon asked the world to store, if the
/// feature was configured with one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndGatewayPlacement {
    /// `((x, y, z), bedrock_block_name)` for all 45 cells
    /// of the 3x5x3 box around the gateway centre.
    pub cells: Vec<((i32, i32, i32), &'static str)>,
    /// `(gateway_pos, exit_pos, exact)` from Horizon's
    /// `configure_end_gateway` call; `None` when the
    /// feature has no configured exit (the dragon-fight
    /// ring gateways). Persist via `persist_into` (see
    /// the module header's EXIT PERSISTENCE contract).
    pub configured_exit: Option<((i32, i32, i32), (i32, i32, i32), bool)>,
}


/// One configured gateway exit, as Horizon reported it.
/// Owns its Bedrock block-entity persistence codec so the
/// server lane only stores bytes keyed by `pos` and decodes
/// on travel -- no exit shape is re-derived there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfiguredExit {
    pub pos: (i32, i32, i32),
    pub exit: (i32, i32, i32),
    pub exact: bool,
}

/// Read one canonical (minimal-length) unsigned LEB128
/// varuint at `*i`, advancing it. Overlong encodings, a
/// continuation past 64 bits, and bits above bit 63 are
/// rejected: stored bytes this module did not write must
/// not alias a value it did (pass6: the previous reader
/// accepted overlong forms and silently truncated a
/// 10th byte's high bits).
fn read_canonical_varuint(b: &[u8], i: &mut usize) -> Option<u64> {
    let (mut v, mut shift) = (0u64, 0u32);
    loop {
        let byte = *b.get(*i)?;
        *i += 1;
        if shift == 63 && byte > 1 {
            return None;
        }
        v |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            // Minimal form: a multi-byte encoding's final
            // (most significant) group is never zero.
            if shift > 0 && byte == 0 {
                return None;
            }
            return Some(v);
        }
        shift += 7;
        if shift > 63 {
            return None;
        }
    }
}

impl ConfiguredExit {
    /// Feet target when `exact` (vanilla teleports to the
    /// bottom centre of the exit block). `None` for
    /// non-exact: vanilla searches for a safe surface near
    /// the exit, which needs world access -- caller falls
    /// through to its position probe, never a guessed Y.
    pub fn exact_travel_target(&self) -> Option<(f32, f32, f32)> {
        self.exact.then_some((
            self.exit.0 as f32 + 0.5,
            self.exit.1 as f32,
            self.exit.2 as f32 + 0.5,
        ))
    }

    /// Network-NBT block-entity bytes (root compound, empty
    /// root name; zigzag-varint ints, varuint string
    /// lengths -- the packets.rs encoding).
    pub fn block_entity_nbt_bytes(&self) -> Vec<u8> {
        fn varuint(out: &mut Vec<u8>, mut v: u64) {
            loop {
                let b = (v & 0x7f) as u8;
                v >>= 7;
                out.push(if v == 0 { b } else { b | 0x80 });
                if v == 0 { break; }
            }
        }
        fn name(out: &mut Vec<u8>, n: &str) {
            varuint(out, n.len() as u64);
            out.extend_from_slice(n.as_bytes());
        }
        fn int(out: &mut Vec<u8>, n: &str, v: i32) {
            out.push(3); name(out, n);
            varuint(out, ((v << 1) ^ (v >> 31)) as u32 as u64);
        }
        let mut out = Vec::with_capacity(64);
        out.push(10); name(&mut out, "");
        out.push(8); name(&mut out, "id");
        name(&mut out, "EndGateway");
        int(&mut out, "x", self.pos.0);
        int(&mut out, "y", self.pos.1);
        int(&mut out, "z", self.pos.2);
        out.push(1); name(&mut out, "isMovable"); out.push(1);
        out.push(1); name(&mut out, "ExactTeleport");
        out.push(self.exact as u8);
        out.push(10); name(&mut out, "ExitPortal");
        int(&mut out, "x", self.exit.0);
        int(&mut out, "y", self.exit.1);
        int(&mut out, "z", self.exit.2);
        out.push(0); // ExitPortal end
        out.push(0); // root end
        out
    }

    /// Inverse of `block_entity_nbt_bytes`. Strict: wrong
    /// id, missing ExitPortal/ExactTeleport/coords, unknown
    /// tag, duplicate id/coords/ExactTeleport/ExitPortal,
    /// an ExactTeleport byte outside {0, 1}, an ExitPortal
    /// carrying anything but x/y/z, a non-canonical
    /// varuint, or trailing bytes all yield `None` (caller
    /// then uses its position probe, never a half-read or
    /// last-duplicate-wins exit). Unknown root fields with
    /// a known tag type are tolerated (isMovable today).
    pub fn from_block_entity_nbt_bytes(bytes: &[u8]) -> Option<Self> {
        struct R<'a> { b: &'a [u8], i: usize }
        impl R<'_> {
            fn u8(&mut self) -> Option<u8> {
                let v = *self.b.get(self.i)?; self.i += 1; Some(v)
            }
            fn varuint(&mut self) -> Option<u64> {
                read_canonical_varuint(self.b, &mut self.i)
            }
            fn name(&mut self) -> Option<String> {
                let len = usize::try_from(self.varuint()?).ok()?;
                let end = self.i.checked_add(len)?;
                let s = std::str::from_utf8(self.b.get(self.i..end)?)
                    .ok()?.to_owned();
                self.i = end;
                Some(s)
            }
            fn int(&mut self) -> Option<i32> {
                let v = u32::try_from(self.varuint()?).ok()?;
                Some(((v >> 1) as i32) ^ -((v & 1) as i32))
            }
        }
        // Read one compound body into (id, coords, exact,
        // exit). Strict per the fn doc: duplicates of
        // id/coords/ExactTeleport/ExitPortal, known names
        // under the wrong tag, and an ExactTeleport byte
        // outside {0, 1} all reject; inside ExitPortal
        // body anything but exactly int x/y/z rejects.
        // Unknown root fields with a known tag are skipped.
        fn compound(
            r: &mut R, depth: u8, strict: bool,
        ) -> Option<(Option<String>, [Option<i32>; 3],
                      Option<bool>, Option<(i32, i32, i32)>)> {
            if depth > 2 { return None; }
            let (mut id, mut xyz, mut exact, mut exit) =
                (None, [None; 3], None, None);
            loop {
                match r.u8()? {
                    0 => return Some((id, xyz, exact, exit)),
                    1 => { let n = r.name()?; let v = r.u8()?;
                           if strict { return None; }
                           match n.as_str() {
                               "ExactTeleport" => {
                                   if exact.is_some() || v > 1 {
                                       return None;
                                   }
                                   exact = Some(v == 1);
                               }
                               "id" | "x" | "y" | "z"
                               | "ExitPortal" => return None,
                               _ => {}
                           } }
                    3 => { let n = r.name()?; let v = r.int()?;
                           match n.as_str() {
                               "x" | "y" | "z" => {
                                   let slot = &mut xyz[match
                                       n.as_str() {
                                       "x" => 0, "y" => 1,
                                       _ => 2,
                                   }];
                                   if slot.is_some() {
                                       return None;
                                   }
                                   *slot = Some(v);
                               }
                               _ if strict => return None,
                               "id" | "ExactTeleport"
                               | "ExitPortal" => return None,
                               _ => {}
                           } }
                    8 => { let n = r.name()?; let v = r.name()?;
                           if strict { return None; }
                           match n.as_str() {
                               "id" => {
                                   if id.is_some() {
                                       return None;
                                   }
                                   id = Some(v);
                               }
                               "x" | "y" | "z"
                               | "ExactTeleport"
                               | "ExitPortal" => return None,
                               _ => {}
                           } }
                    10 => { let n = r.name()?;
                            if strict { return None; }
                            // Only ExitPortal's body is
                            // strict (exactly int x/y/z);
                            // unknown compounds parse
                            // leniently, depth-capped so
                            // crafted nesting cannot
                            // recurse without bound.
                            let (_, sub, _, _) = compound(
                                r,
                                depth + 1,
                                n == "ExitPortal",
                            )?;
                            match n.as_str() {
                                "ExitPortal" => {
                                    if exit.is_some() {
                                        return None;
                                    }
                                    exit = Some((sub[0]?,
                                                 sub[1]?,
                                                 sub[2]?));
                                }
                                "id" | "x" | "y" | "z"
                                | "ExactTeleport" =>
                                    return None,
                                _ => {}
                            } }
                    _ => return None,
                }
            }
        }
        let mut r = R { b: bytes, i: 0 };
        if r.u8()? != 10 || !r.name()?.is_empty() { return None; }
        let (id, xyz, exact, exit) = compound(&mut r, 0, false)?;
        if r.i != bytes.len() || id.as_deref() != Some("EndGateway") {
            return None;
        }
        Some(Self {
            pos: (xyz[0]?, xyz[1]?, xyz[2]?),
            exit: exit?,
            exact: exact?,
        })
    }
}

impl ConfiguredExit {
    /// Decode stored bytes for key `pos`, rejecting bytes
    /// whose embedded pos differs (stale/misfiled BE tail):
    /// a mismatch must probe, never teleport by a foreign
    /// gateway's exit.
    pub fn from_stored_bytes(
        pos: (i32, i32, i32),
        bytes: &[u8],
    ) -> Option<Self> {
        Self::from_block_entity_nbt_bytes(bytes)
            .filter(|c| c.pos == pos)
    }
}

/// Persistence hook contract (module header, EXIT
/// PERSISTENCE). Key is `(dimension, gateway pos)`; the
/// dimension never enters the NBT bytes. Implementors may
/// be the reference `ConfiguredExitMap` or a disk-backed
/// store persisting `snapshot_bytes` as opaque bytes;
/// the default hooks below (send / travel / reconcile /
/// snapshot) are the contract, only the six storage
/// primitives are implementor-supplied.
pub trait ConfiguredExitStore {
    /// Store/replace the exit at `(dim, exit.pos)`;
    /// returns the replaced entry, if any. Only dims
    /// 0..=2 may be put (module header, Store):
    /// implementors must reject a foreign dim (store
    /// nothing, return `None`) so it can never poison
    /// the whole snapshot into unrestorable bytes.
    fn put(
        &mut self,
        dim: i32,
        exit: ConfiguredExit,
    ) -> Option<ConfiguredExit>;
    fn get(
        &self,
        dim: i32,
        pos: (i32, i32, i32),
    ) -> Option<ConfiguredExit>;
    fn remove(
        &mut self,
        dim: i32,
        pos: (i32, i32, i32),
    ) -> Option<ConfiguredExit>;
    /// All entries in `dim`, any order (callers that emit
    /// bytes sort; see `chunk_block_entity_tail`).
    fn entries(&self, dim: i32) -> Vec<ConfiguredExit>;
    /// Every entry, every dimension, any order. The disk
    /// snapshot sorts; implementors must not filter.
    fn all_entries(&self) -> Vec<(i32, ConfiguredExit)>;
    /// Drop every entry (snapshot restore replaces all).
    fn clear(&mut self);

    /// Gateway centre broken/replaced: drop its exit so a
    /// later gateway at the same pos starts unconfigured.
    fn on_gateway_removed(
        &mut self,
        dim: i32,
        pos: (i32, i32, i32),
    ) -> Option<ConfiguredExit> {
        self.remove(dim, pos)
    }

    /// BlockActorData NBT for one gateway, if configured.
    fn block_entity_nbt(
        &self,
        dim: i32,
        pos: (i32, i32, i32),
    ) -> Option<Vec<u8>> {
        self.get(dim, pos)
            .map(|c| c.block_entity_nbt_bytes())
    }

    /// This chunk's entries in `dim`, sorted by pos
    /// (send hook: one BlockActorData per entry).
    /// Negative coords floor-divide (`div_euclid`).
    fn chunk_entries(
        &self,
        dim: i32,
        cx: i32,
        cz: i32,
    ) -> Vec<ConfiguredExit> {
        let mut hits: Vec<ConfiguredExit> = self
            .entries(dim)
            .into_iter()
            .filter(|c| {
                c.pos.0.div_euclid(16) == cx
                    && c.pos.2.div_euclid(16) == cz
            })
            .collect();
        hits.sort_by_key(|c| c.pos);
        hits
    }

    /// Chunk BE-tail bytes for gateways in chunk
    /// `(cx, cz)` of `dim`, sorted by pos so the tail is
    /// byte-stable regardless of map iteration order.
    /// Negative coords floor-divide (`div_euclid`).
    fn chunk_block_entity_tail(
        &self,
        dim: i32,
        cx: i32,
        cz: i32,
    ) -> Vec<u8> {
        self.chunk_entries(dim, cx, cz)
            .iter()
            .flat_map(|c| c.block_entity_nbt_bytes())
            .collect()
    }

    /// Generic centre-block write that is not a placement
    /// stamp (setblock / break / replace, even gateway ->
    /// gateway): the new block has no configured exit, so
    /// any stored one is stale. Placement stamps call
    /// `persist_into` after their cells instead.
    fn on_gateway_centre_replaced(
        &mut self,
        dim: i32,
        pos: (i32, i32, i32),
    ) -> Option<ConfiguredExit> {
        self.remove(dim, pos)
    }

    /// Reconcile hook: drop this chunk's entries whose
    /// centre block is no longer a gateway (a removal
    /// path missed `on_gateway_removed`, or the snapshot
    /// predates the edit). Returns how many were dropped;
    /// other chunks and dimensions are untouched, and
    /// `is_live_gateway` is only asked about this chunk.
    fn retain_live_gateways(
        &mut self,
        dim: i32,
        cx: i32,
        cz: i32,
        mut is_live_gateway: impl FnMut((i32, i32, i32)) -> bool,
    ) -> usize {
        let stale: Vec<(i32, i32, i32)> = self
            .entries(dim)
            .into_iter()
            .map(|c| c.pos)
            .filter(|pos| {
                pos.0.div_euclid(16) == cx
                    && pos.2.div_euclid(16) == cz
                    && !is_live_gateway(*pos)
            })
            .collect();
        let dropped = stale.len();
        for pos in stale {
            self.remove(dim, pos);
        }
        dropped
    }

    /// Whole-store disk snapshot (module header, Disk
    /// hook): deterministic regardless of insertion or
    /// map iteration order, so an unchanged store writes
    /// byte-identical snapshots.
    fn snapshot_bytes(&self) -> Vec<u8> {
        fn varuint(out: &mut Vec<u8>, mut v: u64) {
            loop {
                let b = (v & 0x7f) as u8;
                v >>= 7;
                out.push(if v == 0 { b } else { b | 0x80 });
                if v == 0 {
                    break;
                }
            }
        }
        // A foreign-dim entry (only a non-conforming
        // store implementation can hold one; the
        // reference map rejects it at put) is dropped
        // here rather than written into bytes restore
        // would reject whole, losing every valid exit.
        // Duplicate `(dim, pos)` keys from such a store
        // would poison it the same way (restore demands
        // strictly increasing keys): sort by the full
        // entry and keep one canonical duplicate, so
        // the bytes are deterministic regardless of the
        // store's iteration order.
        let mut all: Vec<(i32, ConfiguredExit)> = self
            .all_entries()
            .into_iter()
            .filter(|(dim, _)| valid_dim(*dim))
            .collect();
        all.sort_by_key(|(dim, c)| (*dim, c.pos, c.exit, c.exact));
        all.dedup_by(|a, b| a.0 == b.0 && a.1.pos == b.1.pos);
        let mut out = Vec::with_capacity(16 + all.len() * 48);
        out.extend_from_slice(SNAPSHOT_MAGIC);
        out.push(SNAPSHOT_VERSION);
        varuint(&mut out, all.len() as u64);
        for (dim, exit) in all {
            varuint(
                &mut out,
                ((dim << 1) ^ (dim >> 31)) as u32 as u64,
            );
            let nbt = exit.block_entity_nbt_bytes();
            varuint(&mut out, nbt.len() as u64);
            out.extend_from_slice(&nbt);
        }
        out
    }

    /// Inverse of `snapshot_bytes`, all-or-nothing: the
    /// snapshot is fully parsed and validated (magic,
    /// version, strictly increasing `(dim, pos)` keys --
    /// duplicates rejected, every entry decoding through
    /// the block-entity codec, no trailing bytes) BEFORE
    /// the live store is touched. `false` = rejected,
    /// store unchanged; the caller logs and continues
    /// with whatever it already had (empty on load).
    fn restore_snapshot_bytes(&mut self, bytes: &[u8]) -> bool {
        struct R<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl R<'_> {
            fn varuint(&mut self) -> Option<u64> {
                read_canonical_varuint(self.b, &mut self.i)
            }
            fn take(&mut self, len: usize) -> Option<&[u8]> {
                let end = self.i.checked_add(len)?;
                let slice = self.b.get(self.i..end)?;
                self.i = end;
                Some(slice)
            }
        }
        let mut r = R { b: bytes, i: 0 };
        let parsed = (|| {
            if r.take(SNAPSHOT_MAGIC.len())? != SNAPSHOT_MAGIC
                || r.take(1)? != [SNAPSHOT_VERSION]
            {
                return None;
            }
            let count = usize::try_from(r.varuint()?).ok()?;
            // Each entry needs >= 2 framing bytes; a count
            // the remaining bytes cannot hold is corrupt,
            // and must not drive a huge allocation.
            if count > bytes.len() {
                return None;
            }
            let mut entries = Vec::with_capacity(count);
            let mut prev: Option<(i32, (i32, i32, i32))> = None;
            for _ in 0..count {
                let raw = u32::try_from(r.varuint()?).ok()?;
                let dim = ((raw >> 1) as i32) ^ -((raw & 1) as i32);
                // Only the server's three dimensions exist;
                // a foreign dim is a corrupt snapshot, not
                // an entry travel could ever consult.
                if !valid_dim(dim) {
                    return None;
                }
                let len = usize::try_from(r.varuint()?).ok()?;
                let exit = ConfiguredExit::
                    from_block_entity_nbt_bytes(r.take(len)?)?;
                let key = (dim, exit.pos);
                if prev.is_some_and(|p| key <= p) {
                    return None;
                }
                prev = Some(key);
                entries.push((dim, exit));
            }
            (r.i == bytes.len()).then_some(entries)
        })();
        match parsed {
            Some(entries) => {
                self.clear();
                for (dim, exit) in entries {
                    self.put(dim, exit);
                }
                true
            }
            None => false,
        }
    }
}

/// The server's three dimensions (overworld/nether/end,
/// `dimensions::DIM_*` values); no other dim may hold a
/// configured exit (module header, Store).
const fn valid_dim(dim: i32) -> bool {
    matches!(dim, 0..=2)
}

/// Snapshot framing owned by this module (Disk hook).
const SNAPSHOT_MAGIC: &[u8] = b"BHGE";
const SNAPSHOT_VERSION: u8 = 1;

/// Reference in-memory `ConfiguredExitStore`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfiguredExitMap {
    map: HashMap<(i32, (i32, i32, i32)), ConfiguredExit>,
}

impl ConfiguredExitMap {
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

impl ConfiguredExitStore for ConfiguredExitMap {
    fn put(
        &mut self,
        dim: i32,
        exit: ConfiguredExit,
    ) -> Option<ConfiguredExit> {
        if !valid_dim(dim) {
            return None;
        }
        self.map.insert((dim, exit.pos), exit)
    }
    fn get(
        &self,
        dim: i32,
        pos: (i32, i32, i32),
    ) -> Option<ConfiguredExit> {
        self.map.get(&(dim, pos)).copied()
    }
    fn remove(
        &mut self,
        dim: i32,
        pos: (i32, i32, i32),
    ) -> Option<ConfiguredExit> {
        self.map.remove(&(dim, pos))
    }
    fn entries(&self, dim: i32) -> Vec<ConfiguredExit> {
        self.map
            .iter()
            .filter(|((d, _), _)| *d == dim)
            .map(|(_, c)| *c)
            .collect()
    }
    fn all_entries(&self) -> Vec<(i32, ConfiguredExit)> {
        self.map
            .iter()
            .map(|((dim, _), c)| (*dim, *c))
            .collect()
    }
    fn clear(&mut self) {
        self.map.clear();
    }
}

/// How `travel_gateway` must resolve one gateway entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GatewayTravel {
    /// Stored exact exit: teleport to this feet target.
    Exact((f32, f32, f32)),
    /// Stored non-exact exit: surface-probe around it
    /// (vanilla search), not around the gateway.
    NearExit((i32, i32, i32)),
    /// No stored exit: existing gateway-ray probe.
    Unconfigured,
}

/// Travel hook: consult the store before any position
/// probe. Never guesses a Y for a non-exact exit.
pub fn resolve_gateway_travel<S: ConfiguredExitStore + ?Sized>(
    store: &S,
    dim: i32,
    gateway_pos: (i32, i32, i32),
) -> GatewayTravel {
    match store.get(dim, gateway_pos) {
        Some(c) => match c.exact_travel_target() {
            Some(target) => GatewayTravel::Exact(target),
            None => GatewayTravel::NearExit(c.exit),
        },
        None => GatewayTravel::Unconfigured,
    }
}

/// Checked travel hook: prune a stale entry whose centre
/// block is no longer a gateway, then resolve as
/// `resolve_gateway_travel`. Call FIRST, before any
/// position probe (module header, Travel hook).
pub fn resolve_gateway_travel_checked<
    S: ConfiguredExitStore + ?Sized,
>(
    store: &mut S,
    dim: i32,
    gateway_pos: (i32, i32, i32),
    centre_is_gateway: bool,
) -> GatewayTravel {
    if !centre_is_gateway {
        store.remove(dim, gateway_pos);
        return GatewayTravel::Unconfigured;
    }
    resolve_gateway_travel(store, dim, gateway_pos)
}

/// How the caller must move the player to a resolved
/// `GatewayDestination`: a plain same-dimension
/// `teleport`, or the staggered `change_dimension`
/// path (dimension-change packets + HeavyGate pacing
/// are the caller's; never a bare teleport that
/// leaves `player.dimension` behind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GatewayDestinationRoute {
    SameDimension,
    DimensionChange,
}

/// Exit-resolution output after the plugin portal
/// gate: the destination the caller must actually
/// honour, dimension included. Dropping `dimension`
/// and teleporting in the entry dimension is the
/// known wired-partial defect (header gap 8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GatewayDestination {
    /// Gated destination dimension (0..=2), exactly
    /// as the gate returned it -- never silently
    /// replaced by the entry/computed dimension.
    pub dimension: i32,
    /// Gated feet target.
    pub target: (f32, f32, f32),
    /// `DimensionChange` iff `dimension` differs from
    /// the ENTRY dimension (where the player stands),
    /// not from the computed dimension.
    pub route: GatewayDestinationRoute,
    /// The gate changed the computed destination
    /// (dimension and/or position).
    pub retargeted: bool,
    /// Retarget guard for the outer return-gateway
    /// stamp: true only when the gated destination
    /// IS the computed one (same dim, same target).
    /// Necessary, not sufficient -- unconfigured /
    /// source-ring / arrival-shape guards stay with
    /// the caller.
    pub may_stamp_return_gateway: bool,
}

/// Resolve the gated exit destination for one gateway
/// travel (header gap 8). `computed_*` is the exit
/// this module/caller derived (Exact / NearExit probe
/// / unconfigured ray, in `computed_dimension`);
/// `gated` is the plugin portal gate's whole verdict
/// (`gate_portal`'s `Option<(dim, target)>`).
///
/// `None` -- no travel, no return stamp, no
/// after-event -- when the gate cancelled (`gated`
/// is `None`; production `gate_portal` already set
/// the portal cooldown) or returned a dimension
/// outside 0..=2 (fail-closed, same contract as the
/// exit store; `gate_portal` clamps, so a foreign
/// dim here is a caller bug, never a destination to
/// clamp into a different dimension than the plugin
/// asked for). Otherwise the gated dimension AND
/// target are honoured verbatim: a dimension
/// retarget routes to `DimensionChange`, a
/// position-only retarget stays `SameDimension`,
/// and either suppresses the return stamp.
pub fn resolve_gateway_destination(
    entry_dimension: i32,
    computed_dimension: i32,
    computed_target: (f32, f32, f32),
    gated: Option<(i32, (f32, f32, f32))>,
) -> Option<GatewayDestination> {
    let (dimension, target) = gated?;
    if !(0..=2).contains(&dimension) {
        return None;
    }
    let retargeted =
        (dimension, target) != (computed_dimension, computed_target);
    Some(GatewayDestination {
        dimension,
        target,
        route: if dimension == entry_dimension {
            GatewayDestinationRoute::SameDimension
        } else {
            GatewayDestinationRoute::DimensionChange
        },
        retargeted,
        may_stamp_return_gateway: !retargeted,
    })
}

impl EndGatewayPlacement {
    /// The unique gateway centre cell, if exactly one
    /// cell is `minecraft:end_gateway`.
    pub fn centre(&self) -> Option<(i32, i32, i32)> {
        let mut centres = self
            .cells
            .iter()
            .filter(|(_, n)| *n == "minecraft:end_gateway")
            .map(|(p, _)| *p);
        match (centres.next(), centres.next()) {
            (Some(centre), None) => Some(centre),
            _ => None,
        }
    }

    /// Caller stamp guard (header gap 5): true only for
    /// the full fail-closed 45-cell stamp whose configured
    /// exit (if any) sits at its centre. An empty/failed
    /// or tampered placement is never stampable: callers
    /// stamp nothing, broadcast nothing, and clear any
    /// stale exit via `persist_into_at`.
    pub fn is_stampable(&self) -> bool {
        match self.centre() {
            Some(centre) => placement_shape_ok(
                centre,
                self.configured_exit.map(|(_, exit, _)| exit),
                self.configured_exit
                    .map_or(false, |(_, _, exact)| exact),
                &self.cells,
                self.configured_exit,
            ),
            None => false,
        }
    }

    /// Typed view of `configured_exit`, if Horizon set one.
    pub fn configured(&self) -> Option<ConfiguredExit> {
        self.configured_exit.map(|(pos, exit, exact)| {
            ConfiguredExit { pos, exit, exact }
        })
    }

    /// Stamp hook, same edit batch as `cells`: store the
    /// configured exit, or -- for a no-exit placement --
    /// remove any stale entry at the gateway centre so a
    /// restamp cannot resurrect an old exit. Returns the
    /// entry now stored (`None` after a clearing stamp).
    pub fn persist_into<S: ConfiguredExitStore + ?Sized>(
        &self,
        store: &mut S,
        dim: i32,
    ) -> Option<ConfiguredExit> {
        let centres: Vec<(i32, i32, i32)> = self
            .cells
            .iter()
            .filter(|(_, n)| *n == "minecraft:end_gateway")
            .map(|(p, _)| *p)
            .collect();
        match self.configured() {
            // Only a configured pos that IS the unique
            // gateway centre may store; anything else is a
            // misplaced/foreign exit: store nothing and
            // clear the centre (and the claimed pos, whose
            // stale entry must not survive either).
            // A partial/tampered stamp never stores, even
            // when its claimed exit sits at its centre.
            Some(c) if centres == [c.pos] && self.is_stampable()
                && valid_dim(dim) =>
            {
                store.put(dim, c);
                Some(c)
            }
            Some(c) => {
                for centre in &centres {
                    store.remove(dim, *centre);
                }
                store.remove(dim, c.pos);
                None
            }
            None => {
                for centre in &centres {
                    store.remove(dim, *centre);
                }
                None
            }
        }
    }
}

impl EndGatewayPlacement {
    /// `persist_into` for a caller that knows the intended
    /// `centre` (server `stamp_end_gateway`, header gap 5):
    /// a failed/empty, tampered, or wrong-centre placement
    /// stores nothing AND clears any stale exit at the
    /// intended centre (and at a foreign claimed pos), so
    /// the caller cannot broadcast a resurrected exit after
    /// stamping nothing. A stampable placement at `centre`
    /// behaves exactly as `persist_into`. Caller shape:
    /// `if placement.is_stampable() { stamp cells }`
    /// then `placement.persist_into_at(store, dim, pos)`
    /// and broadcast only the returned entry's NBT.
    pub fn persist_into_at<S: ConfiguredExitStore + ?Sized>(
        &self,
        store: &mut S,
        dim: i32,
        centre: (i32, i32, i32),
    ) -> Option<ConfiguredExit> {
        if !self.is_stampable() || self.centre() != Some(centre) {
            store.remove(dim, centre);
            if let Some(c) = self.configured() {
                store.remove(dim, c.pos);
            }
            return None;
        }
        self.persist_into(store, dim)
    }
}

/// End-gateway cells around `pos`, computed live by
/// Horizon's `EndGatewayFeature::place` with no configured
/// exit -- drop-in replacement for the old local
/// `dimensions::end_gateway_cells` (identical signature and
/// cell set: gateway centre, air at gateway Y, bedrock
/// caps only on the centre column at |dy| = 2, bedrock
/// cross at |dy| = 1, air elsewhere).
pub fn end_gateway_cells(
    pos: (i32, i32, i32),
) -> Vec<((i32, i32, i32), &'static str)> {
    end_gateway_placement(pos, None, false).cells
}

/// End gateway at `pos` with a configured exit, as vanilla
/// `minecraft:end_gateway_return` places it (`exit` =
/// Some((100, 50, 0)), `exact` = true). Horizon writes the
/// same 45 cells and additionally calls
/// `configure_end_gateway` at the centre; that call is
/// recorded in `configured_exit` for the caller to persist
/// via `EndGatewayPlacement::persist_into`.
pub fn end_gateway_placement(
    pos: (i32, i32, i32),
    exit: Option<(i32, i32, i32)>,
    exact: bool,
) -> EndGatewayPlacement {
    // The 3x5x3 box must fit i32 on every axis before
    // Horizon adds its (wrapping) offsets: an extreme
    // centre fails closed (empty) here instead of
    // relying on the shape pin to reject wrapped cells.
    // Shape/box owner is Horizon's module
    // (`bedrock_stamp_fits`); not restated here.
    let box_fits = bedrock_stamp_fits([pos.0, pos.1, pos.2]);
    if !box_fits {
        return EndGatewayPlacement {
            cells: Vec::new(),
            configured_exit: None,
        };
    }
    let feature = horizon_end_gateway_feature(exit, exact);
    let mut world = RecordingWorld::default();
    // The recording world is infallible and Horizon bounds
    // its own work (45 cells, far under its 1,048,576 work
    // limit), so place() cannot fail here today. Fail
    // closed anyway (module header): a failed or
    // shape-changed vendored placement returns EMPTY
    // cells + no exit -- never a partial stamp, never a
    // foreign/missing configured exit, never a panic in
    // chunk generation. Callers must stamp nothing on
    // empty (dimensions guards the centre; server
    // stamp_end_gateway guard still owed, header gap 5).
    let placed = feature.place(&mut world, [pos.0, pos.1, pos.2]);
    debug_assert!(placed.is_ok(), "end gateway place: {placed:?}");
    let cells: Vec<((i32, i32, i32), &'static str)> = world
        .writes
        .into_iter()
        .map(|([x, y, z], state)| ((x, y, z), bedrock_name(state)))
        .collect();
    let configured_exit = world.configured_exit.map(
        |(at, exit, exact)| {
            (
                (at[0], at[1], at[2]),
                (exit[0], exit[1], exit[2]),
                exact,
            )
        },
    );
    if placed.is_err()
        || !placement_shape_ok(pos, exit, exact, &cells, configured_exit)
    {
        return EndGatewayPlacement {
            cells: Vec::new(),
            configured_exit: None,
        };
    }
    EndGatewayPlacement { cells, configured_exit }
}

/// Fail-closed shape pin for one Horizon placement: the
/// exact 3x5x3 stamp the shape tests pin (45 distinct
/// in-box cells, every cell's name pinned by its offset
/// -- centre gateway, air at gateway Y, bedrock caps
/// only on the centre column at |dy| = 2, bedrock cross
/// at |dy| = 1, air elsewhere; 12 bedrock / 1 gateway /
/// 32 air) and a configured exit exactly as requested
/// (none for a ring gateway, `(pos, exit, exact)` for an
/// exit-carrying one). Counts alone would accept a
/// bedrock/air position swap; the per-offset pin does
/// not. Anything else is a vendored change this adapter
/// has not been re-audited for.
fn placement_shape_ok(
    pos: (i32, i32, i32),
    exit: Option<(i32, i32, i32)>,
    exact: bool,
    cells: &[((i32, i32, i32), &'static str)],
    configured_exit: Option<((i32, i32, i32), (i32, i32, i32), bool)>,
) -> bool {
    if cells.len() != 45
        || configured_exit != exit.map(|e| (pos, e, exact))
    {
        return false;
    }
    let mut seen: Vec<(i32, i32, i32)> =
        cells.iter().map(|(p, _)| *p).collect();
    seen.sort_unstable();
    seen.dedup();
    if seen.len() != 45 {
        return false;
    }
    let (mut bedrock, mut gateway, mut air) = (0, 0, 0);
    for ((x, y, z), name) in cells {
        if (*x as i64 - pos.0 as i64).abs() > 1
            || (*y as i64 - pos.1 as i64).abs() > 2
            || (*z as i64 - pos.2 as i64).abs() > 1
        {
            return false;
        }
        // Per-offset name pin from the single shape
        // owner in Horizon's module
        // (`bedrock_gateway_cell`); the table is not
        // restated here.
        let (dx, dy, dz) = (*x - pos.0, *y - pos.1, *z - pos.2);
        let Some(want) = bedrock_gateway_cell([dx, dy, dz])
            .map(|cell| cell.bedrock_name())
        else {
            return false;
        };
        if *name != want {
            return false;
        }
        match *name {
            "minecraft:bedrock" => bedrock += 1,
            "minecraft:end_gateway" => gateway += 1,
            _ => air += 1,
        }
    }
    (bedrock, gateway, air) == (12, 1, 32)
}

/// Java state id -> Bedrock block name. Horizon writes only
/// air / bedrock / end_gateway here; cave_air / void_air
/// exist in the synthetic registry solely because
/// `FeatureBlockBindings::new` requires them, and map to
/// Bedrock air defensively should a vendored change ever
/// write one.
fn bedrock_name(state: BlockStateId) -> &'static str {
    match state {
        BEDROCK => "minecraft:bedrock",
        GATEWAY => "minecraft:end_gateway",
        AIR | CAVE_AIR | VOID_AIR => "minecraft:air",
        // Unreachable with the five-state registry (the
        // feature binds only air/bedrock/gateway); air is
        // the least-bad stamp, and placement_shape_ok's
        // 12/1/32 count pin rejects the placement if a
        // vendored change ever writes an unknown state
        // where bedrock/gateway belongs.
        _ => {
            debug_assert!(false, "unknown gateway state {state:?}");
            "minecraft:air"
        }
    }
}

/// The five-state Java registry Horizon's gateway decoder
/// needs: air / cave_air / void_air for the bindings, plus
/// bedrock / end_gateway for `EndGatewayFeature::from_json`.
fn horizon_gateway_registry() -> horizon_world::registry::BlockRegistry {
    use horizon_core::nbt::Tag;
    let state = |id: &str| {
        Tag::compound([("id", Tag::String(id.into()))])
    };
    horizon_world::registry::BlockRegistry::from_nbt(
        &Tag::compound([
            (
                "DataVersion",
                Tag::Int(horizon_world::DATA_VERSION),
            ),
            (
                "states",
                Tag::List(vec![
                    state("minecraft:air"),
                    state("minecraft:cave_air"),
                    state("minecraft:void_air"),
                    state("minecraft:bedrock"),
                    state("minecraft:end_gateway"),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:cave_air", Tag::Int(1)),
                    ("minecraft:void_air", Tag::Int(2)),
                    ("minecraft:bedrock", Tag::Int(3)),
                    ("minecraft:end_gateway", Tag::Int(4)),
                ]),
            ),
        ]),
    )
    .expect("synthetic end-gateway registry is valid")
}

/// Decode Horizon's gateway feature for one (exit, exact)
/// configuration, cached per thread like dimensions'
/// chorus feature: the feature owns its bound ids, no
/// registry reference escapes, and restamping the 20 ring
/// gateways per End chunk does not re-decode.
fn horizon_end_gateway_feature(
    exit: Option<(i32, i32, i32)>,
    exact: bool,
) -> EndGatewayFeature {
    thread_local! {
        static CACHE: std::cell::RefCell<
            HashMap<(Option<(i32, i32, i32)>, bool), EndGatewayFeature>,
        > = std::cell::RefCell::new(HashMap::new());
    }
    CACHE.with(|cache| {
        if let Some(feature) = cache.borrow().get(&(exit, exact)) {
            return feature.clone();
        }
        // The exact JSON shape EndGatewayFeature::from_json
        // reads: required "exact", optional "exit" [x, y, z]
        // (the "type" key feature_graph dispatches on is not
        // read by from_json itself).
        let json = match exit {
            Some((x, y, z)) => format!(
                "{{\"exact\":{exact},\"exit\":[{x},{y},{z}]}}"
            ),
            None => format!("{{\"exact\":{exact}}}"),
        };
        let registry = horizon_gateway_registry();
        let bindings = horizon_world::worldgen::block_feature::
            FeatureBlockBindings::new(
                &registry,
                std::collections::BTreeSet::new(),
            )
            .expect("synthetic end-gateway bindings are valid");
        let feature = EndGatewayFeature::from_json(&json, &bindings)
            .expect("end-gateway feature JSON is valid");
        // Production uses two keys (ring None, return
        // (100, 50, 0) exact); cap the per-thread cache so
        // arbitrary caller exits cannot grow it without
        // bound -- past the cap, decode per call instead.
        let mut cache = cache.borrow_mut();
        if cache.len() < 8 {
            cache.insert((exit, exact), feature.clone());
        }
        feature
    })
}

/// Recording `FeatureWorld + PlacementContext`: captures
/// Horizon's writes and its `configure_end_gateway` call.
/// Reads answer from the writes so far (air elsewhere);
/// Horizon gateway placement itself never reads, but the
/// trait requires it and later vendored logic may.
#[derive(Default)]
struct RecordingWorld {
    writes: Vec<([i32; 3], BlockStateId)>,
    configured_exit: Option<([i32; 3], [i32; 3], bool)>,
}

impl FeatureWorld for RecordingWorld {
    type Error = std::convert::Infallible;

    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, Self::Error> {
        Ok(self
            .writes
            .iter()
            .rev()
            .find(|(at, _)| *at == position)
            .map(|(_, state)| *state)
            .unwrap_or(AIR))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        self.writes.push((position, state));
        Ok(true)
    }
}

impl PlacementContext for RecordingWorld {
    /// Bedrock End build range is y 0..=255; the gateway
    /// ring sits at y 75, well inside it.
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext {
        horizon_world::worldgen::anchor::WorldGenerationContext::new(
            0, 256, 63,
        )
    }

    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(0)
    }

    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(255)
    }

    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32,
        _z: i32,
    ) -> Result<i32, PlacementQueryError> {
        // No heightmap in a recording world; gateway
        // placement never asks. Unavailable, not a fake 0,
        // so a future vendored read fails visibly.
        Err(PlacementQueryError::Unavailable)
    }

    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, PlacementQueryError> {
        Ok(self.block(position).expect("infallible"))
    }

    /// The one PlacementContext call gateway placement
    /// makes: record it for the caller instead of the trait
    /// default's `Unavailable`, which would make Horizon
    /// fail the whole placement for exit-carrying gateways.
    fn configure_end_gateway(
        &mut self,
        position: [i32; 3],
        exit: [i32; 3],
        exact: bool,
    ) -> Result<(), PlacementQueryError> {
        self.configured_exit = Some((position, exit, exact));
        Ok(())
    }
}

#[cfg(all(test, feature = "g2-tests"))]
mod tests {
    use super::*;

    fn at<'a>(
        cells: &'a [((i32, i32, i32), &'static str)],
        pos: (i32, i32, i32),
    ) -> Option<&'a str> {
        cells
            .iter()
            .rev()
            .find(|(p, _)| *p == pos)
            .map(|(_, name)| *name)
    }

    #[test]
    fn synthetic_registry_ids_are_pinned() {
        let registry = horizon_gateway_registry();
        assert_eq!(registry.default_state("minecraft:air"), Some(AIR));
        assert_eq!(
            registry.default_state("minecraft:cave_air"),
            Some(CAVE_AIR)
        );
        assert_eq!(
            registry.default_state("minecraft:void_air"),
            Some(VOID_AIR)
        );
        assert_eq!(
            registry.default_state("minecraft:bedrock"),
            Some(BEDROCK)
        );
        assert_eq!(
            registry.default_state("minecraft:end_gateway"),
            Some(GATEWAY)
        );
    }

    /// Same pins dimensions.rs puts on the local stamp
    /// (ring gateway at (96, 75, 0)), now against Horizon's
    /// live output.
    #[test]
    fn ring_gateway_shape_matches_dimensions_pins() {
        let gw = end_gateway_cells((96, 75, 0));
        assert_eq!(gw.len(), 45);
        assert_eq!(
            gw.iter()
                .filter(|(_, n)| *n == "minecraft:bedrock")
                .count(),
            12
        );
        assert_eq!(
            gw.iter()
                .filter(|(_, n)| *n == "minecraft:end_gateway")
                .count(),
            1
        );
        assert_eq!(
            gw.iter().filter(|(_, n)| *n == "minecraft:air").count(),
            32
        );
        assert_eq!(at(&gw, (96, 75, 0)), Some("minecraft:end_gateway"));
        // Bedrock caps only on the centre column at |dy| = 2.
        assert_eq!(at(&gw, (96, 77, 0)), Some("minecraft:bedrock"));
        assert_eq!(at(&gw, (96, 73, 0)), Some("minecraft:bedrock"));
        assert_eq!(at(&gw, (97, 77, 0)), Some("minecraft:air"));
        assert_eq!(at(&gw, (97, 73, 1)), Some("minecraft:air"));
        // Bedrock cross (dx == 0 || dz == 0) at |dy| = 1.
        assert_eq!(at(&gw, (97, 76, 0)), Some("minecraft:bedrock"));
        assert_eq!(at(&gw, (96, 74, 1)), Some("minecraft:bedrock"));
        assert_eq!(at(&gw, (97, 76, 1)), Some("minecraft:air"));
        // Air ring at gateway Y.
        assert_eq!(at(&gw, (97, 75, 0)), Some("minecraft:air"));
        assert_eq!(at(&gw, (95, 75, -1)), Some("minecraft:air"));
    }

    #[test]
    fn cells_are_distinct_and_inside_the_3x5x3_box() {
        let pos = (-30, 75, 91);
        let gw = end_gateway_cells(pos);
        let mut seen: Vec<(i32, i32, i32)> =
            gw.iter().map(|(p, _)| *p).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 45);
        for (x, y, z) in seen {
            assert!((pos.0 - 1..=pos.0 + 1).contains(&x));
            assert!((pos.1 - 2..=pos.1 + 2).contains(&y));
            assert!((pos.2 - 1..=pos.2 + 1).contains(&z));
        }
    }

    #[test]
    fn no_exit_configures_nothing() {
        let placement = end_gateway_placement((96, 75, 0), None, false);
        assert_eq!(placement.configured_exit, None);
        assert_eq!(placement.cells, end_gateway_cells((96, 75, 0)));
    }

    /// Vanilla `minecraft:end_gateway_return`: exit
    /// [100, 50, 0], exact true. Horizon must call
    /// configure_end_gateway at the centre and write the
    /// identical stamp.
    #[test]
    fn configured_exit_is_recorded_not_dropped() {
        let placement =
            end_gateway_placement((0, 80, 0), Some((100, 50, 0)), true);
        assert_eq!(
            placement.configured_exit,
            Some(((0, 80, 0), (100, 50, 0), true))
        );
        assert_eq!(placement.cells, end_gateway_cells((0, 80, 0)));
        // exact = false round-trips too.
        let placement =
            end_gateway_placement((0, 80, 0), Some((100, 50, 0)), false);
        assert_eq!(
            placement.configured_exit,
            Some(((0, 80, 0), (100, 50, 0), false))
        );
    }
    #[test]
    fn exit_nbt_roundtrips_incl_negatives() {
        for c in [
            ConfiguredExit { pos: (0, 80, 0),
                exit: (100, 50, 0), exact: true },
            ConfiguredExit { pos: (-96, 75, -1),
                exit: (-1100, 64, 12345), exact: false },
        ] {
            assert_eq!(ConfiguredExit::from_block_entity_nbt_bytes(
                &c.block_entity_nbt_bytes()), Some(c));
        }
        // Placement surfaces the same codec-ready value.
        let p = end_gateway_placement((0, 80, 0),
            Some((100, 50, 0)), true);
        assert_eq!(p.configured().unwrap().exact_travel_target(),
            Some((100.5, 50.0, 0.5)));
        assert_eq!(end_gateway_placement((0, 80, 0),
            Some((100, 50, 0)), false)
            .configured().unwrap().exact_travel_target(), None);
        assert_eq!(end_gateway_placement((96, 75, 0), None, false)
            .configured(), None);
    }

    #[test]
    fn exit_nbt_rejects_malformed() {
        let c = ConfiguredExit { pos: (1, 2, 3),
            exit: (4, 5, 6), exact: true };
        let bytes = c.block_entity_nbt_bytes();
        assert_eq!(ConfiguredExit::from_block_entity_nbt_bytes(&[]),
            None);
        assert_eq!(ConfiguredExit::from_block_entity_nbt_bytes(
            &bytes[..bytes.len() - 1]), None);
        let mut trailing = bytes.clone(); trailing.push(0);
        assert_eq!(ConfiguredExit::from_block_entity_nbt_bytes(
            &trailing), None);
        // Wrong block-entity id must not decode as a gateway.
        let wrong: Vec<u8> = bytes.windows(10)
            .position(|w| w == b"EndGateway")
            .map(|i| { let mut b = bytes.clone();
                       b[i] = b'X'; b }).unwrap();
        assert_eq!(ConfiguredExit::from_block_entity_nbt_bytes(
            &wrong), None);
        // Stored-bytes decode also pins the key pos.
        assert_eq!(ConfiguredExit::from_stored_bytes(
            (1, 2, 3), &bytes), Some(c));
        assert_eq!(ConfiguredExit::from_stored_bytes(
            (9, 2, 3), &bytes), None);
    }

    const END: i32 = 2; // dimensions::DIM_END value shape

    #[test]
    fn persist_then_resolve_exact_and_send_bytes() {
        let mut store = ConfiguredExitMap::default();
        let p = end_gateway_placement((0, 80, 0),
            Some((100, 50, 0)), true);
        let stored = p.persist_into(&mut store, END).unwrap();
        assert_eq!(store.get(END, (0, 80, 0)), Some(stored));
        assert_eq!(resolve_gateway_travel(&store, END, (0, 80, 0)),
            GatewayTravel::Exact((100.5, 50.0, 0.5)));
        // Dimension is part of the key, not the NBT.
        assert_eq!(resolve_gateway_travel(&store, 0, (0, 80, 0)),
            GatewayTravel::Unconfigured);
        assert_eq!(store.block_entity_nbt(END, (0, 80, 0)),
            Some(stored.block_entity_nbt_bytes()));
        assert_eq!(store.chunk_block_entity_tail(END, 0, 0),
            stored.block_entity_nbt_bytes());
        assert!(store.chunk_block_entity_tail(END, 1, 0).is_empty());
        // Re-stamp with a new exit replaces, returns new.
        let p2 = end_gateway_placement((0, 80, 0),
            Some((7, 8, 9)), false);
        assert_eq!(p2.persist_into(&mut store, END).unwrap().exit,
            (7, 8, 9));
        assert_eq!(store.len(), 1);
        // Non-exact probes around the exit, never Exact.
        assert_eq!(resolve_gateway_travel(&store, END, (0, 80, 0)),
            GatewayTravel::NearExit((7, 8, 9)));
    }

    #[test]
    fn no_exit_restamp_and_removal_clear_stale_exit() {
        let mut store = ConfiguredExitMap::default();
        end_gateway_placement((96, 75, 0), Some((100, 50, 0)), true)
            .persist_into(&mut store, END);
        assert_eq!(store.len(), 1);
        // Ring-gateway restamp (no exit) clears the stale one.
        let ring = end_gateway_placement((96, 75, 0), None, false);
        assert_eq!(ring.persist_into(&mut store, END), None);
        assert!(store.is_empty());
        assert_eq!(resolve_gateway_travel(&store, END, (96, 75, 0)),
            GatewayTravel::Unconfigured);
        assert_eq!(store.block_entity_nbt(END, (96, 75, 0)), None);
        // Block removal hook drops it too; second call no-op.
        end_gateway_placement((96, 75, 0), Some((1, 2, 3)), true)
            .persist_into(&mut store, END);
        assert!(store.on_gateway_removed(END, (96, 75, 0)).is_some());
        assert_eq!(store.on_gateway_removed(END, (96, 75, 0)), None);
        assert!(store.is_empty());
    }

    #[test]
    fn chunk_tail_sorted_floor_divided_and_dim_scoped() {
        let mut store = ConfiguredExitMap::default();
        // Same chunk (-1,-1) inserted out of pos order, plus
        // a same-pos other-dim entry that must not leak in.
        let b = ConfiguredExit { pos: (-1, 75, -2),
            exit: (0, 50, 0), exact: true };
        let a = ConfiguredExit { pos: (-16, 75, -16),
            exit: (0, 50, 0), exact: true };
        store.put(END, b);
        store.put(END, a);
        store.put(0, ConfiguredExit { pos: (-1, 75, -2),
            exit: (9, 9, 9), exact: true });
        let mut want = a.block_entity_nbt_bytes();
        want.extend(b.block_entity_nbt_bytes());
        assert_eq!(store.chunk_block_entity_tail(END, -1, -1), want);
        assert!(store.chunk_block_entity_tail(END, 0, 0).is_empty());
        assert_eq!(store.entries(END).len(), 2);
        // put returns the replaced entry.
        assert_eq!(store.put(END, a), Some(a));
    }

    fn exit_at(
        pos: (i32, i32, i32),
        exit: (i32, i32, i32),
        exact: bool,
    ) -> ConfiguredExit {
        ConfiguredExit { pos, exit, exact }
    }

    #[test]
    fn snapshot_roundtrips_all_dims_deterministically() {
        let entries = [
            (END, exit_at((96, 75, 0), (1100, 80, 0), false)),
            (0, exit_at((0, 80, 0), (100, 50, 0), true)),
            (END, exit_at((-96, 75, -1), (-1100, 64, 9), true)),
            (1, exit_at((3, 4, 5), (6, 7, 8), false)),
        ];
        let mut a = ConfiguredExitMap::default();
        let mut b = ConfiguredExitMap::default();
        for (dim, e) in entries {
            a.put(dim, e);
        }
        for (dim, e) in entries.into_iter().rev() {
            b.put(dim, e);
        }
        // Insertion order must not change the bytes.
        assert_eq!(a.snapshot_bytes(), b.snapshot_bytes());
        let mut restored = ConfiguredExitMap::default();
        // Restore replaces, never merges with, prior state.
        restored.put(7, exit_at((1, 1, 1), (2, 2, 2), true));
        assert!(restored.restore_snapshot_bytes(&a.snapshot_bytes()));
        assert_eq!(restored, a);
        assert_eq!(restored.get(7, (1, 1, 1)), None);
        assert_eq!(
            resolve_gateway_travel(&restored, END, (96, 75, 0)),
            GatewayTravel::NearExit((1100, 80, 0))
        );
        // Empty store round-trips to empty.
        let empty = ConfiguredExitMap::default();
        assert!(restored.restore_snapshot_bytes(&empty.snapshot_bytes()));
        assert!(restored.is_empty());
    }

    #[test]
    fn snapshot_restore_is_all_or_nothing() {
        let mut store = ConfiguredExitMap::default();
        store.put(END, exit_at((0, 80, 0), (100, 50, 0), true));
        let good = store.snapshot_bytes();
        let before = store.clone();
        let mut bad_magic = good.clone();
        bad_magic[0] = b'X';
        let mut bad_version = good.clone();
        bad_version[4] = SNAPSHOT_VERSION + 1;
        let mut trailing = good.clone();
        trailing.push(0);
        // Duplicate key: same entry framed twice. Framing
        // after the 6-byte header (magic+version+count=1)
        // is [dim varint][len varint][nbt]; replay it with
        // count 2 -- strictly-increasing keys must reject.
        let mut dup = good[..5].to_vec();
        dup.push(2);
        dup.extend_from_slice(&good[6..]);
        dup.extend_from_slice(&good[6..]);
        for bad in [
            Vec::new(),
            bad_magic,
            bad_version,
            trailing,
            dup,
            good[..good.len() - 1].to_vec(),
        ] {
            assert!(!store.restore_snapshot_bytes(&bad));
            assert_eq!(store, before, "rejected snapshot mutated store");
        }
        assert!(store.restore_snapshot_bytes(&good));
        assert_eq!(store, before);
    }

    #[test]
    fn retain_live_gateways_prunes_only_that_chunk() {
        let mut store = ConfiguredExitMap::default();
        let live = exit_at((1, 75, 1), (100, 50, 0), true);
        let stale = exit_at((2, 75, 2), (100, 50, 0), true);
        let other_chunk = exit_at((17, 75, 1), (100, 50, 0), true);
        store.put(END, live);
        store.put(END, stale);
        store.put(END, other_chunk);
        store.put(0, stale); // same pos, other dim: untouched
        let mut asked = Vec::new();
        let dropped = store.retain_live_gateways(END, 0, 0, |pos| {
            asked.push(pos);
            pos == live.pos
        });
        assert_eq!(dropped, 1);
        assert_eq!(store.get(END, live.pos), Some(live));
        assert_eq!(store.get(END, stale.pos), None);
        assert_eq!(store.get(END, other_chunk.pos), Some(other_chunk));
        assert_eq!(store.get(0, stale.pos), Some(stale));
        // Predicate only consulted for this chunk+dim.
        asked.sort();
        assert_eq!(asked, vec![live.pos, stale.pos]);
        // Idempotent once reconciled.
        assert_eq!(
            store.retain_live_gateways(END, 0, 0, |_| true),
            0
        );
    }

    #[test]
    fn centre_replaced_clears_exit_until_restamped() {
        let mut store = ConfiguredExitMap::default();
        end_gateway_placement((0, 80, 0), Some((100, 50, 0)), true)
            .persist_into(&mut store, END);
        // Generic write over the centre (even a fresh
        // gateway block) drops the configured exit...
        assert!(store
            .on_gateway_centre_replaced(END, (0, 80, 0))
            .is_some());
        assert_eq!(
            resolve_gateway_travel(&store, END, (0, 80, 0)),
            GatewayTravel::Unconfigured
        );
        assert_eq!(
            store.on_gateway_centre_replaced(END, (0, 80, 0)),
            None
        );
        // ...and only a new placement configures one again.
        end_gateway_placement((0, 80, 0), Some((7, 8, 9)), false)
            .persist_into(&mut store, END);
        assert_eq!(
            resolve_gateway_travel(&store, END, (0, 80, 0)),
            GatewayTravel::NearExit((7, 8, 9))
        );
    }

    #[test]
    fn exit_nbt_rejects_duplicates_and_bad_exact() {
        let c = ConfiguredExit { pos: (1, 2, 3),
            exit: (4, 5, 6), exact: true };
        let bytes = c.block_entity_nbt_bytes();
        let dec = ConfiguredExit::from_block_entity_nbt_bytes;
        // Duplicate root x (last-wins must not decode).
        let mut dup = bytes[..bytes.len() - 1].to_vec();
        dup.extend_from_slice(&[3, 1, b'x', 2, 0]);
        assert_eq!(dec(&dup), None);
        // Duplicate ExitPortal compound.
        let at = bytes.windows(10)
            .position(|w| w == b"ExitPortal").unwrap();
        let mut dup_exit = bytes[..bytes.len() - 1].to_vec();
        dup_exit.extend_from_slice(&bytes[at - 2..]);
        assert_eq!(dec(&dup_exit), None);
        // ExactTeleport byte outside {0, 1}.
        let at = bytes.windows(13)
            .position(|w| w == b"ExactTeleport").unwrap();
        let mut bad_exact = bytes.clone();
        bad_exact[at + 13] = 2;
        assert_eq!(dec(&bad_exact), None);
        // Extra field inside ExitPortal (before its end).
        let mut extra = bytes[..bytes.len() - 2].to_vec();
        extra.extend_from_slice(&[1, 1, b'q', 1, 0, 0]);
        assert_eq!(dec(&extra), None);
        // Overlong (non-canonical) varuint: id name len.
        let mut overlong = vec![bytes[0], bytes[1], bytes[2],
            0x82, 0x00];
        overlong.extend_from_slice(&bytes[4..]);
        assert_eq!(dec(&overlong), None);
    }

    #[test]
    fn foreign_dim_never_poisons_store_or_snapshot() {
        let mut store = ConfiguredExitMap::default();
        store.put(END, exit_at((0, 80, 0), (100, 50, 0), true));
        let before = store.clone();
        // Reference map rejects a foreign dim at put: it
        // stores nothing and the valid entry survives.
        for dim in [-1, 3, 7] {
            assert_eq!(
                store.put(dim, exit_at((0, 80, 0), (1, 1, 1), true)),
                None
            );
        }
        assert_eq!(store, before);
        // persist_into for a foreign dim stores nothing
        // and does not claim a stored entry.
        let p = end_gateway_placement((0, 80, 0),
            Some((100, 50, 0)), true);
        assert_eq!(p.persist_into(&mut store, 7), None);
        assert_eq!(store.get(7, (0, 80, 0)), None);
        // Snapshot of the valid store still round-trips.
        let mut restored = ConfiguredExitMap::default();
        assert!(restored.restore_snapshot_bytes(&store.snapshot_bytes()));
        assert_eq!(restored, before);
        // A CRAFTED foreign-dim snapshot still rejects
        // whole: dim framing byte (after magic+version+
        // count) zigzag(2)=4 -> zigzag(-1)=1.
        let good = before.snapshot_bytes();
        let mut crafted = good.clone();
        assert_eq!(crafted[6], 4);
        crafted[6] = 1;
        assert!(!store.restore_snapshot_bytes(&crafted));
        assert_eq!(store, before);
        // Overlong count varuint (1 as 0x81 0x00).
        let mut overlong = good[..5].to_vec();
        overlong.extend_from_slice(&[0x81, 0x00]);
        overlong.extend_from_slice(&good[6..]);
        assert!(!store.restore_snapshot_bytes(&overlong));
        assert_eq!(store, before);
    }

    #[test]
    fn bedrock_air_position_swap_is_not_stampable() {
        // Counts/box/centre all still pin, only two cell
        // names trade places: the per-offset pin must
        // reject, and persist must clear, not store.
        let pos = (96, 75, 0);
        let mut swapped =
            end_gateway_placement(pos, Some((100, 50, 0)), true);
        let cap = swapped.cells.iter().position(|(p, n)|
            *p == (96, 77, 0) && *n == "minecraft:bedrock").unwrap();
        let corner = swapped.cells.iter().position(|(p, n)|
            *p == (97, 77, 0) && *n == "minecraft:air").unwrap();
        swapped.cells[cap].1 = "minecraft:air";
        swapped.cells[corner].1 = "minecraft:bedrock";
        assert!(!swapped.is_stampable());
        assert!(!placement_shape_ok(
            pos, Some((100, 50, 0)), true,
            &swapped.cells, swapped.configured_exit));
        let mut store = ConfiguredExitMap::default();
        store.put(END, exit_at(pos, (1, 1, 1), true));
        assert_eq!(swapped.persist_into_at(&mut store, END, pos), None);
        assert!(store.is_empty());
        // Cross-layer swap (|dy| = 1 corner bedrock) too.
        let mut cross =
            end_gateway_placement(pos, Some((100, 50, 0)), true);
        for cell in &mut cross.cells {
            if cell.0 == (97, 76, 1) {
                cell.1 = "minecraft:bedrock";
            }
            if cell.0 == (97, 76, 0) {
                cell.1 = "minecraft:air";
            }
        }
        assert!(!cross.is_stampable());
    }

    #[test]
    fn chunk_entries_and_checked_travel_prune_stale() {
        let mut store = ConfiguredExitMap::default();
        let b = exit_at((-1, 75, -2), (0, 50, 0), true);
        let a = exit_at((-16, 75, -16), (0, 50, 0), true);
        store.put(END, b);
        store.put(END, a);
        store.put(0, b);
        assert_eq!(store.chunk_entries(END, -1, -1), vec![a, b]);
        assert!(store.chunk_entries(END, 0, 0).is_empty());
        // Centre no longer a gateway: pruned + Unconfigured.
        assert_eq!(
            resolve_gateway_travel_checked(
                &mut store, END, a.pos, false),
            GatewayTravel::Unconfigured
        );
        assert_eq!(store.get(END, a.pos), None);
        assert_eq!(store.get(0, b.pos), Some(b));
        // Live centre resolves through the store.
        assert_eq!(
            resolve_gateway_travel_checked(
                &mut store, END, b.pos, true),
            GatewayTravel::Exact((0.5, 50.0, 0.5))
        );
    }

    #[test]
    fn placement_shape_ok_rejects_tampered_stamps() {
        let pos = (96, 75, 0);
        let good = end_gateway_placement(pos, Some((100, 50, 0)), true);
        assert!(placement_shape_ok(
            pos,
            Some((100, 50, 0)),
            true,
            &good.cells,
            good.configured_exit,
        ));
        // Missing/foreign configured exit, wrong exact.
        for cfg in [
            None,
            Some(((0, 75, 0), (100, 50, 0), true)),
            Some((pos, (100, 50, 0), false)),
            Some((pos, (1, 2, 3), true)),
        ] {
            assert!(!placement_shape_ok(
                pos,
                Some((100, 50, 0)),
                true,
                &good.cells,
                cfg,
            ));
        }
        // Ring placement must configure nothing.
        assert!(!placement_shape_ok(
            pos,
            None,
            false,
            &good.cells,
            good.configured_exit,
        ));
        // Dropped cell, duplicated cell, centre swapped to
        // air, out-of-box cell: all reject whole.
        assert!(!placement_shape_ok(
            pos,
            Some((100, 50, 0)),
            true,
            &good.cells[..44],
            good.configured_exit,
        ));
        let mut dup = good.cells.clone();
        dup[0] = dup[1];
        assert!(!placement_shape_ok(
            pos,
            Some((100, 50, 0)),
            true,
            &dup,
            good.configured_exit,
        ));
        let mut swapped = good.cells.clone();
        for cell in &mut swapped {
            if cell.0 == pos {
                cell.1 = "minecraft:air";
            }
        }
        assert!(!placement_shape_ok(
            pos,
            Some((100, 50, 0)),
            true,
            &swapped,
            good.configured_exit,
        ));
        let mut far = good.cells.clone();
        far[0].0 = (pos.0 + 100, pos.1, pos.2);
        assert!(!placement_shape_ok(
            pos,
            Some((100, 50, 0)),
            true,
            &far,
            good.configured_exit,
        ));
    }

    #[test]
    fn persist_into_rejects_misplaced_configured_pos() {
        let mut store = ConfiguredExitMap::default();
        store.put(END, exit_at((0, 80, 0), (1, 1, 1), true));
        store.put(END, exit_at((5, 80, 5), (2, 2, 2), true));
        let p = EndGatewayPlacement {
            cells: vec![((0, 80, 0), "minecraft:end_gateway")],
            configured_exit: Some(((5, 80, 5), (100, 50, 0), true)),
        };
        assert_eq!(p.persist_into(&mut store, END), None);
        assert!(store.is_empty());
    }

    #[test]
    fn stampable_guard_and_persist_into_at_clear_stale() {
        let pos = (96, 75, 0);
        let good =
            end_gateway_placement(pos, Some((100, 50, 0)), true);
        assert!(good.is_stampable());
        assert_eq!(good.centre(), Some(pos));
        // Stampable at the intended centre stores.
        let mut store = ConfiguredExitMap::default();
        assert_eq!(
            good.persist_into_at(&mut store, END, pos),
            good.configured()
        );
        assert_eq!(store.get(END, pos), good.configured());
        // Failed/empty placement: not stampable, and
        // persist_into_at clears the stale centre exit
        // instead of leaving it to be broadcast (gap 5).
        let failed = EndGatewayPlacement {
            cells: Vec::new(),
            configured_exit: None,
        };
        assert!(!failed.is_stampable());
        assert_eq!(failed.centre(), None);
        assert_eq!(failed.persist_into_at(&mut store, END, pos), None);
        assert!(store.is_empty());
        // Tampered (dropped cell) and wrong-centre
        // placements store nothing and clear stale entries.
        store.put(END, exit_at(pos, (1, 1, 1), true));
        let mut tampered = good.clone();
        tampered.cells.pop();
        assert!(!tampered.is_stampable());
        assert_eq!(
            tampered.persist_into_at(&mut store, END, pos),
            None
        );
        assert!(store.is_empty());
        store.put(END, exit_at((0, 75, 0), (1, 1, 1), true));
        assert_eq!(
            good.persist_into_at(&mut store, END, (0, 75, 0)),
            None
        );
        assert!(store.is_empty());
    }

    #[test]
    fn extreme_centres_fail_closed_without_overflow() {
        for pos in [
            (i32::MAX, 75, 0),
            (i32::MIN, 75, 0),
            (0, i32::MAX, 0),
            (0, i32::MIN, 0),
            (0, 75, i32::MAX),
            (0, 75, i32::MIN),
        ] {
            let p = end_gateway_placement(
                pos,
                Some((100, 50, 0)),
                true,
            );
            assert!(p.cells.is_empty(), "{pos:?}");
            assert_eq!(p.configured_exit, None);
            assert!(!p.is_stampable());
        }
        // Just inside the box limits still stamps fully.
        let edge = end_gateway_placement(
            (i32::MAX - 1, i32::MAX - 2, i32::MIN + 1),
            None,
            false,
        );
        assert_eq!(edge.cells.len(), 45);
        assert!(edge.is_stampable());
    }

    #[test]
    fn destination_honours_dimension_retarget() {
        // Computed exit: unconfigured ring -> outer ray
        // arrival in the End (entry dim = computed dim).
        let computed = (1100.5, 64.0, 0.5);
        let resolve = |gated| {
            resolve_gateway_destination(END, END, computed, gated)
        };
        // No retarget: computed destination verbatim,
        // same-dimension teleport, stamp allowed.
        assert_eq!(
            resolve(Some((END, computed))),
            Some(GatewayDestination {
                dimension: END,
                target: computed,
                route: GatewayDestinationRoute::SameDimension,
                retargeted: false,
                may_stamp_return_gateway: true,
            })
        );
        // Position-only retarget: honoured, still
        // same-dimension, stamp suppressed.
        let moved = (1200.5, 70.0, -3.5);
        assert_eq!(
            resolve(Some((END, moved))),
            Some(GatewayDestination {
                dimension: END,
                target: moved,
                route: GatewayDestinationRoute::SameDimension,
                retargeted: true,
                may_stamp_return_gateway: false,
            })
        );
        // Dimension retarget (the wired-partial defect):
        // gated dim + target honoured verbatim and
        // routed through change_dimension, never an
        // in-End teleport to the gated coords.
        for dim in [0, 1] {
            assert_eq!(
                resolve(Some((dim, computed))),
                Some(GatewayDestination {
                    dimension: dim,
                    target: computed,
                    route:
                        GatewayDestinationRoute::DimensionChange,
                    retargeted: true,
                    may_stamp_return_gateway: false,
                })
            );
            assert_eq!(
                resolve(Some((dim, moved))).map(|d| {
                    (d.dimension, d.target, d.route)
                }),
                Some((
                    dim,
                    moved,
                    GatewayDestinationRoute::DimensionChange,
                ))
            );
        }
        // Gate cancel: no destination at all.
        assert_eq!(resolve(None), None);
        // Foreign gated dim fails closed, never clamps
        // into a dimension the plugin did not ask for.
        for dim in [-1, 3] {
            assert_eq!(resolve(Some((dim, computed))), None);
        }
        // Route keys on the ENTRY dim: a gate verdict
        // back in the entry dim is a same-dimension
        // teleport even when the computed dim differed,
        // and still counts as a retarget (no stamp).
        assert_eq!(
            resolve_gateway_destination(
                END,
                0,
                computed,
                Some((END, computed)),
            ),
            Some(GatewayDestination {
                dimension: END,
                target: computed,
                route: GatewayDestinationRoute::SameDimension,
                retargeted: true,
                may_stamp_return_gateway: false,
            })
        );
    }

    #[test]
    fn destination_chains_from_checked_exit_resolution() {
        // Store -> checked travel -> computed target ->
        // gated destination: a configured Exact exit
        // retargeted cross-dimension keeps the exact
        // feet target and gains the gated dimension.
        let mut store = ConfiguredExitMap::default();
        end_gateway_placement((0, 80, 0), Some((100, 50, 0)), true)
            .persist_into(&mut store, END);
        let GatewayTravel::Exact(computed) =
            resolve_gateway_travel_checked(
                &mut store, END, (0, 80, 0), true)
        else {
            panic!("configured exact exit must resolve Exact");
        };
        assert_eq!(computed, (100.5, 50.0, 0.5));
        let dest = resolve_gateway_destination(
            END,
            END,
            computed,
            Some((0, computed)),
        )
        .unwrap();
        assert_eq!(dest.dimension, 0);
        assert_eq!(dest.target, computed);
        assert_eq!(
            dest.route,
            GatewayDestinationRoute::DimensionChange
        );
        assert!(!dest.may_stamp_return_gateway);
    }

    #[test]
    fn snapshot_canonicalises_duplicate_keys_from_foreign_store() {
        // A non-conforming store whose all_entries yields
        // duplicate (dim, pos) keys (and a foreign dim):
        // snapshot_bytes must not emit bytes restore
        // rejects whole, and must not depend on the
        // store's iteration order.
        struct DupStore(Vec<(i32, ConfiguredExit)>);
        impl ConfiguredExitStore for DupStore {
            fn put(
                &mut self,
                dim: i32,
                exit: ConfiguredExit,
            ) -> Option<ConfiguredExit> {
                self.0.push((dim, exit));
                None
            }
            fn get(
                &self,
                dim: i32,
                pos: (i32, i32, i32),
            ) -> Option<ConfiguredExit> {
                self.0
                    .iter()
                    .find(|(d, c)| *d == dim && c.pos == pos)
                    .map(|(_, c)| *c)
            }
            fn remove(
                &mut self,
                dim: i32,
                pos: (i32, i32, i32),
            ) -> Option<ConfiguredExit> {
                let at = self
                    .0
                    .iter()
                    .position(|(d, c)| *d == dim && c.pos == pos)?;
                Some(self.0.remove(at).1)
            }
            fn entries(&self, dim: i32) -> Vec<ConfiguredExit> {
                self.0
                    .iter()
                    .filter(|(d, _)| *d == dim)
                    .map(|(_, c)| *c)
                    .collect()
            }
            fn all_entries(&self) -> Vec<(i32, ConfiguredExit)> {
                self.0.clone()
            }
            fn clear(&mut self) {
                self.0.clear();
            }
        }
        let dup_a = exit_at((0, 80, 0), (9, 9, 9), true);
        // Canonical duplicate: smallest (exit, exact).
        let dup_b = exit_at((0, 80, 0), (1, 1, 1), false);
        let other = exit_at((3, 4, 5), (6, 7, 8), false);
        let forward =
            DupStore(vec![(END, dup_a), (0, other), (END, dup_b), (7, other)]);
        let reverse =
            DupStore(vec![(7, other), (END, dup_b), (0, other), (END, dup_a)]);
        assert_eq!(forward.snapshot_bytes(), reverse.snapshot_bytes());
        let mut restored = ConfiguredExitMap::default();
        assert!(restored.restore_snapshot_bytes(&forward.snapshot_bytes()));
        assert_eq!(restored.len(), 2);
        assert_eq!(restored.get(END, (0, 80, 0)), Some(dup_b));
        assert_eq!(restored.get(0, other.pos), Some(other));
    }
}
