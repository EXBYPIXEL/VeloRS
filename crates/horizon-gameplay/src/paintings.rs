//! Placement and support rules for paintings, independent of the loaded world.
//!
//! Live in production: every `pub` item below has a real
//! caller in `src/server.rs` (the root crate, so `pub` — not
//! `pub(crate)` — is the narrowest usable visibility).
//! Placement maps the clicked face with
//! [`facing_from_bedrock_face`], builds a [`candidate`] in the
//! front cell (clicked cell plus the face offset), feeds
//! [`bedrock_variants`] to [`select_variant`] with [`survives`]
//! over the world's solid-block facts, and the chosen motive
//! reaches AddPainting; a `None` pick (no motive survives)
//! fails the placement instead of spawning, and placement also
//! rejects a candidate whose bounds overlap an existing hanging
//! entity ([`bounds_overlap_box`], the `HangingEntity.survives`
//! entity check; floor/ceiling frames, which have no painting
//! facing, block through [`hanging_frame_bounds`] instead of
//! being dropped from that check; a corrupt non-finite or
//! out-of-range mob position yields no painting/blocker
//! instead of saturating to the origin/world edge).
//! AddPainting's direction likewise goes through
//! [`facing_from_bedrock_face`] and its title through
//! [`canonical_title`], so legacy stored motives render as
//! their real canvas. Support pop-off uses [`placed_at`] +
//! [`backing_cells`] (every backing cell, not just the anchor),
//! so losing any backing block pops the painting, and a solid
//! block appearing in any [`occupied_cells`] cell pops it too.
//! Coverage follows `Painting::bounds` parity (even sizes shift
//! toward the painting's left/up from the front cell).
//! Internal only (no production caller outside this module,
//! compile-enforced by visibility): the `BEDROCK_MOTIVES`,
//! `UNPLACEABLE_MOTIVES`, and `NORMALIZED_KEYS` tables,
//! `find_motive`, `painting_ranges`,
//! `support_cells`, `cell_ranges`, `occupied_ranges`,
//! `occupied_ranges_from_bounds`, `collect_cells`,
//! `ranges_all`, `front_cell`, `placed`,
//! `painting`, `variants_table`, `find_motive_indexed`,
//! and `shared_title_at`
//! are private (production reaches them only through the
//! `pub` entry points above), and
//! `motive_size`/`bounds_overlap`/`wall_support` are
//! `#[cfg(test)]` (test-only probes; production sizing goes
//! through `placed_at`/`find_motive`, production support
//! through `painting_ranges`, and production overlap through
//! [`bounds_overlap_box`] over blocker bounds).
use horizon_client::{entities::Painting, random_source};
use horizon_core::random::RandomSource;
use std::ops::RangeInclusive;
use std::sync::{Arc, OnceLock};

/// The same initial entity for client placement prediction and server creation.
/// `facing` is 2D direction data (0 south, 1 west, 2 north, 3 east — the
/// same values Bedrock AddPainting sends); out-of-range bits are masked
/// off, matching `Painting::step`/`left`.
pub fn candidate(id: u32, pos: [i32; 3], facing: u8) -> Painting {
    // The empty variant is built once and shared: a fresh
    // `Arc::from("")` allocated on every placement attempt,
    // only for `select_variant` to overwrite it with the
    // picked motive (or `placed` with the canonical title).
    static EMPTY: OnceLock<Arc<str>> = OnceLock::new();
    painting(
        id,
        pos,
        facing,
        EMPTY.get_or_init(|| Arc::from("")).clone(),
        1,
        1,
    )
}

/// The one `Painting` constructor behind [`candidate`] and
/// `placed`, so a rebuild sets its final variant/size
/// directly instead of building a candidate (allocating its
/// variant) and immediately overwriting both.
fn painting(
    id: u32,
    pos: [i32; 3],
    facing: u8,
    variant: Arc<str>,
    width: i32,
    height: i32,
) -> Painting {
    Painting {
        attachment_lifetime: Default::default(),
        join: Default::default(),
        id,
        pos,
        facing: facing & 3,
        variant,
        width,
        height,
        check_interval: 0,
    }
}

/// Bedrock painting motives by size (width x height in blocks),
/// vanilla titles as AddPainting sends them, for the 1.21.50
/// placeable pool: the pre-1.21 set plus the twenty 1.21
/// (Tricky Trials) canvases, including the 3x3 and 3x4 sizes
/// largest-fit selection needs on big walls. This table is the
/// single owner; the server feeds it to [`select_variant`]
/// through [`bedrock_variants`] instead of selecting locally.
/// `Sea`/`Creebet` are the Bedrock titles (Java ids `sea`/
/// `creebet`; `Seaside` is only the display name);
/// `Prairie_Ride` keeps its underscore.
const BEDROCK_MOTIVES: &[(&str, i32, i32)] = &[
    ("Kebab", 1, 1), ("Aztec", 1, 1), ("Alban", 1, 1),
    ("Aztec2", 1, 1), ("Bomb", 1, 1), ("Plant", 1, 1),
    ("Wasteland", 1, 1), ("Meditative", 1, 1),
    ("Wanderer", 1, 2), ("Graham", 1, 2), ("Prairie_Ride", 1, 2),
    ("Pool", 2, 1), ("Courbet", 2, 1), ("Sunset", 2, 1),
    ("Sea", 2, 1), ("Creebet", 2, 1),
    ("Match", 2, 2), ("Bust", 2, 2), ("Stage", 2, 2),
    ("Void", 2, 2), ("SkullAndRoses", 2, 2), ("Wither", 2, 2),
    ("Baroque", 2, 2), ("Humble", 2, 2),
    ("Bouquet", 3, 3), ("Cavebird", 3, 3), ("Cotan", 3, 3),
    ("Endboss", 3, 3), ("Fern", 3, 3), ("Owlemons", 3, 3),
    ("Sunflowers", 3, 3), ("Tides", 3, 3),
    ("Backyard", 3, 4), ("Pond", 3, 4),
    ("Fighters", 4, 2), ("Changing", 4, 2), ("Finding", 4, 2),
    ("Lowmist", 4, 2), ("Passage", 4, 2),
    ("Skeleton", 4, 3), ("DonkeyKong", 4, 3),
    ("Pointer", 4, 4), ("Pigscene", 4, 4), ("BurningSkull", 4, 4),
    ("Orb", 4, 4), ("Unpacked", 4, 4),
];

/// The four unused elemental canvases: present in the client
/// (2x2) but never in the placeable pool, so they stay out of
/// `BEDROCK_MOTIVES`/[`bedrock_variants`]. A summoned or
/// structure-placed one still needs its real size for support
/// checks, which is all `motive_size` (test-only) and
/// `find_motive` use this for.
const UNPLACEABLE_MOTIVES: &[(&str, i32, i32)] = &[
    ("Earth", 2, 2), ("Wind", 2, 2), ("Fire", 2, 2), ("Water", 2, 2),
];

/// Normalized lookup key of every motive above, index-aligned
/// with the combined placeable-then-elemental table order:
/// the title lowercased with separators dropped, which is
/// what `find_motive_indexed` builds from a legacy/Java/
/// display stored form. Precomputed because the normalized
/// scan used to rebuild each name's key on the fly
/// (`chars().filter(..).map(..).eq(..)` per motive per
/// lookup); comparing against these is a length check first,
/// so most entries reject without touching their bytes. The
/// regression test re-derives every key from its table name
/// and asserts alignment and uniqueness, so this table
/// cannot silently drift from the motive tables.
const NORMALIZED_KEYS: &[&str] = &[
    "kebab", "aztec", "alban", "aztec2", "bomb", "plant",
    "wasteland", "meditative", "wanderer", "graham",
    "prairieride", "pool", "courbet", "sunset", "sea",
    "creebet", "match", "bust", "stage", "void",
    "skullandroses", "wither", "baroque", "humble",
    "bouquet", "cavebird", "cotan", "endboss", "fern",
    "owlemons", "sunflowers", "tides", "backyard", "pond",
    "fighters", "changing", "finding", "lowmist", "passage",
    "skeleton", "donkeykong", "pointer", "pigscene",
    "burningskull", "orb", "unpacked",
    "earth", "wind", "fire", "water",
];

/// The motive table in the owned-id shape [`select_variant`]
/// consumes, in table order. The table is built once and
/// lent out as a shared slice: placement asks for it on
/// every attempt, and returning an owned `Vec` allocated a
/// fresh buffer plus 46 atomic `Arc<str>` clones each time,
/// only for the caller to iterate it once and drop it.
/// The sole caller only reads it, so it borrows instead;
/// `select_variant` clones just the one id it picks.
pub fn bedrock_variants() -> &'static [(Arc<str>, i32, i32)] {
    variants_table()
}

/// The shared placeable-motive table behind
/// [`bedrock_variants`], borrowed so `shared_title_at` can
/// clone one id without cloning the whole table first.
fn variants_table() -> &'static [(Arc<str>, i32, i32)] {
    static VARIANTS: OnceLock<Vec<(Arc<str>, i32, i32)>> = OnceLock::new();
    VARIANTS.get_or_init(|| {
        BEDROCK_MOTIVES
            .iter()
            .map(|&(title, w, h)| (Arc::from(title), w, h))
            .collect()
    })
}

/// The shared `Arc<str>` for the motive at `index` in the
/// combined placeable-then-elemental table order (the index
/// `find_motive_indexed` already found while resolving the
/// title): `placed` rebuilds a painting on every
/// support/overlap lookup, and a fresh `Arc::from(name)`
/// allocated the title bytes each time for a value that is
/// one of fifty static strings. Cloning the shared id is
/// one refcount bump. Taking the index instead of the name
/// also drops the second table scan this used to do by
/// name — `find_motive` had just scanned the same tables
/// to resolve the title, so a late-table motive (or an
/// elemental one, which missed the whole placeable table
/// first) paid both scans on every rebuild.
fn shared_title_at(index: usize) -> Arc<str> {
    let variants = variants_table();
    if let Some((id, _, _)) = variants.get(index) {
        return id.clone();
    }
    static ELEMENTAL: OnceLock<Vec<Arc<str>>> = OnceLock::new();
    let elemental = ELEMENTAL.get_or_init(|| {
        UNPLACEABLE_MOTIVES
            .iter()
            .map(|&(title, _, _)| Arc::from(title))
            .collect()
    });
    // `index` comes from `find_motive_indexed` (or 0 for
    // the Kebab fallback), so it is always in range; an
    // out-of-range index still gets the fallback id rather
    // than panicking on a support/overlap lookup.
    elemental
        .get(index - variants.len())
        .unwrap_or(&variants[0].0)
        .clone()
}

/// Bedrock clicked/attached face (2 north, 3 south, 4 west,
/// 5 east — the FACE_OFFSETS order) to `Painting.facing` data
/// (0 south, 1 west, 2 north, 3 east, the AddPainting
/// direction). Floor/ceiling faces have no painting facing.
pub fn facing_from_bedrock_face(face: i32) -> Option<u8> {
    match face {
        2 => Some(2),
        3 => Some(0),
        4 => Some(1),
        5 => Some(3),
        _ => None,
    }
}

/// Block size of a Bedrock motive title, if known, including
/// the unplaceable elemental canvases. Matching ignores ASCII
/// case, single separators (underscores, spaces, hyphens)
/// between word parts, and a `minecraft:` namespace, so
/// legacy stored forms (`wanderer`,
/// `skull_and_roses`, `minecraft:prairie_ride`) and display
/// forms (`Skull and Roses`, `Donkey Kong`, `Prairie Ride`)
/// still get their real coverage for support checks instead of
/// the 1x1 fallback; the display name `Seaside` aliases the
/// Bedrock `Sea`, and the old velors spelling `Creeber`
/// aliases `Creebet` so worlds stored with it keep their
/// real 2x1 coverage instead of the fallback.
#[cfg(test)]
fn motive_size(title: &str) -> Option<(i32, i32)> {
    find_motive(title).map(|(_, w, h)| (w, h))
}

/// Canonical Bedrock title for a stored motive, for the
/// AddPainting packet: legacy/Java/display forms (`wanderer`,
/// `skull_and_roses`, `Skull and Roses`,
/// `minecraft:prairie_ride`, `seaside`, `Creeber`) resolve to
/// the exact title the client renders (`Wanderer`,
/// `SkullAndRoses`, `Prairie_Ride`, `Sea`, `Creebet`);
/// unknown/empty titles fall back to the first motive, the
/// same 1x1 the size fallback renders.
pub fn canonical_title(title: &str) -> &'static str {
    find_motive(title).map_or(BEDROCK_MOTIVES[0].0, |(name, _, _)| name)
}

fn find_motive(title: &str) -> Option<(&'static str, i32, i32)> {
    find_motive_indexed(title).map(|(_, name, w, h)| (name, w, h))
}

/// [`find_motive`] plus the motive's index in the combined
/// placeable-then-elemental table order, so `placed` can
/// clone the shared title id by index (`shared_title_at`)
/// instead of rescanning both tables by name.
fn find_motive_indexed(
    title: &str,
) -> Option<(usize, &'static str, i32, i32)> {
    // Fast path: a stored motive is normally already the
    // exact canonical title (placement stores what
    // `select_variant` picked), so match it directly
    // instead of building a normalized key on every
    // support/overlap/AddPainting lookup. Exact names are
    // unambiguous here: normalized table names are unique
    // (below), so this returns what normalization would.
    // The scan only runs when the title could be an exact
    // name at all — every table name is 3..=13 bytes,
    // starts uppercase, and contains no colon, space, or
    // hyphen (the regression test pins those invariants) —
    // so a legacy/Java/display form (`wanderer`,
    // `minecraft:prairie_ride`, `Skull and Roses`), which
    // can never match exactly, no longer pays the full
    // fifty-name scan before falling through to the
    // normalized key below. The length bound comes first,
    // so a corrupt over-long title is refused by it
    // without scanning its bytes here either.
    let maybe_exact = (3..=13).contains(&title.len())
        && title.as_bytes()[0].is_ascii_uppercase()
        && !title.bytes().any(|b| matches!(b, b':' | b' ' | b'-'));
    if maybe_exact {
        if let Some((index, &(name, w, h))) = BEDROCK_MOTIVES
            .iter()
            .chain(UNPLACEABLE_MOTIVES)
            .enumerate()
            .find(|&(_, &(name, _, _))| name == title)
        {
            return Some((index, name, w, h));
        }
    }
    // A namespace, when present, must be `minecraft:` (the
    // legacy/Java stored form): a foreign namespace
    // (`custom:earth`, `a:b:kebab`) is a different motive,
    // not an alias for the vanilla canvas, so it must not
    // inherit its size or canonical AddPainting title.
    // Only ASCII-space padding is outer padding: tab/newline
    // or other whitespace around the title is not a stored
    // form, same as inside it (below).
    // No accepted form is longer than `minecraft:` plus
    // the longest motive key with a separator between
    // every letter (`s k u l l a n d r o s e s`, 35 bytes
    // in all), plus one padding space on each side: reject
    // longer titles before trimming, so a corrupt stored
    // motive padded with unbounded spaces is refused by
    // its length instead of being scanned end to end by
    // the trim (and then accepted) on every lookup. The
    // trimmed core is then re-checked against 35, so the
    // normalized key below always fits its stack buffer.
    if title.len() > 37 {
        return None;
    }
    let title = title.trim_matches(' ');
    if title.len() > 35 {
        return None;
    }
    let title = match title.split_once(':') {
        // No padding around the colon either: `minecraft :x`
        // and `minecraft: x` are not stored forms (outer
        // padding was already trimmed above).
        Some((namespace, rest))
            if namespace.eq_ignore_ascii_case("minecraft")
                && !rest.starts_with(' ') =>
        {
            rest
        }
        Some(_) => return None,
        None => title,
    };
    // Underscores (Java ids), spaces (display names), and
    // hyphens are the only separators, so `skull_and_roses`,
    // `Skull and Roses`, and `SkullAndRoses` share one key.
    // A separator only joins word parts: leading, trailing,
    // or doubled separators (`_wanderer`, `wanderer_`,
    // `minecraft:_wanderer`, `skull__and_roses`) are not a
    // stored/display form, not padding to drop.
    // Other ASCII whitespace (tab, newline, ...) is not a
    // separator: `Wan\tderer` is an unknown motive, not an
    // alias split mid-word.
    // Any other character (stray punctuation, a second colon,
    // non-ASCII letters) makes it a different, unknown motive
    // rather than being silently dropped into a vanilla alias:
    // `Wanderer!`, `skull/and/roses`, and `minecraft::wanderer`
    // must not inherit a real canvas's size or title.
    // Normalized table names stay unique (`Aztec` vs `Aztec2`).
    // The key is built in a stack buffer, not a `String`:
    // every non-canonical stored title (legacy/Java/display
    // form) reaches here on each support/overlap/AddPainting
    // lookup, and the heap allocation for a key of at most
    // 35 bytes (the length guard above; the namespace is
    // already stripped, so the key is shorter still) was
    // pure overhead next to the table scan that follows.
    let mut key_buf = [0u8; 35];
    let mut key_len = 0usize;
    let mut prev_separator = false;
    for c in title.chars() {
        match c {
            'a'..='z' | '0'..='9' | 'A'..='Z' => {
                // Unreachable past the length guard (the key
                // never outgrows the title), but refuse rather
                // than index out of bounds if that ever changes.
                if key_len == key_buf.len() {
                    return None;
                }
                key_buf[key_len] = (c as u8).to_ascii_lowercase();
                key_len += 1;
                prev_separator = false;
            }
            '_' | '-' | ' ' => {
                if key_len == 0 || prev_separator {
                    return None;
                }
                prev_separator = true;
            }
            _ => return None,
        }
    }
    if prev_separator {
        return None;
    }
    // Only ASCII alphanumerics were pushed, so this is
    // always valid UTF-8; refuse instead of panicking.
    let Ok(key) = std::str::from_utf8(&key_buf[..key_len]) else {
        return None;
    };
    // Aliases resolve to their canonical motive's key, so
    // they land on its table entry, index included, and
    // the shared id is still cloned by index.
    let key = match key {
        "seaside" => "sea",
        "creeber" => "creebet",
        key => key,
    };
    // Against the precomputed keys, not each name rebuilt
    // on the fly: the length check in `str` equality
    // rejects most entries without touching their bytes.
    let index = NORMALIZED_KEYS.iter().position(|k| *k == key)?;
    let (name, w, h) = if index < BEDROCK_MOTIVES.len() {
        BEDROCK_MOTIVES[index]
    } else {
        UNPLACEABLE_MOTIVES[index - BEDROCK_MOTIVES.len()]
    };
    Some((index, name, w, h))
}

/// Rebuild the placed painting a live mob represents, for
/// support checks: front cell, facing, and the motive's real
/// size (unknown/empty titles keep the 1x1 candidate size and
/// the Kebab variant, the same fallback AddPainting renders).
/// The variant is always the canonical static title, never a
/// copy of the raw stored one: copying it first (even when a
/// known title then overwrote it) allocated title-sized memory
/// on every support/overlap lookup, defeating `find_motive`'s
/// length guard against a corrupt stored motive, and left an
/// unknown title in place instead of the rendered fallback.
fn placed(id: u32, pos: [i32; 3], facing: u8, title: &str) -> Painting {
    // Built directly with the final variant/size, from the
    // shared title ids: going through `candidate` first
    // allocated its empty variant only to drop it here, and
    // `Arc::from(name)` then allocated the canonical title
    // again on every lookup.
    let (variant, width, height) = match find_motive_indexed(title) {
        Some((index, _, w, h)) => (shared_title_at(index), w, h),
        // Kebab is table index 0.
        None => (shared_title_at(0), 1, 1),
    };
    painting(id, pos, facing, variant, width, height)
}

/// Front cell of a hanging mob: its position sits 0.56 out
/// from the clicked cell centre, so the floored position is
/// the front cell. `None` for a non-finite or out-of-i32
/// position: `as i32` would saturate NaN to cell 0 and
/// ±inf/huge values to the i32 edge, turning a corrupt mob
/// into a real painting/blocker at the origin or world edge
/// instead of no hanging entity at all.
fn front_cell(position: [f64; 3]) -> Option<[i32; 3]> {
    let mut front = [0; 3];
    for i in 0..3 {
        let cell = position[i].floor();
        if !cell.is_finite()
            || cell < f64::from(i32::MIN)
            || cell > f64::from(i32::MAX)
        {
            return None;
        }
        front[i] = cell as i32;
    }
    Some(front)
}

/// A placed painting from a live mob's facts: its position sits
/// 0.56 out from the clicked cell centre, so the floored
/// position is the front cell, and `face` is the Bedrock
/// attached face. `None` for floor/ceiling faces, which no
/// painting hangs on, and for non-finite/out-of-range
/// positions (see `front_cell`). Single owner of this
/// reconstruction: placement overlap, backing-cell, and
/// occupied-cell callers all rebuild through here instead of
/// re-flooring and re-mapping the face locally.
pub fn placed_at(
    id: u32,
    position: [f64; 3],
    face: i32,
    title: &str,
) -> Option<Painting> {
    let facing = facing_from_bedrock_face(face)?;
    let front = front_cell(position)?;
    Some(placed(id, front, facing, title))
}

/// Bounds an existing item frame blocks a painting candidate
/// with, from the frame mob's position (0.56 out from its
/// clicked cell centre, so the floored position is its front
/// cell) and Bedrock attached face. A wall frame keeps the
/// 1x1 hanging body placement always used for it. A floor or
/// ceiling frame has no painting facing, so it used to fall
/// out of the overlap check entirely and a painting could
/// be placed through it; in Bedrock a frame is a block
/// occupying its front cell, so that whole cell blocks.
/// `None` for a face outside 0..=5 and for a non-finite or
/// out-of-range position (see `front_cell`).
pub fn hanging_frame_bounds(
    position: [f64; 3],
    face: i32,
) -> Option<([f64; 3], [f64; 3])> {
    let front = front_cell(position)?;
    match face {
        0 | 1 => Some((
            front.map(f64::from),
            front.map(|v| f64::from(v) + 1.0),
        )),
        // The 1x1 hanging body in the front cell already
        // floored above, built as a box directly: going
        // through `placed_at(.., "")` re-floored the
        // position and resolved the empty title through
        // both motive table scans (exact, then normalized)
        // on every call, and even `candidate(..).bounds()`
        // built a whole `Painting` — cloning the shared
        // empty variant `Arc` (an atomic inc/dec pair) —
        // only to read its bounds. The overlap scan calls
        // this per frame per motive probe, so that was
        // pure overhead. A 1x1 body fills its front cell
        // except for the 0.0625 thickness against the wall
        // it hangs on (north/west faces hug the cell's
        // high side, south/east the low side); every
        // coordinate is dyadic, so this is bit-identical
        // to `candidate(..).bounds()` even at the i32
        // coordinate edge, which the regression tests pin
        // against the real `Painting::bounds` per face.
        2..=5 => {
            let mut lo = front.map(f64::from);
            let mut hi = lo.map(|v| v + 1.0);
            match face {
                2 => lo[2] = hi[2] - 0.0625,
                3 => hi[2] = lo[2] + 0.0625,
                4 => lo[0] = hi[0] - 0.0625,
                _ => hi[0] = lo[0] + 0.0625,
            }
            Some((lo, hi))
        }
        _ => None,
    }
}

/// `Painting.create`: select uniformly from the largest
/// survivors. Leave the entity RNG untouched when there is
/// no candidate. The candidate carries each probed variant
/// (id and size together, as vanilla sets the variant before
/// `survives`), so the closure never sees a size paired with
/// a stale motive.
/// The id is opaque here, so Bedrock motive titles (e.g. `"Kebab"`) work
/// unchanged. Non-positive sizes never fit, and on `false` the candidate
/// is left exactly as passed in, so a caller fallback stays valid.
pub fn select_variant<'a>(
    candidate: &mut Painting,
    variants: impl Iterator<Item = (&'a Arc<str>, i32, i32)>,
    mut survives: impl FnMut(&Painting) -> bool,
) -> bool {
    let original = (
        candidate.variant.clone(),
        candidate.width,
        candidate.height,
    );
    // Only the largest survivors can be picked, so probe
    // largest-area first (ties in table order) and stop at
    // the first area below the largest survivor: every
    // remaining variant is smaller still and could never be
    // picked, yet probing it costs a full `survives` (backing
    // + front cell lookups and the hanging-entity overlap
    // scan in production). On a wall that fits a 4x4 this
    // probes the five 4x4 motives instead of all 46; a wall
    // that fits only a 1x1 still probes everything, as it
    // must to prove no larger motive survives. The pick
    // below still indexes the survivors in table order, so
    // the uniform distribution and the RNG mapping are
    // exactly what probing in table order produced; only
    // the probe order (and the skipped smaller probes)
    // changes, and production `survives` is a pure read of
    // world/entity facts. No re-sort back to table order
    // is needed for the pick: every survivor has the same
    // (largest) area, the stack path below never moves
    // `entries` out of table order, and the overflow sort
    // breaks area ties by table index, so filtering the
    // survivors either way already yields them in table
    // order. The survivor count is tallied while probing
    // instead of rescanning `entries` for it afterwards; a
    // survivor is never invalidated later, because probing
    // is in descending area and stops below the largest
    // survivor. Entries live in a stack buffer (the
    // 46-motive production table fits, so placement
    // allocates no `Vec` for them; only a larger generic
    // pool spills to one), with each area precomputed once
    // instead of in every comparison and probe. A survivor
    // is marked by negating its area instead of carrying a
    // separate bool: areas are positive (non-positive sizes
    // were skipped), the stack group scan only runs while
    // no survivor exists yet, and the overflow scan reads
    // each area before probing it, so the sign is
    // unambiguous everywhere it is read. Dropping the bool
    // shrinks each entry from 40 to 32 bytes on 64-bit —
    // the stack buffer, every group-scan stride, and every
    // overflow sort move with it — for no extra operation:
    // marking is one negation where the bool store was.
    type Entry<'x> = (usize, &'x Arc<str>, i32, i32, i64);
    let mut stack: [Option<Entry<'_>>; 64] = [None; 64];
    let mut stack_len = 0usize;
    let mut overflow: Vec<Option<Entry<'_>>> = Vec::new();
    for (i, (id, w, h)) in variants.enumerate() {
        if w <= 0 || h <= 0 {
            continue;
        }
        let entry = Some((i, id, w, h, i64::from(w) * i64::from(h)));
        if stack_len < stack.len() {
            stack[stack_len] = entry;
            stack_len += 1;
        } else {
            if overflow.is_empty() {
                overflow.extend_from_slice(&stack[..]);
            }
            overflow.push(entry);
        }
    }
    // Captured before `entries` borrows `overflow` mutably:
    // the probe path below still needs to know which
    // buffer the entries live in.
    let stack_sized = overflow.is_empty();
    let entries: &mut [Option<Entry<'_>>] = if stack_sized {
        &mut stack[..stack_len]
    } else {
        &mut overflow
    };
    // Every slot in the slice is filled: the stack slice
    // stops at `stack_len`, and the overflow vec starts
    // from a full stack.
    let mut count = 0usize;
    if stack_sized {
        // Stack-sized pool (production's 46 motives): do not
        // sort at all. Repeatedly scan the still-unprobed
        // entries for the largest remaining area, collecting
        // that area's indices in table order in one pass,
        // probe just that group, and stop as soon as a group
        // has a survivor. Sorting moved every entry through
        // pdqsort comparisons even when the five 4x4 motives
        // survived and only they were probed; this scans the
        // 46 precomputed areas once for that wall, and once
        // per distinct area group (seven in the production
        // table) in the worst case where only a 1x1 fits and
        // every variant is probed anyway. Probe order/set,
        // survivor tally, and the table-order pick below are
        // exactly the sorted path's: groups are descending
        // area, indices within a group are table order, and
        // `entries` itself never moves. Areas are positive
        // (non-positive sizes were skipped above) and below
        // `i64::MAX` (a product of two positive `i32`s), so
        // 0 and `i64::MAX` bound the first scan.
        let mut ceiling = i64::MAX;
        loop {
            let mut group = [0usize; 64];
            let mut group_len = 0usize;
            let mut group_area = 0i64;
            for (index, slot) in entries.iter().enumerate() {
                let area = slot.as_ref().unwrap().4;
                if area >= ceiling || area < group_area {
                    continue;
                }
                if area > group_area {
                    group_area = area;
                    group_len = 0;
                }
                group[group_len] = index;
                group_len += 1;
            }
            if group_len == 0 {
                break;
            }
            for &index in &group[..group_len] {
                let entry = entries[index].as_mut().unwrap();
                (candidate.width, candidate.height) = (entry.2, entry.3);
                candidate.variant = entry.1.clone();
                if survives(candidate) {
                    entry.4 = -entry.4;
                    count += 1;
                }
            }
            if count > 0 {
                break;
            }
            ceiling = group_area;
        }
    } else {
        // Larger generic pool: repeated group scans could go
        // quadratic in the number of distinct areas, so sort
        // once instead, largest area first, ties in table
        // order, and stop below the largest survivor.
        entries.sort_unstable_by(|a, b| {
            let (a, b) = (a.as_ref().unwrap(), b.as_ref().unwrap());
            b.4.cmp(&a.4).then_with(|| a.0.cmp(&b.0))
        });
        let mut largest = 0i64;
        for slot in entries.iter_mut() {
            let entry = slot.as_mut().unwrap();
            let entry_area = entry.4;
            if entry_area < largest {
                break;
            }
            (candidate.width, candidate.height) = (entry.2, entry.3);
            candidate.variant = entry.1.clone();
            if survives(candidate) {
                entry.4 = -entry_area;
                largest = entry_area;
                count += 1;
            }
        }
    }
    if count == 0 {
        (candidate.variant, candidate.width, candidate.height) = original;
        return false;
    }
    let pick = random_source::entity()
        .next_int_bound(count as i32)
        .unwrap_or(0) as usize;
    // An out-of-range RNG result restores the candidate
    // instead of panicking on an index, like no survivor.
    let Some((id, width, height)) = entries
        .iter()
        .filter_map(|e| e.as_ref())
        .filter(|e| e.4 < 0)
        .nth(pick)
        .map(|e| (e.1.clone(), e.2, e.3))
    else {
        (candidate.variant, candidate.width, candidate.height) = original;
        return false;
    };
    (candidate.variant, candidate.width, candidate.height) = (id, width, height);
    true
}

/// `HangingEntity.survives`: every cell directly behind the painting has to
/// support it. The caller supplies the loaded block facts for each position.
/// `step` is the unit facing axis (`Painting::step`); anything else, or
/// non-finite/inverted bounds, cannot be supported — never vacuously true.
/// Test-only probe of the bounds-based reference path:
/// production support goes through `painting_ranges`, whose
/// integer ranges the regression test pins against this
/// path's cells (via `support_cells`) for every facing/size.
#[cfg(test)]
fn wall_support(
    (lo, hi): ([f64; 3], [f64; 3]),
    step: [i32; 3],
    mut supports: impl FnMut(i32, i32, i32) -> bool,
) -> bool {
    let Some(ranges) = support_cells((lo, hi), step, false) else {
        return false;
    };
    ranges_all(&ranges, &mut supports)
}

/// Backing cells of a placed painting: every wall cell
/// [`survives`] probes, so pop-off can test whether a
/// replaced block was one of them. Coverage reaching past
/// the i32 coordinate edge is clipped to the in-range cells
/// instead of dropping the whole list: a wide painting at
/// the edge still hangs on real in-range wall cells, and
/// losing one of those must pop it (an all-or-nothing empty
/// list made such a painting immortal to pop-off). Empty
/// only when no backing cell is in range at all (non-positive
/// size, or a front cell at the edge whose wall cells all lie
/// outside it; the body still occupies its front cell then,
/// but no wall can support it). Placement stays strict:
/// [`survives`] never clips, so a painting whose
/// backing reaches past the edge still cannot be placed.
pub fn backing_cells(painting: &Painting) -> Vec<[i32; 3]> {
    painting_ranges(painting, true, true)
        .map(|ranges| collect_cells(&ranges))
        .unwrap_or_default()
}

/// Cells the painting body occupies (the front cells, one step
/// out from [`backing_cells`]): bounds deflated like the support
/// box, so an edge landing exactly on a cell boundary (even
/// sizes) does not claim the neighbouring cell. Like
/// [`backing_cells`], coverage past the i32 coordinate edge is
/// clipped to the in-range cells so pop-off still fires for a
/// solid block appearing in a real front cell of an edge
/// painting; empty only for non-positive size or coverage
/// wholly outside the range. Placement needs every one free
/// of solid blocks and pop-off fires when a solid block
/// appears in any of them.
pub fn occupied_cells(painting: &Painting) -> Vec<[i32; 3]> {
    occupied_ranges(painting, true)
        .map(|ranges| collect_cells(&ranges))
        .unwrap_or_default()
}

/// [`occupied_cells`] as axis ranges, so `survives` can probe
/// the front cells without allocating the list it would only
/// iterate once: `select_variant` probes every motive, so the
/// old list-per-probe cost two `Vec` allocations (backing +
/// occupied) for each of the 46 variants per placement.
/// `clip` follows [`backing_cells`]: pop-off lists clip,
/// placement (`survives`) does not.
fn occupied_ranges(
    painting: &Painting,
    clip: bool,
) -> Option<[RangeInclusive<i32>; 3]> {
    painting_ranges(painting, false, clip)
}

/// [`occupied_ranges`] over precomputed bounds: the
/// bounds-based reference path, kept for sizes past the
/// integer fast path in `painting_ranges` (and as the
/// reference its regression test compares against). The
/// caller owns the non-positive-size check.
fn occupied_ranges_from_bounds(
    (lo, hi): ([f64; 3], [f64; 3]),
    clip: bool,
) -> Option<[RangeInclusive<i32>; 3]> {
    let (dlo, dhi) = (lo.map(|v| v + 1.0e-7), hi.map(|v| v - 1.0e-7));
    cell_ranges(dlo, dhi, clip)
}

/// Backing (`backing = true`) or occupied axis ranges of a
/// painting, computed in integer cell arithmetic instead of
/// through `Painting::bounds`: `select_variant` probes up to
/// all 46 motives per placement, and each probe used to build the
/// f64 bounds twice (backing + occupied), shift/deflate
/// them, and run twelve `floor`/`ceil` plus finiteness and
/// span-cap checks in `cell_ranges` to recover ranges that
/// are exact integers by construction. A painting's
/// coverage is its front cell extended along its left axis
/// by `width` cells and up by `height` cells, with even
/// sizes shifted one cell toward left/up (the
/// `Painting::bounds` parity: the centre offset is 0.5 for
/// even sizes, so coverage starts at
/// `pos - size / 2 + 1` toward left/up and at
/// `pos - size / 2` toward right/down, `size / 2` being
/// integer division); on the step axis the body sits in the
/// front cell and the backing cells sit one step behind it.
/// `clip` follows [`backing_cells`]: pop-off lists clip to
/// the i32 coordinate range, placement (`survives`) does
/// not. Sizes past 64 (no motive is past 4; only a generic
/// `select_variant` pool or a corrupt placed painting could
/// carry one) keep the bounds-based path, so its span cap
/// and edge behaviour for absurd sizes are unchanged; at
/// 64x64 the cell total is exactly that path's 4096 cap.
/// The regression test pins these ranges against the
/// bounds-based reference for every facing, sizes through
/// the fast-path limit, and edge positions, clipped and not.
/// Non-positive sizes are rejected here, at the owner:
/// the integer spans below would otherwise come out empty
/// (`start > end`) inside a `Some`, and `ranges_all` over
/// empty ranges passes vacuously — the one degenerate
/// path in this module that did not reject up front, held
/// back only by a guard repeated at every caller.
fn painting_ranges(
    painting: &Painting,
    backing: bool,
    clip: bool,
) -> Option<[RangeInclusive<i32>; 3]> {
    let (width, height) = (painting.width, painting.height);
    if width <= 0 || height <= 0 {
        return None;
    }
    if width > 64 || height > 64 {
        return if backing {
            support_cells(painting.bounds(), painting.step(), clip)
        } else {
            occupied_ranges_from_bounds(painting.bounds(), clip)
        };
    }
    let step = painting.step();
    let left = painting.left();
    // Inclusive [start, end] per axis, in i64 so coverage
    // past the i32 edge is detected/clipped, not wrapped.
    let mut spans = [[0i64; 2]; 3];
    for axis in 0..3 {
        let pos = i64::from(painting.pos[axis]);
        spans[axis] = if step[axis] != 0 {
            let cell = if backing {
                pos - i64::from(step[axis])
            } else {
                pos
            };
            [cell, cell]
        } else if left[axis] != 0 {
            let size = i64::from(width);
            let start = if left[axis] > 0 {
                pos - size / 2 + i64::from(width % 2 == 0)
            } else {
                pos - size / 2
            };
            [start, start + size - 1]
        } else {
            // The vertical axis: up is the positive direction.
            let size = i64::from(height);
            let start = pos - size / 2 + i64::from(height % 2 == 0);
            [start, start + size - 1]
        };
    }
    let mut ranges = [0i32..=0i32, 0i32..=0i32, 0i32..=0i32];
    for (axis, [mut start, mut end]) in spans.into_iter().enumerate() {
        if clip {
            if end < i64::from(i32::MIN) || start > i64::from(i32::MAX) {
                return None;
            }
            start = start.max(i64::from(i32::MIN));
            end = end.min(i64::from(i32::MAX));
        } else if start < i64::from(i32::MIN) || end > i64::from(i32::MAX) {
            return None;
        }
        ranges[axis] = start as i32..=end as i32;
    }
    Some(ranges)
}

/// Every cell in `ranges`, x outermost then y then z — the
/// order the collected lists and the support/front probes
/// have always used. The axes are walked with `i64`
/// counters instead of cloned `RangeInclusive` iterators:
/// `survives` probes these ranges for up to all 46 motives
/// per placement, and the inclusive iterator's
/// exhausted-flag/overflow checks (plus a clone per outer
/// step) cost more than the cell work itself. `i64`
/// counters also step past an `i32::MAX` end without
/// wrapping, and an empty axis (`start > end`) still
/// yields no cells — checked before the capacity product,
/// whose per-axis spans for a reversed extreme axis
/// (`i32::MAX..=i32::MIN` on all three) overflowed `u64`
/// in debug and preallocated for zero cells in release.
/// Preallocation is capped at the 4096-cell painting bound
/// (`cell_ranges`' cap, the most `painting_ranges` ever
/// hands here); a larger generic range grows as it fills
/// instead of aborting on one huge upfront allocation.
fn collect_cells(ranges: &[RangeInclusive<i32>; 3]) -> Vec<[i32; 3]> {
    if ranges.iter().any(|r| r.start() > r.end()) {
        return Vec::new();
    }
    let capacity = ranges
        .iter()
        .map(|r| u64::from(r.end().abs_diff(*r.start())) + 1)
        .fold(1u64, |acc, span| acc.saturating_mul(span))
        .min(4096) as usize;
    let mut cells = Vec::with_capacity(capacity);
    let (x0, x1) = (
        i64::from(*ranges[0].start()),
        i64::from(*ranges[0].end()),
    );
    let (y0, y1) = (
        i64::from(*ranges[1].start()),
        i64::from(*ranges[1].end()),
    );
    let (z0, z1) = (
        i64::from(*ranges[2].start()),
        i64::from(*ranges[2].end()),
    );
    let mut x = x0;
    while x <= x1 {
        let mut y = y0;
        while y <= y1 {
            let mut z = z0;
            while z <= z1 {
                cells.push([x as i32, y as i32, z as i32]);
                z += 1;
            }
            y += 1;
        }
        x += 1;
    }
    cells
}

/// `probe` over every cell in `ranges` (same order as
/// [`collect_cells`]), short-circuiting on the first `false`
/// exactly like `Iterator::all` over the collected list did.
/// Same `i64`-counter walk as `collect_cells`, for the same
/// reason; an empty axis probes nothing and passes, as the
/// iterator walk did.
fn ranges_all(
    ranges: &[RangeInclusive<i32>; 3],
    probe: &mut impl FnMut(i32, i32, i32) -> bool,
) -> bool {
    let (x0, x1) = (
        i64::from(*ranges[0].start()),
        i64::from(*ranges[0].end()),
    );
    let (y0, y1) = (
        i64::from(*ranges[1].start()),
        i64::from(*ranges[1].end()),
    );
    let (z0, z1) = (
        i64::from(*ranges[2].start()),
        i64::from(*ranges[2].end()),
    );
    let mut x = x0;
    while x <= x1 {
        let mut y = y0;
        while y <= y1 {
            let mut z = z0;
            while z <= z1 {
                if !probe(x as i32, y as i32, z as i32) {
                    return false;
                }
                z += 1;
            }
            y += 1;
        }
        x += 1;
    }
    true
}

/// The entity half of `HangingEntity.survives`: a candidate may
/// not intersect another hanging entity's bounds. Strict AABB
/// intersection, so paintings on opposite walls of a one-block
/// gap (same front cell, disjoint thin boxes) still coexist,
/// while a perpendicular neighbour in the same cell does not.
/// Non-positive sizes have no body and never overlap.
#[cfg(test)]
fn bounds_overlap(a: &Painting, b: &Painting) -> bool {
    if b.width <= 0 || b.height <= 0 {
        return false;
    }
    bounds_overlap_box(a, b.bounds())
}

/// [`bounds_overlap`] against a raw box, for hanging
/// blockers that are not paintings (see
/// [`hanging_frame_bounds`]). Same strict intersection, so
/// a box merely touching the painting's edge does not block.
/// A degenerate, inverted, or non-finite box has no body and
/// never blocks: without the guard a zero-thickness plane
/// (or an inverted box) inside the painting would satisfy
/// both strict comparisons and block placement.
pub fn bounds_overlap_box(
    a: &Painting,
    (blo, bhi): ([f64; 3], [f64; 3]),
) -> bool {
    if a.width <= 0 || a.height <= 0 {
        return false;
    }
    if (0..3).any(|i| {
        !blo[i].is_finite() || !bhi[i].is_finite() || blo[i] >= bhi[i]
    }) {
        return false;
    }
    let (alo, ahi) = a.bounds();
    (0..3).all(|i| alo[i] < bhi[i] && blo[i] < ahi[i])
}

/// calculateSupportBox cells: bounds moved half a block into
/// the wall and deflated, or `None` for a non-unit step or
/// non-finite/inverted/degenerate bounds. `clip` is only for
/// the pop-off cell lists ([`backing_cells`]); placement
/// passes `false` so backing past the coordinate edge fails
/// instead of being silently dropped.
fn support_cells(
    (lo, hi): ([f64; 3], [f64; 3]),
    step: [i32; 3],
    clip: bool,
) -> Option<[RangeInclusive<i32>; 3]> {
    let unit_axis = step.iter().filter(|&&s| s != 0).count() == 1
        && step.iter().all(|&s| (-1..=1).contains(&s));
    if !unit_axis || (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i] > hi[i]) {
        return None;
    }
    let s = step.map(f64::from);
    let (slo, shi) = (
        std::array::from_fn::<f64, 3, _>(|i| lo[i] - s[i] * 0.5 + 1.0e-7),
        std::array::from_fn::<f64, 3, _>(|i| hi[i] - s[i] * 0.5 - 1.0e-7),
    );
    cell_ranges(slo, shi, clip)
}

/// Cells touched by an already-deflated box, or `None` when the
/// box is empty or not painting-sized. Degenerate/thin bounds
/// deflate to an empty box; without the empty check the scan
/// would visit zero cells and pass vacuously. Floored cells
/// must be real block coordinates and the scan bounded:
/// `as i32` saturates, so absurd bounds (e.g. 1e300) would
/// otherwise probe one wrong cell, while merely huge in-range
/// bounds would loop over billions of cells. A painting is at
/// most 4x4, so its boxes touch at most 5x5x2 cells; the cap
/// is far above that and only rejects non-painting bounds.
/// The high edge is exclusive (`ceil(hi) - 1`, not
/// `floor(hi)`): callers deflate by 1e-7 so a boundary-touching
/// neighbour cell is not claimed, but at large coordinates
/// (which `front_cell` accepts up to the i32 edge) that
/// deflation is below one f64 ulp and rounds away, leaving
/// `hi` exactly on the boundary — `floor` would then claim
/// the neighbour cell (or, at `i32::MAX`, reject the box as
/// out of range) for a painting that fits in one cell.
/// With `clip`, a box reaching past the i32 edge keeps its
/// in-range cells (pop-off lists only; see [`backing_cells`])
/// and is `None` only when wholly outside on some axis; the
/// size cap then applies to the clipped span, so a box
/// spanning the whole coordinate range is still rejected
/// instead of scanning billions of cells.
fn cell_ranges(
    lo: [f64; 3],
    hi: [f64; 3],
    clip: bool,
) -> Option<[RangeInclusive<i32>; 3]> {
    if (0..3).any(|i| lo[i] > hi[i]) {
        return None;
    }
    let mut ranges = [0i32..=0i32, 0i32..=0i32, 0i32..=0i32];
    let mut total: u64 = 1;
    for i in 0..3 {
        let (mut a, mut b) = (lo[i].floor(), hi[i].ceil() - 1.0);
        if !a.is_finite() || !b.is_finite() || a > b {
            return None;
        }
        if clip {
            if b < f64::from(i32::MIN) || a > f64::from(i32::MAX) {
                return None;
            }
            a = a.max(f64::from(i32::MIN));
            b = b.min(f64::from(i32::MAX));
        } else if a < f64::from(i32::MIN) || b > f64::from(i32::MAX) {
            return None;
        }
        let (a, b) = (a as i32, b as i32);
        total = match total.checked_mul(u64::from(b.abs_diff(a)) + 1) {
            Some(t) if t <= 4096 => t,
            _ => return None,
        };
        ranges[i] = a..=b;
    }
    Some(ranges)
}

/// `HangingEntity.survives` composed from the painting itself:
/// every backing cell supports it (ranges derived from the
/// painting itself, so the caller cannot pass a mismatched
/// step sign or stale bounds) and every cell the painting
/// body occupies is free. Non-positive sizes never survive.
/// This is the closure `select_variant` expects.
pub fn survives(
    painting: &Painting,
    mut supports: impl FnMut(i32, i32, i32) -> bool,
    mut front_free: impl FnMut(i32, i32, i32) -> bool,
) -> bool {
    // One ranges computation per probe, not two: the
    // backing ranges are the occupied ranges shifted one
    // cell against the step axis, and nothing else differs.
    // On the integer fast path both spans are built from
    // the same left/up coverage and only the step-axis cell
    // moves; on the bounds path past 64 the support box is
    // the body box shifted half a block into the wall, so
    // its wall-parallel deflated edges — hence ranges, span
    // cap, and strict edge rejection — are the occupied
    // ones verbatim, and its step-axis range is the front
    // cell shifted the same one cell. `select_variant`
    // probes up to all 46 motives per placement, so the
    // second `painting_ranges` (step/left lookup, span
    // build, edge checks; f64 bounds past 64) was pure
    // overhead on every probe. Probe order is unchanged:
    // every backing cell first, then every front cell, each
    // short-circuiting on the first failure, and a backing
    // cell past the i32 edge (checked shift below) rejects
    // before any probe, exactly as the strict backing
    // ranges returning `None` did. The regression test pins
    // the probed cells against `backing_cells`/
    // `occupied_cells` per facing/size and the edge and
    // past-64 cases separately.
    let Some(occupied) = painting_ranges(painting, false, false) else {
        return false;
    };
    let step = painting.step();
    // `step` is always a unit axis (`facing & 3`), so
    // exactly one component is non-zero.
    let axis = step.iter().position(|&s| s != 0).unwrap();
    let mut backing = occupied.clone();
    let (Some(start), Some(end)) = (
        backing[axis].start().checked_sub(step[axis]),
        backing[axis].end().checked_sub(step[axis]),
    ) else {
        return false;
    };
    backing[axis] = start..=end;
    ranges_all(&backing, &mut supports)
        && ranges_all(&occupied, &mut front_free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_includes_each_backing_cell_but_not_the_outer_edge() {
        let bounds = ([0.0, 63.0, 10.0], [2.0, 65.0, 10.0625]);
        let step = [0, 0, 1];
        assert!(wall_support(bounds, step, |x, y, z| {
            (0..2).contains(&x) && (63..65).contains(&y) && z == 9
        }));
        for missing in [(0, 63), (0, 64), (1, 63), (1, 64)] {
            assert!(!wall_support(bounds, step, |x, y, _| (x, y) != missing));
        }
    }

    #[test]
    fn degenerate_bounds_are_never_vacuously_supported() {
        // Zero-size and sub-deflate-thickness boxes must not pass
        // just because no backing cell is ever visited.
        assert!(!wall_support(
            ([1.0, 64.0, 1.0], [1.0, 64.0, 1.0]),
            [0, 0, 1],
            |_, _, _| true
        ));
        assert!(!wall_support(
            ([0.0, 64.0, 10.0], [1.0e-8, 65.0, 10.0625]),
            [0, 0, 1],
            |_, _, _| true
        ));
    }

    #[test]
    fn absurd_or_huge_bounds_are_rejected_without_probing_cells() {
        // Out-of-i32 bounds must not saturate into a single wrong
        // cell, and huge in-range bounds must not scan billions
        // of cells; neither may call `supports` at all.
        let mut probes = 0;
        assert!(!wall_support(
            ([1.0e300, 64.0, 10.0], [2.0e300, 65.0, 10.0625]),
            [0, 0, 1],
            |_, _, _| {
                probes += 1;
                true
            }
        ));
        assert!(!wall_support(
            ([0.0, 64.0, 10.0], [1.0e9, 65.0, 10.0625]),
            [0, 0, 1],
            |_, _, _| {
                probes += 1;
                true
            }
        ));
        assert_eq!(probes, 0);
    }

    #[test]
    fn survives_checks_the_backing_cell_and_the_front_cell() {
        // South-facing 1x1 in front cell (0, 64, 0): support is
        // the wall cell behind at z=-1, body occupies z=0.
        let painting = candidate(1, [0, 64, 0], 0);
        assert!(survives(
            &painting,
            |x, y, z| (x, y, z) == (0, 64, -1),
            |x, y, z| (x, y, z) == (0, 64, 0),
        ));
        // Support on the front side does not count.
        assert!(!survives(
            &painting,
            |x, y, z| (x, y, z) == (0, 64, 0),
            |_, _, _| true,
        ));
        // A blocked front cell does not survive either.
        assert!(!survives(
            &painting,
            |_, _, _| true,
            |x, y, z| (x, y, z) != (0, 64, 0),
        ));
    }

    #[test]
    fn survives_even_size_covers_left_and_up_cells() {
        // South-facing 2x2 at pos (0, 64, 0): bounds parity
        // shifts coverage to x in {0, 1}, y in {64, 65}.
        let mut painting = candidate(2, [0, 64, 0], 0);
        (painting.width, painting.height) = (2, 2);
        let wall = |x: i32, y: i32, z: i32| {
            (0..2).contains(&x) && (64..66).contains(&y) && z == -1
        };
        let front = |x: i32, y: i32, z: i32| {
            (0..2).contains(&x) && (64..66).contains(&y) && z == 0
        };
        assert!(survives(&painting, wall, front));
        // Losing the top-right backing cell breaks it.
        assert!(!survives(
            &painting,
            |x, y, z| wall(x, y, z) && (x, y) != (1, 65),
            front,
        ));
        // Non-positive sizes never survive, even on a full wall.
        (painting.width, painting.height) = (0, 2);
        assert!(!survives(&painting, |_, _, _| true, |_, _, _| true));
    }

    #[test]
    fn select_variant_with_survives_falls_back_to_the_fitting_motive() {
        // Wall fits a 1x1 only: the 2x2's extra backing cells
        // are missing, so selection must land on the 1x1.
        let mut painting = candidate(4, [0, 64, 0], 0);
        let variants = [(Arc::from("Match"), 2, 2), (Arc::from("Kebab"), 1, 1)];
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| survives(
                p,
                |x, y, z| (x, y, z) == (0, 64, -1),
                |_, _, _| true,
            ),
        ));
        assert_eq!(&*painting.variant, "Kebab");
    }

    #[test]
    fn the_largest_surviving_variant_wins_even_if_a_larger_one_is_registered() {
        let mut painting = candidate(3, [0, 64, 0], 0);
        let variants = [
            (Arc::from("small"), 1, 1),
            (Arc::from("blocked"), 4, 4),
            (Arc::from("wide"), 3, 1),
        ];
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| p.height <= 2,
        ));
        assert_eq!(&*painting.variant, "wide");
        assert_eq!((painting.width, painting.height), (3, 1));
    }

    #[test]
    fn bedrock_face_maps_to_painting_facing_and_backing_cells_cover_the_wall() {
        assert_eq!(facing_from_bedrock_face(2), Some(2));
        assert_eq!(facing_from_bedrock_face(3), Some(0));
        assert_eq!(facing_from_bedrock_face(4), Some(1));
        assert_eq!(facing_from_bedrock_face(5), Some(3));
        assert_eq!(facing_from_bedrock_face(0), None);
        assert_eq!(facing_from_bedrock_face(1), None);
        // South-facing Match (2x2) in front cell (0, 64, 0):
        // backing wall is x in {0, 1}, y in {64, 65}, z = -1.
        let painting = placed(7, [0, 64, 0], 0, "Match");
        assert_eq!((painting.width, painting.height), (2, 2));
        let mut cells = backing_cells(&painting);
        cells.sort();
        assert_eq!(
            cells,
            vec![[0, 64, -1], [0, 65, -1], [1, 64, -1], [1, 65, -1]]
        );
        // Legacy lower-case / unknown titles: real size for the
        // former, 1x1 fallback for the latter.
        assert_eq!(motive_size("wanderer"), Some((1, 2)));
        let unknown = placed(8, [0, 64, 0], 0, "");
        assert_eq!((unknown.width, unknown.height), (1, 1));
        // Unknown and corrupt-long titles rebuild as the
        // rendered Kebab fallback, not the raw stored title.
        assert_eq!(&*unknown.variant, "Kebab");
        let corrupt = placed(8, [0, 64, 0], 0, &"Wanderer".repeat(16));
        assert_eq!(&*corrupt.variant, "Kebab");
        assert_eq!((corrupt.width, corrupt.height), (1, 1));
        assert_eq!(backing_cells(&unknown), vec![[0, 64, -1]]);
        assert_eq!(bedrock_variants().len(), BEDROCK_MOTIVES.len());
    }

    #[test]
    fn motive_table_is_the_full_1_21_50_placeable_pool() {
        // 26 pre-1.21 + 20 Tricky Trials canvases; the four
        // elemental paintings are sized but never placeable.
        assert_eq!(BEDROCK_MOTIVES.len(), 46);
        assert_eq!(motive_size("Meditative"), Some((1, 1)));
        assert_eq!(motive_size("Prairie_Ride"), Some((1, 2)));
        assert_eq!(motive_size("Baroque"), Some((2, 2)));
        assert_eq!(motive_size("Bouquet"), Some((3, 3)));
        assert_eq!(motive_size("Backyard"), Some((3, 4)));
        assert_eq!(motive_size("Changing"), Some((4, 2)));
        assert_eq!(motive_size("Unpacked"), Some((4, 4)));
        assert_eq!(motive_size("Earth"), Some((2, 2)));
        assert!(!bedrock_variants()
            .iter()
            .any(|(id, _, _)| &**id == "Earth"));
        // Legacy / Java-id stored forms resolve to real sizes.
        assert_eq!(motive_size("skull_and_roses"), Some((2, 2)));
        assert_eq!(motive_size("minecraft:prairie_ride"), Some((1, 2)));
        assert_eq!(motive_size("seaside"), Some((2, 1)));
        assert_eq!(motive_size("creebet"), Some((2, 1)));
        // Stored legacy/Java forms canonicalize to the exact
        // AddPainting title; unknown/empty falls back to Kebab.
        assert_eq!(canonical_title("wanderer"), "Wanderer");
        assert_eq!(canonical_title("skull_and_roses"), "SkullAndRoses");
        assert_eq!(canonical_title("minecraft:prairie_ride"), "Prairie_Ride");
        assert_eq!(canonical_title("seaside"), "Sea");
        assert_eq!(canonical_title("creebet"), "Creebet");
        // The old velors spelling is a stored-form alias only:
        // it canonicalizes to the real Bedrock title and is
        // never itself in the placeable pool sent to clients.
        assert_eq!(canonical_title("Creeber"), "Creebet");
        assert_eq!(motive_size("creeber"), Some((2, 1)));
        assert!(bedrock_variants()
            .iter()
            .any(|(id, w, h)| &**id == "Creebet" && (*w, *h) == (2, 1)));
        assert!(!bedrock_variants()
            .iter()
            .any(|(id, _, _)| &**id == "Creeber"));
        assert_eq!(canonical_title("Earth"), "Earth");
        // Display forms (spaces/hyphens) resolve too, with
        // their real sizes, not the 1x1 Kebab fallback.
        assert_eq!(canonical_title("Skull and Roses"), "SkullAndRoses");
        assert_eq!(canonical_title("Donkey Kong"), "DonkeyKong");
        assert_eq!(canonical_title("Prairie Ride"), "Prairie_Ride");
        assert_eq!(canonical_title("burning-skull"), "BurningSkull");
        assert_eq!(motive_size("Donkey Kong"), Some((4, 3)));
        assert_eq!(motive_size("Aztec 2"), Some((1, 1)));
        assert_eq!(
            &*placed(18, [0, 64, 0], 0, "Donkey Kong").variant,
            "DonkeyKong"
        );
        assert_eq!(canonical_title(""), "Kebab");
        assert_eq!(canonical_title("not_a_motive"), "Kebab");
        // A foreign namespace is a different motive, not a
        // vanilla alias: no size, no canonical title, and a
        // placed one keeps the 1x1 fallback instead of
        // inheriting the vanilla canvas's coverage. Only
        // `minecraft:` (any case) resolves.
        assert_eq!(motive_size("custom:earth"), None);
        assert_eq!(motive_size("a:b:kebab"), None);
        assert_eq!(canonical_title("custom:wanderer"), "Kebab");
        assert_eq!(
            (placed(19, [0, 64, 0], 0, "custom:bouquet").width,
             placed(19, [0, 64, 0], 0, "custom:bouquet").height),
            (1, 1)
        );
        assert_eq!(motive_size("Minecraft:Wanderer"), Some((1, 2)));
        // Only underscores/spaces/hyphens are separators: stray
        // punctuation, a second colon, or non-ASCII letters are
        // an unknown motive (1x1/Kebab fallback), not a vanilla
        // alias with the real canvas's size and title.
        assert_eq!(motive_size("Wanderer!"), None);
        assert_eq!(motive_size("skull/and/roses"), None);
        assert_eq!(motive_size("minecraft::wanderer"), None);
        assert_eq!(motive_size("minecraft:wanderer:"), None);
        assert_eq!(canonical_title("wanderer!"), "Kebab");
        // Tab/newline are not display separators, and the
        // namespace colon takes no padding.
        assert_eq!(motive_size("Wan\tderer"), None);
        assert_eq!(canonical_title("Skull\tand\tRoses"), "Kebab");
        assert_eq!(motive_size("minecraft :wanderer"), None);
        assert_eq!(motive_size("minecraft: wanderer"), None);
        assert_eq!(motive_size("minecraft:\twanderer"), None);
        // Separators only join word parts, and only spaces pad
        // the outside: leading/trailing/doubled separators and
        // tab/newline padding are unknown, not a vanilla alias.
        assert_eq!(motive_size("_wanderer"), None);
        assert_eq!(motive_size("wanderer_"), None);
        assert_eq!(motive_size("skull__and_roses"), None);
        assert_eq!(motive_size("minecraft:_wanderer"), None);
        assert_eq!(canonical_title("\twanderer"), "Kebab");
        assert_eq!(motive_size("wanderer\n"), None);
        assert_eq!(motive_size(" wanderer "), Some((1, 2)));
        assert_eq!(motive_size("skull-and-roses"), Some((2, 2)));
        assert_eq!(
            (placed(22, [0, 64, 0], 0, "Bouquet!").width,
             placed(22, [0, 64, 0], 0, "Bouquet!").height),
            (1, 1)
        );
        assert_eq!(&*placed(17, [0, 64, 0], 0, "wanderer").variant, "Wanderer");
        // A 3x3 hangs on all nine backing cells, centred on the
        // front cell (odd size: no parity shift).
        let painting = placed(9, [0, 64, 0], 0, "Bouquet");
        let mut cells = backing_cells(&painting);
        cells.sort();
        assert_eq!(cells.len(), 9);
        assert_eq!(cells.first(), Some(&[-1, 63, -1]));
        assert_eq!(cells.last(), Some(&[1, 65, -1]));
    }

    #[test]
    fn canonical_titles_resolve_to_themselves_and_long_titles_are_rejected() {
        // Every table title (placeable and elemental) is its
        // own canonical form at its table size: the exact-match
        // fast path in `find_motive` must not return a
        // neighbouring entry (e.g. Aztec for Aztec2).
        for &(name, w, h) in BEDROCK_MOTIVES.iter().chain(UNPLACEABLE_MOTIVES) {
            assert_eq!(canonical_title(name), name);
            assert_eq!(motive_size(name), Some((w, h)));
        }
        // The longest accepted stored form is `minecraft:`
        // plus the longest key letter-spaced (35 bytes);
        // anything longer is unknown, rejected before a
        // normalized key is allocated for it.
        assert_eq!(
            canonical_title("minecraft:s k u l l a n d r o s e s"),
            "SkullAndRoses"
        );
        assert_eq!(motive_size(&"x".repeat(36)), None);
        assert_eq!(canonical_title(&"Wanderer".repeat(16)), "Kebab");
    }

    #[test]
    fn unbounded_space_padding_is_rejected_before_trimming() {
        // Regression: the length guard used to run after
        // `trim_matches(' ')`, so a corrupt stored motive
        // padded with unbounded spaces was scanned end to
        // end by the trim on every lookup and then accepted
        // as the real canvas. The guard now runs first
        // (35-byte longest form plus one padding space on
        // each side), so such titles are unknown (1x1/Kebab
        // fallback) without the scan.
        let padded = format!(
            "{}wanderer{}",
            " ".repeat(10_000),
            " ".repeat(10_000)
        );
        assert_eq!(motive_size(&padded), None);
        assert_eq!(canonical_title(&padded), "Kebab");
        assert_eq!(motive_size(&" ".repeat(10_000)), None);
        // One padding space on each side of even the
        // longest accepted form (37 bytes in all) still
        // resolves, as does ordinary single-space padding.
        assert_eq!(
            canonical_title(" minecraft:s k u l l a n d r o s e s "),
            "SkullAndRoses"
        );
        assert_eq!(motive_size(" wanderer "), Some((1, 2)));
        // Past the bound is refused even when the core is
        // a real motive under the padding.
        assert_eq!(
            motive_size(&format!("{}wanderer", " ".repeat(30))),
            None
        );
    }

    #[test]
    fn occupied_cells_are_the_front_cells_and_overlap_is_by_bounds() {
        // South-facing Match (2x2) in front cell (0, 64, 0):
        // body cells mirror the backing wall one step south.
        let painting = placed(10, [0, 64, 0], 0, "Match");
        let mut cells = occupied_cells(&painting);
        cells.sort();
        assert_eq!(
            cells,
            vec![[0, 64, 0], [0, 65, 0], [1, 64, 0], [1, 65, 0]]
        );
        assert!(cells.iter().all(|c| !backing_cells(&painting).contains(c)));
        // A second painting over the same wall area overlaps;
        // one clear of it does not.
        let same_wall = placed(11, [1, 65, 0], 0, "Kebab");
        assert!(bounds_overlap(&painting, &same_wall));
        let clear = placed(12, [3, 64, 0], 0, "Kebab");
        assert!(!bounds_overlap(&painting, &clear));
        // Opposite walls of a one-block gap share the front cell
        // but their thin boxes are disjoint: no overlap.
        let south = placed(13, [0, 64, 0], 0, "Kebab");
        let north = placed(14, [0, 64, 0], 2, "Kebab");
        assert_eq!(occupied_cells(&south), occupied_cells(&north));
        assert!(!bounds_overlap(&south, &north));
        // Perpendicular neighbour in the same cell does intersect.
        let east = placed(15, [0, 64, 0], 3, "Kebab");
        assert!(bounds_overlap(&south, &east));
        // Non-positive sizes occupy nothing and overlap nothing.
        let mut degenerate = candidate(16, [0, 64, 0], 0);
        degenerate.width = 0;
        assert!(occupied_cells(&degenerate).is_empty());
        assert!(!bounds_overlap(&degenerate, &south));
    }

    #[test]
    fn even_size_parity_and_backing_hold_for_every_facing() {
        // Match (2x2) in front cell (0, 64, 0): even width
        // shifts coverage toward the painting's left, even
        // height upward, and backing is one cell behind the
        // facing step. (facing, backing x range, backing z
        // range, occupied wall-axis value)
        let cases: [(u8, [i32; 2], [i32; 2], i32); 4] = [
            // South: left is east, wall at z=-1, body z=0.
            (0, [0, 1], [-1, -1], 0),
            // West: left is south, wall at x=1, body x=0.
            (1, [1, 1], [0, 1], 0),
            // North: left is west, wall at z=1, body z=0.
            (2, [-1, 0], [1, 1], 0),
            // East: left is north, wall at x=-1, body x=0.
            (3, [-1, -1], [-1, 0], 0),
        ];
        for (facing, xs, zs, body) in cases {
            let painting = placed(20, [0, 64, 0], facing, "Match");
            let mut backing = backing_cells(&painting);
            backing.sort();
            let mut occupied = occupied_cells(&painting);
            occupied.sort();
            let mut want_backing = Vec::new();
            let mut want_occupied = Vec::new();
            for x in xs[0]..=xs[1] {
                for y in 64..=65 {
                    for z in zs[0]..=zs[1] {
                        want_backing.push([x, y, z]);
                    }
                }
            }
            // Occupied mirrors backing one step out of the wall:
            // same wall-parallel span, wall axis at the body
            // value instead of the wall value.
            for cell in &want_backing {
                let mut front = *cell;
                if xs[0] == xs[1] {
                    front[0] = body;
                } else {
                    front[2] = body;
                }
                want_occupied.push(front);
            }
            want_backing.sort();
            want_occupied.sort();
            assert_eq!(backing, want_backing, "facing {facing}");
            assert_eq!(occupied, want_occupied, "facing {facing}");
            // Full wall + free front survives; losing any one
            // backing cell breaks it, for every facing.
            assert!(survives(
                &painting,
                |x, y, z| backing.contains(&[x, y, z]),
                |x, y, z| occupied.contains(&[x, y, z]),
            ));
            for missing in &backing {
                assert!(!survives(
                    &painting,
                    |x, y, z| [x, y, z] != *missing,
                    |_, _, _| true,
                ));
            }
        }
    }

    #[test]
    fn select_variant_failure_restores_candidate_and_skips_bad_sizes() {
        // No survivor: candidate size and variant are exactly
        // as passed in, so the caller's fallback stays valid;
        // non-positive variant sizes never fit even on a
        // perfect wall.
        let mut painting = placed(21, [0, 64, 0], 0, "Wanderer");
        let variants = [
            (Arc::from("flat"), 0, 4),
            (Arc::from("negative"), 4, -1),
            (Arc::from("Match"), 2, 2),
        ];
        assert!(!select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| p.width <= 0 || p.height <= 0,
        ));
        assert_eq!(&*painting.variant, "Wanderer");
        assert_eq!((painting.width, painting.height), (1, 2));
        // Empty variant pool is also a clean failure.
        assert!(!select_variant(
            &mut painting,
            std::iter::empty(),
            |_| true,
        ));
        assert_eq!((painting.width, painting.height), (1, 2));
    }

    #[test]
    fn floor_and_ceiling_frames_block_painting_candidates() {
        // Floor frame in front cell (0, 64, 0): mob position
        // 0.56 above the clicked cell centre (0.5, 63.5, 0.5).
        let floor_frame =
            hanging_frame_bounds([0.5, 64.06, 0.5], 1).unwrap();
        assert_eq!(floor_frame, ([0.0, 64.0, 0.0], [1.0, 65.0, 1.0]));
        // A south-facing painting candidate in that cell
        // overlaps it, on any wall of the cell.
        for facing in 0..4 {
            let candidate = placed(30, [0, 64, 0], facing, "Kebab");
            assert!(
                bounds_overlap_box(&candidate, floor_frame),
                "facing {facing}"
            );
        }
        // One cell up or one cell clear, it does not block:
        // selection can still fall back to a motive that
        // avoids the frame's cell.
        let above = placed(31, [0, 65, 0], 0, "Kebab");
        assert!(!bounds_overlap_box(&above, floor_frame));
        let clear = placed(32, [2, 64, 0], 0, "Kebab");
        assert!(!bounds_overlap_box(&clear, floor_frame));
        // Ceiling frame: position 0.56 below the clicked
        // cell centre (0.5, 65.5, 0.5) floors to (0, 64, 0).
        let ceiling_frame =
            hanging_frame_bounds([0.5, 64.94, 0.5], 0).unwrap();
        assert_eq!(ceiling_frame, floor_frame);
        // Wall frame keeps its 1x1 hanging body: opposite
        // walls of one cell still coexist, same wall blocks.
        // Frame on the south wall of cell (0, 64, 0) (clicked
        // cell z=-1, face 3): position z = -0.5 + 0.56.
        let wall_frame =
            hanging_frame_bounds([0.5, 64.5, 0.06], 3).unwrap();
        let opposite = placed(33, [0, 64, 0], 2, "Kebab");
        assert!(!bounds_overlap_box(&opposite, wall_frame));
        let same_wall = placed(34, [0, 64, 0], 0, "Kebab");
        assert!(bounds_overlap_box(&same_wall, wall_frame));
        // No face, no blocker; degenerate candidate, no overlap.
        assert_eq!(hanging_frame_bounds([0.5, 64.5, 0.5], -1), None);
        assert_eq!(hanging_frame_bounds([0.5, 64.5, 0.5], 6), None);
        let mut degenerate = candidate(35, [0, 64, 0], 0);
        degenerate.width = 0;
        assert!(!bounds_overlap_box(&degenerate, floor_frame));
    }

    #[test]
    fn placed_at_rebuilds_front_cell_and_facing_from_mob_facts() {
        // North-facing Wanderer: position 0.56 north of the
        // clicked centre (0.5, 64.5, 0.5) floors to the front
        // cell (0, 64, -1), facing data 2, real 1x2 size.
        let painting =
            placed_at(36, [0.5, 64.5, -0.06], 2, "wanderer").unwrap();
        assert_eq!(painting.pos, [0, 64, -1]);
        assert_eq!(painting.facing, 2);
        assert_eq!((painting.width, painting.height), (1, 2));
        assert_eq!(&*painting.variant, "Wanderer");
        assert_eq!(
            backing_cells(&painting),
            vec![[0, 64, 0], [0, 65, 0]]
        );
        // Floor/ceiling/invalid faces hang no painting.
        assert!(placed_at(37, [0.5, 64.5, 0.5], 1, "Kebab").is_none());
        assert!(placed_at(37, [0.5, 64.5, 0.5], 0, "Kebab").is_none());
        assert!(placed_at(37, [0.5, 64.5, 0.5], 9, "Kebab").is_none());
    }

    #[test]
    fn corrupt_mob_positions_and_degenerate_blockers_block_nothing() {
        // A non-finite or out-of-i32 mob position must not
        // saturate (`as i32`: NaN -> 0, huge -> i32 edge) into
        // a painting/blocker at the origin or world edge.
        for position in [
            [f64::NAN, 64.5, 0.06],
            [0.5, f64::INFINITY, 0.06],
            [0.5, 64.5, f64::NEG_INFINITY],
            [1.0e300, 64.5, 0.06],
            [0.5, 64.5, -1.0e300],
            [f64::from(i32::MAX) + 1.0, 64.5, 0.06],
            [0.5, f64::from(i32::MIN) - 0.5, 0.06],
        ] {
            assert!(
                placed_at(38, position, 3, "Kebab").is_none(),
                "{position:?}"
            );
            for face in 0..=5 {
                assert_eq!(
                    hanging_frame_bounds(position, face),
                    None,
                    "{position:?} face {face}"
                );
            }
        }
        // Degenerate/inverted/non-finite blocker boxes have no
        // body: a zero-thickness plane or inverted box inside
        // the candidate satisfies both strict comparisons, so
        // it must be rejected up front, not block placement.
        let candidate = placed(39, [0, 64, 0], 0, "Kebab");
        for blocker in [
            ([0.5, 64.5, 0.03125], [0.5, 64.5, 0.03125]),
            ([0.9, 64.9, 0.06], [0.1, 64.1, 0.01]),
            ([f64::NAN, 64.0, 0.0], [1.0, 65.0, 1.0]),
            ([0.0, 64.0, 0.0], [1.0, f64::INFINITY, 1.0]),
        ] {
            assert!(
                !bounds_overlap_box(&candidate, blocker),
                "{blocker:?}"
            );
        }
        // A real box over the candidate still blocks.
        assert!(bounds_overlap_box(
            &candidate,
            ([0.0, 64.0, 0.0], [1.0, 65.0, 1.0])
        ));
    }

    #[test]
    fn cells_stay_exact_at_the_i32_coordinate_edge() {
        // `front_cell` accepts positions up to the i32 edge,
        // where the 1e-7 deflation is below one f64 ulp and
        // rounds away: a 1x1 at x = i32::MAX must still occupy
        // exactly its own cell (not be rejected as out of
        // range), and one at x = i32::MIN must not claim the
        // neighbouring cell its boundary merely touches.
        let east_edge = placed(40, [i32::MAX, 64, 0], 0, "Kebab");
        assert_eq!(occupied_cells(&east_edge), vec![[i32::MAX, 64, 0]]);
        assert_eq!(backing_cells(&east_edge), vec![[i32::MAX, 64, -1]]);
        assert!(survives(
            &east_edge,
            |x, y, z| (x, y, z) == (i32::MAX, 64, -1),
            |x, y, z| (x, y, z) == (i32::MAX, 64, 0),
        ));
        let west_edge = placed(41, [i32::MIN, 64, 0], 0, "Kebab");
        assert_eq!(occupied_cells(&west_edge), vec![[i32::MIN, 64, 0]]);
        assert_eq!(backing_cells(&west_edge), vec![[i32::MIN, 64, -1]]);
        // Same on the vertical axis: height 1 at y = i32::MAX.
        let top_edge = placed(42, [0, i32::MAX, 0], 0, "Kebab");
        assert_eq!(occupied_cells(&top_edge), vec![[0, i32::MAX, 0]]);
        assert_eq!(backing_cells(&top_edge), vec![[0, i32::MAX, -1]]);
    }

    #[test]
    fn select_variant_probes_each_variant_with_its_own_id() {
        // Vanilla sets the variant before `survives`, so the
        // probe must see each motive's id paired with its own
        // size, never the candidate's previous variant at a
        // new size. Non-positive sizes are not probed at all.
        let mut painting = placed(43, [0, 64, 0], 0, "Wanderer");
        let variants = [
            (Arc::from("flat"), 0, 4),
            (Arc::from("Match"), 2, 2),
            (Arc::from("Kebab"), 1, 1),
        ];
        let mut seen = Vec::new();
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push((p.variant.to_string(), p.width, p.height));
                // Reject the 2x2 so the 1x1 is probed too:
                // once a larger variant survives, smaller
                // ones are never probed (see the largest-first
                // test below).
                p.width <= 1
            },
        ));
        assert_eq!(
            seen,
            vec![
                ("Match".to_string(), 2, 2),
                ("Kebab".to_string(), 1, 1),
            ]
        );
        // Largest survivor still wins after probing.
        assert_eq!(&*painting.variant, "Kebab");
        // And a failed selection restores the original variant
        // as well as its size, despite the probes overwriting it.
        let mut painting = placed(44, [0, 64, 0], 0, "Wanderer");
        assert!(!select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |_| false,
        ));
        assert_eq!(&*painting.variant, "Wanderer");
        assert_eq!((painting.width, painting.height), (1, 2));
    }

    #[test]
    fn wall_outside_i32_range_occupies_but_never_survives() {
        // Front cell at the coordinate edge, wall cell past
        // it: the body still occupies its (in-range) front
        // cell, so pop-off on a solid appearing there works,
        // but there is no backing cell to probe and the
        // painting never survives, even if every probed cell
        // would support it. (The mirror case, wall inside
        // the edge, is `cells_stay_exact_at_the_i32_coordinate_edge`.)
        // West-facing at x = i32::MAX: wall at x = MAX + 1.
        let west = placed(45, [i32::MAX, 64, 0], 1, "Kebab");
        assert_eq!(occupied_cells(&west), vec![[i32::MAX, 64, 0]]);
        assert!(backing_cells(&west).is_empty());
        let mut probes = 0;
        assert!(!survives(
            &west,
            |_, _, _| {
                probes += 1;
                true
            },
            |_, _, _| true,
        ));
        assert_eq!(probes, 0);
        // East-facing at x = i32::MIN: wall at x = MIN - 1.
        let east = placed(46, [i32::MIN, 64, 0], 3, "Kebab");
        assert_eq!(occupied_cells(&east), vec![[i32::MIN, 64, 0]]);
        assert!(backing_cells(&east).is_empty());
        assert!(!survives(&east, |_, _, _| true, |_, _, _| true));
        // North-facing at z = i32::MAX: wall at z = MAX + 1.
        let north = placed(47, [0, 64, i32::MAX], 2, "Kebab");
        assert_eq!(occupied_cells(&north), vec![[0, 64, i32::MAX]]);
        assert!(backing_cells(&north).is_empty());
        assert!(!survives(&north, |_, _, _| true, |_, _, _| true));
        // A mob position exactly on the edge is in range
        // (only past it is corrupt): it rebuilds to the edge
        // front cell, and a floor frame there still blocks
        // that cell, its far bound one past the edge.
        let edge = placed_at(
            48,
            [f64::from(i32::MAX), 64.5, 0.06],
            3,
            "Kebab",
        )
        .unwrap();
        assert_eq!(edge.pos, [i32::MAX, 64, 0]);
        let frame = hanging_frame_bounds(
            [f64::from(i32::MAX), 64.06, 0.5],
            1,
        )
        .unwrap();
        assert_eq!(
            frame,
            (
                [f64::from(i32::MAX), 64.0, 0.0],
                [f64::from(i32::MAX) + 1.0, 65.0, 1.0],
            )
        );
        assert!(bounds_overlap_box(&edge, frame));
    }

    #[test]
    fn edge_coverage_clips_for_pop_off_but_never_survives_placement() {
        // Pointer (4x4) south-facing in front cell
        // (i32::MAX, 64, 0): even-size parity puts its span
        // at x in MAX-1..=MAX+2, y in 63..=66. The cells past
        // the edge hold no block, but the in-range half is
        // real wall/body: pop-off lists must keep it instead
        // of going empty (which made the painting immortal to
        // support loss and front-cell blocking alike).
        let east = placed(49, [i32::MAX, 64, 0], 0, "Pointer");
        let mut backing = backing_cells(&east);
        backing.sort();
        let mut occupied = occupied_cells(&east);
        occupied.sort();
        let mut want_backing = Vec::new();
        let mut want_occupied = Vec::new();
        for x in [i32::MAX - 1, i32::MAX] {
            for y in 63..=66 {
                want_backing.push([x, y, -1]);
                want_occupied.push([x, y, 0]);
            }
        }
        want_backing.sort();
        want_occupied.sort();
        assert_eq!(backing, want_backing);
        assert_eq!(occupied, want_occupied);
        // Placement stays strict: backing past the edge is
        // missing wall, not clipped away, so it never
        // survives even if every in-range cell supports it,
        // and no support cell is probed at all.
        let mut probes = 0;
        assert!(!survives(
            &east,
            |_, _, _| {
                probes += 1;
                true
            },
            |_, _, _| true,
        ));
        assert_eq!(probes, 0);
        // Mirror at the west edge: north-facing Pointer in
        // front cell (i32::MIN, 64, 0) spans x in
        // MIN-2..=MIN+1, wall at z=1, body at z=0.
        let west = placed(50, [i32::MIN, 64, 0], 2, "Pointer");
        let mut backing = backing_cells(&west);
        backing.sort();
        let mut occupied = occupied_cells(&west);
        occupied.sort();
        let mut want_backing = Vec::new();
        let mut want_occupied = Vec::new();
        for x in [i32::MIN, i32::MIN + 1] {
            for y in 63..=66 {
                want_backing.push([x, y, 1]);
                want_occupied.push([x, y, 0]);
            }
        }
        want_backing.sort();
        want_occupied.sort();
        assert_eq!(backing, want_backing);
        assert_eq!(occupied, want_occupied);
        assert!(!survives(&west, |_, _, _| true, |_, _, _| true));
    }

    #[test]
    fn variant_ids_are_shared_and_probes_keep_order_and_short_circuit() {
        // The motive table is built once and lent out: two
        // placement attempts get the very same slice (no
        // per-attempt `Vec` allocation or 46 atomic `Arc`
        // clones to iterate once and drop), sharing every
        // `Arc<str>` id, in table order.
        let first = bedrock_variants();
        let second = bedrock_variants();
        assert!(std::ptr::eq(first, second));
        assert_eq!(first.len(), BEDROCK_MOTIVES.len());
        for ((a, aw, ah), (b, bw, bh)) in first.iter().zip(second) {
            assert!(Arc::ptr_eq(a, b), "{a}");
            assert_eq!((aw, ah), (bw, bh));
        }
        assert_eq!(&*first[0].0, "Kebab");
        assert_eq!(&*first[45].0, "Unpacked");
        // Allocation-free probing keeps the collected-list
        // order (x outer, then y, then z) for both halves of
        // `survives`, and stops at the first failure without
        // probing the front cells at all.
        let painting = placed(51, [0, 64, 0], 0, "Match");
        // Both probe closures record into one list, so it
        // sits in a `RefCell`: two closures capturing the
        // same `Vec` mutably do not compile (E0499), which
        // kept this whole test module from building.
        let probed = std::cell::RefCell::new(Vec::new());
        assert!(survives(
            &painting,
            |x, y, z| {
                probed.borrow_mut().push([x, y, z]);
                true
            },
            |x, y, z| {
                probed.borrow_mut().push([x, y, z]);
                true
            },
        ));
        let probed = probed.into_inner();
        assert_eq!(probed[..4], backing_cells(&painting)[..]);
        assert_eq!(probed[4..], occupied_cells(&painting)[..]);
        let probes = std::cell::Cell::new(0);
        assert!(!survives(
            &painting,
            |_, _, _| {
                probes.set(probes.get() + 1);
                probes.get() < 2
            },
            |_, _, _| {
                probes.set(probes.get() + 100);
                true
            },
        ));
        assert_eq!(probes.get(), 2);
        // Largest-only selection: ties at the largest area
        // are the only picks, and a larger survivor later in
        // the table replaces earlier ties outright.
        let variants = [
            (Arc::from("small"), 1, 1),
            (Arc::from("tie_a"), 2, 2),
            (Arc::from("mid"), 2, 1),
            (Arc::from("tie_b"), 4, 1),
        ];
        let mut painting = candidate(52, [0, 64, 0], 0);
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |_| true,
        ));
        assert!(matches!(&*painting.variant, "tie_a" | "tie_b"));
        assert_eq!(painting.width * painting.height, 4);
        let variants = [
            (Arc::from("tie_a"), 2, 2),
            (Arc::from("tie_b"), 4, 1),
            (Arc::from("big"), 3, 3),
        ];
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |_| true,
        ));
        assert_eq!(&*painting.variant, "big");
        assert_eq!((painting.width, painting.height), (3, 3));
    }

    #[test]
    fn placed_and_candidate_variants_are_shared_not_reallocated() {
        // Support/overlap lookups rebuild a painting per mob:
        // the variant must be the shared title id (one
        // refcount bump), not a fresh allocation of the same
        // static title on every rebuild — and `placed` must
        // not allocate a candidate variant just to drop it.
        let a = candidate(60, [0, 64, 0], 0);
        let b = candidate(61, [1, 64, 0], 0);
        assert_eq!(&*a.variant, "");
        assert!(Arc::ptr_eq(&a.variant, &b.variant));
        let a = placed(62, [0, 64, 0], 0, "Match");
        let b = placed(63, [2, 64, 0], 0, "Match");
        assert!(Arc::ptr_eq(&a.variant, &b.variant));
        assert_eq!((a.width, a.height), (2, 2));
        // The shared id is the very one placement selects
        // from, so a rebuilt painting and a freshly placed
        // one carry the same allocation.
        let table = bedrock_variants();
        let table_id = &table
            .iter()
            .find(|(id, _, _)| &**id == "Match")
            .unwrap()
            .0;
        assert!(Arc::ptr_eq(&a.variant, table_id));
        // Legacy forms canonicalize onto the same shared id,
        // elemental titles share theirs too, and the unknown
        // fallback is the shared Kebab id at 1x1.
        let legacy = placed(64, [0, 64, 0], 0, "wanderer");
        let canonical = placed(65, [0, 64, 0], 0, "Wanderer");
        assert!(Arc::ptr_eq(&legacy.variant, &canonical.variant));
        let earth_a = placed(66, [0, 64, 0], 0, "Earth");
        let earth_b = placed(67, [0, 64, 0], 0, "earth");
        assert!(Arc::ptr_eq(&earth_a.variant, &earth_b.variant));
        assert_eq!((earth_a.width, earth_a.height), (2, 2));
        let unknown = placed(68, [0, 64, 0], 0, "not_a_motive");
        let kebab = placed(69, [0, 64, 0], 0, "Kebab");
        assert!(Arc::ptr_eq(&unknown.variant, &kebab.variant));
        assert_eq!(&*unknown.variant, "Kebab");
        assert_eq!((unknown.width, unknown.height), (1, 1));
    }

    #[test]
    fn placed_title_id_is_cloned_by_index_not_rescanned_by_name() {
        // `placed` clones the shared title id by the index
        // `find_motive_indexed` found, instead of rescanning
        // both tables by name after resolving the title:
        // every motive must land on its own table slot (an
        // off-by-one would hand a painting its neighbour's
        // canvas), elemental titles on theirs past the
        // placeable table, and the aliases on the canonical
        // entry they resolve to.
        let table = bedrock_variants();
        for (index, &(name, w, h)) in BEDROCK_MOTIVES.iter().enumerate() {
            let painting = placed(80, [0, 64, 0], 0, name);
            assert!(Arc::ptr_eq(&painting.variant, &table[index].0), "{name}");
            assert_eq!((painting.width, painting.height), (w, h), "{name}");
            // The normalized (legacy) form resolves to the
            // same slot, not a neighbouring one.
            let legacy = placed(81, [0, 64, 0], 0, &name.to_lowercase());
            assert!(Arc::ptr_eq(&legacy.variant, &table[index].0), "{name}");
        }
        for &(name, w, h) in UNPLACEABLE_MOTIVES {
            let a = placed(82, [0, 64, 0], 0, name);
            let b = placed(83, [0, 64, 0], 0, &name.to_lowercase());
            assert!(Arc::ptr_eq(&a.variant, &b.variant), "{name}");
            assert_eq!(&*a.variant, name);
            assert_eq!((a.width, a.height), (w, h), "{name}");
            // Elemental ids are not placeable-table ids.
            assert!(
                table.iter().all(|(id, _, _)| !Arc::ptr_eq(&a.variant, id)),
                "{name}"
            );
        }
        for (alias, canonical) in [("seaside", "Sea"), ("Creeber", "Creebet")] {
            let painting = placed(84, [0, 64, 0], 0, alias);
            let slot = table
                .iter()
                .find(|(id, _, _)| &**id == canonical)
                .unwrap();
            assert!(Arc::ptr_eq(&painting.variant, &slot.0), "{alias}");
            assert_eq!(
                (painting.width, painting.height),
                (slot.1, slot.2),
                "{alias}"
            );
        }
    }

    #[test]
    fn legacy_title_key_is_stack_built_without_changing_resolution() {
        // The normalized key is built in a 35-byte stack
        // buffer instead of a heap `String` (one allocation
        // saved per non-canonical lookup): resolution must
        // be byte-for-byte what the allocated key produced,
        // at the buffer's edges as well as in the middle.
        // Longest accepted form (35 bytes: namespace plus
        // the longest key letter-spaced) still resolves,
        // and one byte past it is still refused.
        assert_eq!(
            canonical_title("minecraft:s k u l l a n d r o s e s"),
            "SkullAndRoses"
        );
        assert_eq!(
            motive_size("minecraft:s k u l l a n d r o s e s x"),
            None
        );
        // Letter-spaced aliases and digit titles take the
        // same key path as ordinary legacy forms.
        assert_eq!(canonical_title("s e a s i d e"), "Sea");
        assert_eq!(motive_size("s e a s i d e"), Some((2, 1)));
        assert_eq!(canonical_title("minecraft:c r e e b e r"), "Creebet");
        assert_eq!(canonical_title("a z t e c 2"), "Aztec2");
        assert_eq!(motive_size("A Z T E C"), Some((1, 1)));
        // Mixed separators/case normalize identically, and
        // separator misuse at the key edges still refuses.
        assert_eq!(canonical_title("SKULL_and-Roses"), "SkullAndRoses");
        assert_eq!(motive_size("skull and-roses"), Some((2, 2)));
        assert_eq!(motive_size("-wanderer"), None);
        assert_eq!(motive_size("wanderer-"), None);
        assert_eq!(motive_size(""), None);
        assert_eq!(canonical_title("minecraft:"), "Kebab");
    }

    #[test]
    fn select_variant_probes_largest_first_and_skips_smaller_after_a_survivor() {
        // Only the largest survivors can be picked, so a
        // smaller variant must not be probed once a larger
        // one survives: each probe is a full `survives`
        // (cell lookups + overlap scan in production).
        // Ties probe in table order, and the pick is still
        // one of the largest survivors.
        let variants = [
            (Arc::from("small"), 1, 1),
            (Arc::from("tie_a"), 2, 2),
            (Arc::from("blocked_big"), 4, 4),
            (Arc::from("tie_b"), 4, 1),
            (Arc::from("mid"), 3, 1),
        ];
        let mut painting = candidate(70, [0, 64, 0], 0);
        let mut seen = Vec::new();
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                &*p.variant != "blocked_big"
            },
        ));
        // Largest first, ties in table order; `mid`/`small`
        // are below the surviving area and never probed.
        assert_eq!(seen, ["blocked_big", "tie_a", "tie_b"]);
        assert!(matches!(&*painting.variant, "tie_a" | "tie_b"));
        assert_eq!(painting.width * painting.height, 4);
        // Production shape: a wall fitting a 4x4 probes only
        // the five 4x4 motives of the 46, not the whole
        // table; a wall fitting only a 1x1 probes all 46
        // (proving nothing larger survives) and picks a 1x1.
        let table = bedrock_variants();
        let mut painting = candidate(71, [0, 64, 0], 0);
        let mut probes = 0;
        assert!(select_variant(
            &mut painting,
            table.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                probes += 1;
                assert_eq!((p.width, p.height), (4, 4));
                true
            },
        ));
        assert_eq!(probes, 5);
        assert_eq!((painting.width, painting.height), (4, 4));
        let mut painting = candidate(72, [0, 64, 0], 0);
        let mut probes = 0;
        assert!(select_variant(
            &mut painting,
            table.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                probes += 1;
                (p.width, p.height) == (1, 1)
            },
        ));
        assert_eq!(probes, table.len());
        assert_eq!((painting.width, painting.height), (1, 1));
    }

    #[test]
    fn select_variant_pick_needs_no_resort_to_table_order() {
        // Regression guard for dropping the re-sort (and the
        // survivor-count rescan) after probing: survivors
        // all share the largest area and area ties probe in
        // table order, so filtering them in probe order is
        // already table order for the RNG pick. Interleave
        // a blocked larger variant and smaller variants
        // around the ties so a wrong survivor set, count,
        // or probe order would show up here.
        let variants = [
            (Arc::from("small"), 1, 1),
            (Arc::from("tie_a"), 2, 2),
            (Arc::from("blocked_big"), 4, 4),
            (Arc::from("tie_b"), 4, 1),
            (Arc::from("mid"), 3, 1),
        ];
        // Both ties survive: only they can be picked, each
        // at its own size, and the smaller variants are
        // never probed.
        for _ in 0..32 {
            let mut painting = candidate(73, [0, 64, 0], 0);
            let mut seen = Vec::new();
            assert!(select_variant(
                &mut painting,
                variants.iter().map(|(id, w, h)| (id, *w, *h)),
                |p| {
                    seen.push(p.variant.to_string());
                    &*p.variant != "blocked_big"
                },
            ));
            assert_eq!(seen, ["blocked_big", "tie_a", "tie_b"]);
            assert!(matches!(
                (&*painting.variant, painting.width, painting.height),
                ("tie_a", 2, 2) | ("tie_b", 4, 1)
            ));
        }
        // Exactly one tie survives, on either side of the
        // blocked larger variant: the tallied count is one
        // and that tie is picked deterministically.
        for (blocked, want, want_size) in [
            ("tie_a", "tie_b", (4, 1)),
            ("tie_b", "tie_a", (2, 2)),
        ] {
            let mut painting = candidate(74, [0, 64, 0], 0);
            assert!(select_variant(
                &mut painting,
                variants.iter().map(|(id, w, h)| (id, *w, *h)),
                |p| &*p.variant != "blocked_big" && &*p.variant != blocked,
            ));
            assert_eq!(&*painting.variant, want);
            assert_eq!((painting.width, painting.height), want_size);
        }
        // No tie survives either: the count is zero, the
        // candidate is restored, and the smaller variants
        // were still probed (nothing larger survived).
        let mut painting = placed(75, [0, 64, 0], 0, "Wanderer");
        let mut seen = Vec::new();
        assert!(!select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                false
            },
        ));
        assert_eq!(
            seen,
            ["blocked_big", "tie_a", "tie_b", "mid", "small"]
        );
        assert_eq!(&*painting.variant, "Wanderer");
        assert_eq!((painting.width, painting.height), (1, 2));
    }

    #[test]
    fn survives_ranges_match_backing_and_occupied_cells_for_every_facing_and_size() {
        // Regression guard for deriving the backing ranges
        // in `survives` by shifting the occupied ranges
        // instead of computing both range sets:
        // the ranges `survives` probes must stay exactly
        // `backing_cells`/`occupied_cells` for every facing
        // and motive size shape, including even sizes whose
        // parity shift moves coverage off the front cell.
        // Passing the wrong box (support box, swapped lo/hi)
        // to the front ranges would show up here as a
        // survives/list mismatch.
        for facing in 0..4 {
            for (width, height) in
                [(1, 1), (1, 2), (2, 1), (2, 2), (3, 3), (3, 4), (4, 2), (4, 4)]
            {
                let mut painting = candidate(90, [10, 64, -7], facing);
                (painting.width, painting.height) = (width, height);
                let backing = backing_cells(&painting);
                let occupied = occupied_cells(&painting);
                assert_eq!(
                    backing.len(),
                    (width * height) as usize,
                    "facing {facing} {width}x{height}"
                );
                assert_eq!(
                    occupied.len(),
                    (width * height) as usize,
                    "facing {facing} {width}x{height}"
                );
                assert!(
                    survives(
                        &painting,
                        |x, y, z| backing.contains(&[x, y, z]),
                        |x, y, z| occupied.contains(&[x, y, z]),
                    ),
                    "facing {facing} {width}x{height}"
                );
                // Losing any one backing cell, or blocking
                // any one front cell, breaks it.
                for missing in &backing {
                    assert!(
                        !survives(
                            &painting,
                            |x, y, z| [x, y, z] != *missing,
                            |_, _, _| true,
                        ),
                        "facing {facing} {width}x{height} missing {missing:?}"
                    );
                }
                for blocked in &occupied {
                    assert!(
                        !survives(
                            &painting,
                            |_, _, _| true,
                            |x, y, z| [x, y, z] != *blocked,
                        ),
                        "facing {facing} {width}x{height} blocked {blocked:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn survives_derived_backing_matches_past_64_and_at_the_edge() {
        // Regression guard for deriving the backing ranges
        // in `survives` by shifting the occupied ranges one
        // cell against the step axis instead of computing
        // both: past the 64 integer fast path the support
        // box is the body box shifted into the wall, so the
        // probed backing cells must still be exactly
        // `backing_cells` (and the front cells exactly
        // `occupied_cells`) for every facing, and a backing
        // cell past the i32 edge must reject before any
        // probe, as the strict backing ranges did.
        for facing in 0..4 {
            for (width, height) in [(65, 1), (1, 65), (100, 2), (2, 100)] {
                let mut painting = candidate(91, [10, 64, -7], facing);
                (painting.width, painting.height) = (width, height);
                let backing = backing_cells(&painting);
                let occupied = occupied_cells(&painting);
                assert_eq!(
                    backing.len(),
                    (width * height) as usize,
                    "facing {facing} {width}x{height}"
                );
                assert!(
                    survives(
                        &painting,
                        |x, y, z| backing.contains(&[x, y, z]),
                        |x, y, z| occupied.contains(&[x, y, z]),
                    ),
                    "facing {facing} {width}x{height}"
                );
                let missing = backing[backing.len() / 2];
                assert!(
                    !survives(
                        &painting,
                        |x, y, z| [x, y, z] != missing,
                        |_, _, _| true,
                    ),
                    "facing {facing} {width}x{height} missing {missing:?}"
                );
            }
        }
        // East-facing at the low edge and west-facing at
        // the high edge: the front cell is in range but the
        // backing cell is not, on both the fast path and
        // past 64, so nothing is probed at all.
        for (pos, facing) in [([i32::MIN, 64, 0], 3), ([i32::MAX, 64, 0], 1)] {
            for (width, height) in [(1, 1), (65, 1), (1, 65)] {
                let mut painting = candidate(92, pos, facing);
                (painting.width, painting.height) = (width, height);
                let probed = std::cell::Cell::new(0usize);
                assert!(
                    !survives(
                        &painting,
                        |_, _, _| {
                            probed.set(probed.get() + 1);
                            true
                        },
                        |_, _, _| {
                            probed.set(probed.get() + 1);
                            true
                        },
                    ),
                    "pos {pos:?} facing {facing} {width}x{height}"
                );
                assert_eq!(
                    probed.get(),
                    0,
                    "pos {pos:?} facing {facing} {width}x{height}"
                );
            }
        }
    }

    #[test]
    fn wall_frame_bounds_match_the_1x1_painting_body_for_every_wall_face() {
        // Regression guard for building the wall frame's
        // bounds directly from the floored front cell
        // instead of resolving an empty title through
        // `placed_at`: for every wall face the box must
        // stay exactly the 1x1 painting body in that front
        // cell (the old `placed_at(.., "")` fallback), at
        // ordinary and coordinate-edge positions alike, so
        // same-wall frames block and opposite-wall
        // paintings still coexist.
        for (face, position) in [
            (2, [0.5, 64.5, 0.94]),
            (3, [0.5, 64.5, 0.06]),
            (4, [0.94, 64.5, 0.5]),
            (5, [0.06, 64.5, 0.5]),
            (3, [f64::from(i32::MAX), 64.5, 0.06]),
            (2, [f64::from(i32::MIN), 64.5, 0.94]),
        ] {
            let frame = hanging_frame_bounds(position, face).unwrap();
            let body = placed_at(95, position, face, "Kebab")
                .unwrap()
                .bounds();
            assert_eq!(frame, body, "face {face} at {position:?}");
            // The frame blocks a same-wall candidate in its
            // front cell and nothing one cell clear of it.
            let front = front_cell(position).unwrap();
            let facing = facing_from_bedrock_face(face).unwrap();
            let same_wall = candidate(96, front, facing);
            assert!(bounds_overlap_box(&same_wall, frame), "face {face}");
            let clear = candidate(97, [front[0], front[1] + 2, front[2]], facing);
            assert!(!bounds_overlap_box(&clear, frame), "face {face}");
        }
    }

    #[test]
    fn wall_frame_box_is_exact_without_building_a_painting() {
        // Regression guard for building the wall frame's
        // box directly from the front cell instead of
        // `candidate(..).bounds()` (which cloned the
        // shared variant `Arc` per call): the direct box
        // must stay bit-identical to the real 1x1
        // `Painting::bounds` for every wall face — north/
        // west hugging the cell's high side, south/east
        // the low side — at negative coordinates and at
        // the i32 edge, where a rounding difference would
        // move the thin wall by an ulp and flip an
        // opposite-wall coexistence verdict.
        // Front cell (-3, 64, -2) for every face.
        let position = [-2.5, 64.5, -1.5];
        for (face, want) in [
            (2, ([-3.0, 64.0, -1.0625], [-2.0, 65.0, -1.0])),
            (3, ([-3.0, 64.0, -2.0], [-2.0, 65.0, -1.9375])),
            (4, ([-2.0625, 64.0, -2.0], [-2.0, 65.0, -1.0])),
            (5, ([-3.0, 64.0, -2.0], [-2.9375, 65.0, -1.0])),
        ] {
            let frame = hanging_frame_bounds(position, face).unwrap();
            assert_eq!(frame, want, "face {face}");
            assert_eq!(
                frame,
                placed_at(100, position, face, "Kebab")
                    .unwrap()
                    .bounds(),
                "face {face}"
            );
        }
        // Edge cells: the thin axis stays exact where the
        // cell coordinate itself is at the i32 limit.
        let max = f64::from(i32::MAX);
        let min = f64::from(i32::MIN);
        assert_eq!(
            hanging_frame_bounds([max, 64.5, 0.5], 4).unwrap(),
            ([max + 0.9375, 64.0, 0.0], [max + 1.0, 65.0, 1.0])
        );
        assert_eq!(
            hanging_frame_bounds([min, 64.5, 0.5], 5).unwrap(),
            ([min, 64.0, 0.0], [min + 0.0625, 65.0, 1.0])
        );
        assert_eq!(
            hanging_frame_bounds([0.5, 64.5, max], 2).unwrap(),
            ([0.0, 64.0, max + 0.9375], [1.0, 65.0, max + 1.0])
        );
        assert_eq!(
            hanging_frame_bounds([0.5, 64.5, min], 3).unwrap(),
            ([0.0, 64.0, min], [1.0, 65.0, min + 0.0625])
        );
    }

    #[test]
    fn select_variant_stack_buffer_and_overflow_pool_agree() {
        // Regression guard for the stack entry buffer:
        // the 46-motive production pool fits it (no `Vec`
        // allocation per placement), a pool past the
        // buffer spills to one, and both paths must probe
        // and pick identically — largest first, ties in
        // table order, smaller variants unprobed after a
        // survivor, candidate restored on failure. The
        // largest ties sit at the very end, so truncating
        // at the buffer edge would lose one of them.
        for total in [64usize, 65, 128] {
            let mut variants: Vec<(Arc<str>, i32, i32)> = (0..total - 2)
                .map(|i| (Arc::from(format!("small_{i}")), 1, 1))
                .collect();
            variants.push((Arc::from("tie_a"), 2, 2));
            variants.push((Arc::from("tie_b"), 4, 1));
            let mut painting = candidate(98, [0, 64, 0], 0);
            let mut seen = Vec::new();
            assert!(
                select_variant(
                    &mut painting,
                    variants.iter().map(|(id, w, h)| (id, *w, *h)),
                    |p| {
                        seen.push(p.variant.to_string());
                        true
                    },
                ),
                "total {total}"
            );
            assert_eq!(seen, ["tie_a", "tie_b"], "total {total}");
            assert!(
                matches!(
                    (&*painting.variant, painting.width, painting.height),
                    ("tie_a", 2, 2) | ("tie_b", 4, 1)
                ),
                "total {total}"
            );
        }
        // Overflow pool with no survivor: every variant is
        // probed and the candidate is restored exactly.
        let variants: Vec<(Arc<str>, i32, i32)> = (0..65)
            .map(|i| (Arc::from(format!("small_{i}")), 1, 1))
            .collect();
        let mut painting = placed(99, [0, 64, 0], 0, "Wanderer");
        let mut probes = 0;
        assert!(!select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |_| {
                probes += 1;
                false
            },
        ));
        assert_eq!(probes, 65);
        assert_eq!(&*painting.variant, "Wanderer");
        assert_eq!((painting.width, painting.height), (1, 2));
    }

    #[test]
    fn motive_lookup_skips_impossible_exact_scan_and_uses_precomputed_keys() {
        // Regression guard for the exact-scan skip and the
        // precomputed normalized keys: the skip is only
        // sound while every table name is 3..=13 bytes,
        // starts uppercase, and contains no colon, space,
        // or hyphen, and the key table is only sound while
        // it stays index-aligned with the motive tables —
        // pin both, then check every stored form still
        // resolves to its own slot.
        assert_eq!(
            NORMALIZED_KEYS.len(),
            BEDROCK_MOTIVES.len() + UNPLACEABLE_MOTIVES.len()
        );
        for (index, &(name, w, h)) in BEDROCK_MOTIVES
            .iter()
            .chain(UNPLACEABLE_MOTIVES)
            .enumerate()
        {
            assert!((3..=13).contains(&name.len()), "{name}");
            assert!(name.as_bytes()[0].is_ascii_uppercase(), "{name}");
            assert!(
                !name.bytes().any(|b| matches!(b, b':' | b' ' | b'-')),
                "{name}"
            );
            let normalized: String = name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(|c| c.to_ascii_lowercase())
                .collect();
            assert_eq!(NORMALIZED_KEYS[index], normalized, "{name}");
            // Exact (scan runs), lowercase and namespaced
            // (scan skipped): all land on the same slot.
            assert_eq!(
                find_motive_indexed(name),
                Some((index, name, w, h)),
                "{name}"
            );
            assert_eq!(
                find_motive_indexed(&name.to_lowercase()),
                Some((index, name, w, h)),
                "{name}"
            );
            assert_eq!(
                find_motive_indexed(&format!(
                    "minecraft:{}",
                    name.to_lowercase()
                )),
                Some((index, name, w, h)),
                "{name}"
            );
        }
        // Keys are unique, so the first position match is
        // the only match (`Aztec` never shadows `Aztec2`).
        let mut keys: Vec<_> = NORMALIZED_KEYS.to_vec();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), NORMALIZED_KEYS.len());
        // Forms that skip the exact scan still resolve,
        // including the aliases through their canonical
        // key, and exact-shaped near misses still do not.
        assert_eq!(canonical_title(" skull and roses "), "SkullAndRoses");
        assert_eq!(canonical_title("SEASIDE"), "Sea");
        assert_eq!(canonical_title("Creeber"), "Creebet");
        assert_eq!(canonical_title("prairie_ride"), "Prairie_Ride");
        assert_eq!(motive_size("Kebab2"), None);
        assert_eq!(motive_size("Ke"), None);
        assert_eq!(motive_size("SkullAndRosesX"), None);
    }

    #[test]
    fn integer_ranges_match_the_bounds_reference() {
        // Regression guard for the integer fast path in
        // `painting_ranges`: it must reproduce the
        // bounds-based reference ranges exactly — backing
        // and occupied, clipped and strict — for every
        // facing (including masked out-of-range bits),
        // motive sizes and sizes through the 64 fast-path
        // limit, and positions at both i32 edges, where the
        // f64 deflation rounds away and only the reference's
        // ceil-minus-one edge keeps it exact.
        let positions = [
            [0, 64, 0],
            [-1, -1, -1],
            [123_456, 64, -654_321],
            [i32::MAX, i32::MAX, i32::MAX],
            [i32::MAX - 2, 64, i32::MIN + 2],
            [i32::MIN, i32::MIN, i32::MIN],
            [i32::MIN + 2, 64, i32::MAX - 2],
        ];
        let sizes = [
            (1, 1), (1, 2), (2, 1), (2, 2), (3, 3), (3, 4),
            (4, 2), (4, 3), (4, 4), (5, 6), (6, 5), (63, 64),
            (64, 63), (64, 64), (64, 1), (1, 64),
        ];
        for facing in [0, 1, 2, 3, 7] {
            for pos in positions {
                for (width, height) in sizes {
                    let mut painting = candidate(1, pos, facing);
                    // Bypass `candidate`'s masking so the
                    // out-of-range facing bits are exercised.
                    painting.facing = facing;
                    (painting.width, painting.height) = (width, height);
                    for clip in [false, true] {
                        assert_eq!(
                            painting_ranges(&painting, true, clip),
                            support_cells(
                                painting.bounds(),
                                painting.step(),
                                clip
                            ),
                            "backing facing={facing} pos={pos:?} \
                             size={width}x{height} clip={clip}"
                        );
                        assert_eq!(
                            painting_ranges(&painting, false, clip),
                            occupied_ranges_from_bounds(
                                painting.bounds(),
                                clip
                            ),
                            "occupied facing={facing} pos={pos:?} \
                             size={width}x{height} clip={clip}"
                        );
                    }
                }
            }
        }
        // Non-positive sizes are rejected by
        // `painting_ranges` itself, not by a guard repeated
        // at every caller: the integer spans used to come
        // out empty inside a `Some`, which `ranges_all`
        // passes vacuously, so a caller that forgot its
        // guard would see a degenerate painting survive on
        // no wall at all. Past-64 pairings pin the guard
        // ahead of the bounds-based path too. The public
        // lists stay empty and `survives` probes nothing.
        for facing in 0..4 {
            for (width, height) in
                [(0, 1), (1, 0), (0, 0), (-1, 2), (2, -1), (65, 0), (0, 65)]
            {
                let mut painting = candidate(1, [0, 64, 0], facing);
                (painting.width, painting.height) = (width, height);
                for backing in [true, false] {
                    for clip in [false, true] {
                        assert_eq!(
                            painting_ranges(&painting, backing, clip),
                            None,
                            "facing={facing} size={width}x{height} \
                             backing={backing} clip={clip}"
                        );
                    }
                }
                assert!(backing_cells(&painting).is_empty());
                assert!(occupied_cells(&painting).is_empty());
                let probed = std::cell::Cell::new(0usize);
                assert!(!survives(
                    &painting,
                    |_, _, _| {
                        probed.set(probed.get() + 1);
                        true
                    },
                    |_, _, _| {
                        probed.set(probed.get() + 1);
                        true
                    },
                ));
                assert_eq!(probed.get(), 0, "facing={facing} {width}x{height}");
            }
        }
    }

    #[test]
    fn select_variant_group_scan_matches_the_sorted_probe_order() {
        // Regression guard for probing a stack-sized pool by
        // descending area groups instead of sorting it: the
        // probe order/set and the pick must stay exactly the
        // sorted path's — groups in descending area, ties in
        // table order, nothing below the first group with a
        // survivor probed, candidate restored when no group
        // survives.
        let variants = [
            (Arc::from("small"), 1, 1),
            (Arc::from("tie_a"), 2, 2),
            (Arc::from("big_blocked"), 4, 4),
            (Arc::from("mid"), 3, 1),
            (Arc::from("tie_b"), 4, 1),
            (Arc::from("big2_blocked"), 2, 8),
        ];
        let mut painting = candidate(101, [0, 64, 0], 0);
        let mut seen = Vec::new();
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                p.width * p.height == 4
            },
        ));
        // Both area-16 ties probe (table order) before the
        // area-4 ties; `mid`/`small` are never probed.
        assert_eq!(seen, ["big_blocked", "big2_blocked", "tie_a", "tie_b"]);
        assert!(matches!(
            (&*painting.variant, painting.width, painting.height),
            ("tie_a", 2, 2) | ("tie_b", 4, 1)
        ));
        // No survivor: every group probes, in the same
        // descending order, and the candidate is restored.
        let mut painting = placed(102, [0, 64, 0], 0, "Wanderer");
        let mut seen = Vec::new();
        assert!(!select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                false
            },
        ));
        assert_eq!(
            seen,
            ["big_blocked", "big2_blocked", "tie_a", "tie_b", "mid", "small"]
        );
        assert_eq!(&*painting.variant, "Wanderer");
        assert_eq!((painting.width, painting.height), (1, 2));
        // A full stack of one area group: all 64 indices fit
        // the group buffer, probe in table order, and the
        // lone survivor at the very end is picked.
        let variants: Vec<(Arc<str>, i32, i32)> = (0..64)
            .map(|i| (Arc::from(format!("v{i}")), 2, 2))
            .collect();
        let mut painting = candidate(103, [0, 64, 0], 0);
        let mut seen = Vec::new();
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                &*p.variant == "v63"
            },
        ));
        assert_eq!(
            seen,
            (0..64).map(|i| format!("v{i}")).collect::<Vec<_>>()
        );
        assert_eq!(&*painting.variant, "v63");
        // A full stack of distinct areas, ascending in the
        // table: every group probes, largest first, down to
        // the lone area-1 survivor.
        let variants: Vec<(Arc<str>, i32, i32)> = (0..64)
            .map(|i| (Arc::from(format!("v{i}")), i + 1, 1))
            .collect();
        let mut painting = candidate(104, [0, 64, 0], 0);
        let mut seen = Vec::new();
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                p.width == 1
            },
        ));
        assert_eq!(
            seen,
            (0..64).rev().map(|i| format!("v{i}")).collect::<Vec<_>>()
        );
        assert_eq!(&*painting.variant, "v0");
        assert_eq!((painting.width, painting.height), (1, 1));
    }

    #[test]
    fn cell_walks_keep_order_short_circuit_and_edges_without_range_iterators() {
        // Regression guard for walking the cell ranges with
        // `i64` counters instead of cloned `RangeInclusive`
        // iterators: order (x outer, then y, then z),
        // short-circuit on the first `false`, an `i32::MAX`
        // end stepped past without wrapping, and an empty
        // axis yielding/probing nothing must all stay
        // exactly what the iterator walk produced.
        let ranges = [i32::MAX - 1..=i32::MAX, 64..=65, -1..=-1];
        let want = vec![
            [i32::MAX - 1, 64, -1],
            [i32::MAX - 1, 65, -1],
            [i32::MAX, 64, -1],
            [i32::MAX, 65, -1],
        ];
        assert_eq!(collect_cells(&ranges), want);
        let mut probed = Vec::new();
        assert!(ranges_all(&ranges, &mut |x, y, z| {
            probed.push([x, y, z]);
            true
        }));
        assert_eq!(probed, want);
        // Short-circuit: the failing cell is the last probed.
        let mut probed = Vec::new();
        assert!(!ranges_all(&ranges, &mut |x, y, z| {
            probed.push([x, y, z]);
            probed.len() < 3
        }));
        assert_eq!(probed, want[..3]);
        // Empty axis: no cells collected, nothing probed.
        let empty = [5..=4, 64..=65, -1..=-1];
        assert!(collect_cells(&empty).is_empty());
        let mut probes = 0;
        assert!(ranges_all(&empty, &mut |_, _, _| {
            probes += 1;
            true
        }));
        assert_eq!(probes, 0);
        // A reversed extreme axis is empty too, and must be
        // seen as empty before the capacity product: its
        // per-axis spans overflowed `u64` when multiplied
        // (panic in debug) for a list of zero cells.
        let reversed = [
            i32::MAX..=i32::MIN,
            i32::MAX..=i32::MIN,
            i32::MAX..=i32::MIN,
        ];
        assert!(collect_cells(&reversed).is_empty());
        let one_reversed = [i32::MIN..=i32::MAX, 5..=4, i32::MIN..=i32::MAX];
        assert!(collect_cells(&one_reversed).is_empty());
        // The 4096 preallocation cap is not a truncation:
        // a larger generic range still collects every cell,
        // growing past the cap.
        let big = collect_cells(&[0..=99, 0..=99, 0..=0]);
        assert_eq!(big.len(), 10_000);
        assert_eq!(big.first(), Some(&[0, 0, 0]));
        assert_eq!(big.last(), Some(&[99, 99, 0]));
    }

    #[test]
    fn select_variant_survivor_marking_picks_exactly_the_survivors() {
        // Regression guard for marking a survivor by
        // negating its entry area instead of a bool field:
        // the negated area must never be read as a small
        // area by a later group scan, the overflow stop, or
        // the pick filter, on either probe path.
        // Stack path: the largest variant is blocked, the
        // next group has the lone survivor, and a smaller
        // variant that would also survive is never probed
        // or picked.
        let variants = [
            (Arc::from("small"), 1, 1),
            (Arc::from("mid"), 2, 2),
            (Arc::from("big_blocked"), 4, 4),
        ];
        let mut painting = candidate(105, [0, 64, 0], 0);
        let mut seen = Vec::new();
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                &*p.variant != "big_blocked"
            },
        ));
        assert_eq!(seen, ["big_blocked", "mid"]);
        assert_eq!(&*painting.variant, "mid");
        assert_eq!((painting.width, painting.height), (2, 2));
        // A lone area-1 survivor (marked -1) is still the
        // pick after every larger variant is blocked.
        let variants = [
            (Arc::from("tiny"), 1, 1),
            (Arc::from("big_blocked"), 4, 4),
        ];
        let mut painting = candidate(106, [0, 64, 0], 0);
        let mut seen = Vec::new();
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                &*p.variant == "tiny"
            },
        ));
        assert_eq!(seen, ["big_blocked", "tiny"]);
        assert_eq!(&*painting.variant, "tiny");
        assert_eq!((painting.width, painting.height), (1, 1));
        // Overflow path: 65 variants, the largest ties at
        // the very end, exactly one of them survives, and
        // it is picked deterministically with nothing
        // smaller probed.
        let mut variants: Vec<(Arc<str>, i32, i32)> = (0..63)
            .map(|i| (Arc::from(format!("small_{i}")), 1, 1))
            .collect();
        variants.push((Arc::from("tie_blocked"), 2, 2));
        variants.push((Arc::from("tie_survivor"), 4, 1));
        let mut painting = candidate(107, [0, 64, 0], 0);
        let mut seen = Vec::new();
        assert!(select_variant(
            &mut painting,
            variants.iter().map(|(id, w, h)| (id, *w, *h)),
            |p| {
                seen.push(p.variant.to_string());
                &*p.variant == "tie_survivor"
            },
        ));
        assert_eq!(seen, ["tie_blocked", "tie_survivor"]);
        assert_eq!(&*painting.variant, "tie_survivor");
        assert_eq!((painting.width, painting.height), (4, 1));
    }
}
