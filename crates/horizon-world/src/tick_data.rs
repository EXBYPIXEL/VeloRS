//! Save-format bridge for scheduled block/fluid ticks. Registry identity is
//! supplied by the caller; this module does not implement either type's behavior.
//!
//! Horizon copy (verbatim before the Bedrock name layer below): the
//! `i/x/y/z/t/p` compound list of vanilla `SavedTick` under the chunk's
//! `block_ticks`/`fluid_ticks` fields, with `Number.intValue` narrowing.
//!
//! Bedrock harmonization: a Bedrock-authored list names fluids by their
//! split block names (`flowing_water`/`flowing_lava`) and may omit the
//! `minecraft:` namespace; [`bedrock_saved_name`] folds both onto the
//! Horizon registry name before the caller's resolver sees them, so one
//! resolver serves Java- and Bedrock-authored lists.
//!
//! Honest liveness: [`TickKind`] is live — `worldgen::feature_region`
//! routes generation block/fluid scheduling by it (its
//! `PlacementContext::schedule_block_tick`/`schedule_fluid_tick`), and
//! the server crate's `live48` bridge names it in a parked
//! `schedule_tick` signature, so the enum stays `pub`. The save-format
//! half is not live: its only callers are
//! `chunk::ChunkData::saved_ticks/set_saved_ticks`, which themselves
//! have no caller (this crate's `main.rs` builds `ChunkData` for block
//! get/edit but never touches saved ticks), and the Bedrock server
//! does not persist scheduled ticks yet
//! (`block_tick::export_scheduled`/`import_scheduled` are test-only).
//! So `read_list`/`write_list`/`TickKind::field` are `pub(crate)` and
//! the name fold is private. Integrator work: persist per-dimension
//! pending ticks through this format on save and re-import on load,
//! deleting the tuple export; until then this module is not
//! completely fully live and no synthetic caller should be added to
//! fake it.
use horizon_core::{
    identifier::Identifier,
    position::BlockPos,
    ticks::{SavedTick, TickPriority, TickTypeId},
};
use std::{borrow::Cow, io};
use {crate::compression::invalid, horizon_core::nbt::Tag};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickKind {
    Block,
    Fluid,
}
impl TickKind {
    pub(crate) const fn field(self) -> &'static str {
        match self {
            Self::Block => "block_ticks",
            Self::Fluid => "fluid_ticks",
        }
    }
}

/// Fold a Bedrock-authored saved-tick type name onto the Horizon
/// registry name: split fluid names collapse to the fluid, a bare
/// name gains the vanilla namespace, and any other namespaced name
/// (including a foreign/mod namespace) passes through unchanged.
///
/// `None` for a name vanilla's `ResourceLocation` would refuse
/// (empty path, a lone `..` namespace, a second `:`, uppercase or
/// other out-of-charset bytes): folding `""` to `"minecraft:"`
/// would persist a list no resolver can read back, instead of
/// refusing it at the boundary like vanilla. An empty namespace
/// before a nonempty path is not refused, though: vanilla
/// `Identifier.parse(":water")` defaults it to `minecraft` (the
/// same default `Identifier::from_parts` documents), so
/// `":flowing_water"` folds to `minecraft:water` like the bare
/// and explicitly-namespaced spellings.
fn bedrock_saved_name(name: &str) -> Option<Cow<'_, str>> {
    // One scan for the first `:` splits namespace from path; every
    // branch below reuses it instead of rescanning with
    // `strip_prefix`/`contains`/`split_once`. `is_default_ns`: the
    // name is bare, explicitly `minecraft:`, or carries vanilla's
    // empty-namespace default (`:path`); only those may fold a
    // split fluid name, never a foreign namespace.
    let (namespace, bare) = match name.find(':') {
        Some(colon) => (Some(&name[..colon]), &name[colon + 1..]),
        None => (None, name),
    };
    let is_default_ns = matches!(namespace, None | Some("" | "minecraft"));
    // A split fluid folds onto a static, already-valid name, so
    // neither allocation nor revalidation is needed per tick.
    match bare {
        "flowing_water" | "water" if is_default_ns => {
            return Some(Cow::Borrowed("minecraft:water"));
        }
        "flowing_lava" | "lava" if is_default_ns => {
            return Some(Cow::Borrowed("minecraft:lava"));
        }
        _ => {}
    }
    match namespace {
        // Bare or empty-namespace: validate the path before
        // building the owned `minecraft:` prefix, so a refused
        // name allocates nothing. The built namespace is known
        // valid and needs no check.
        None | Some("") => {
            if bare.is_empty() || !Identifier::is_valid_path(bare) {
                return None;
            }
            let mut folded = String::with_capacity("minecraft:".len() + bare.len());
            folded.push_str("minecraft:");
            folded.push_str(bare);
            Some(Cow::Owned(folded))
        }
        // Already namespaced: borrow the caller's slice as-is.
        // Delegate the charset to the one identifier owner: its
        // `is_valid_namespace` also refuses the lone `..`
        // namespace, which a local charset copy accepted even
        // though vanilla `ResourceLocation` refuses it. The
        // nonempty path check stays: vanilla's validators alone
        // allow an empty path. (The namespace is nonempty here:
        // the empty spelling took the branch above, so
        // `is_default_ns` in this branch means the namespace is
        // exactly the known-valid `minecraft` literal and its
        // charset scan is skipped per tick; only a foreign
        // namespace still pays it, and the path is always
        // validated either way.)
        Some(namespace) => {
            let valid = !bare.is_empty()
                && (is_default_ns || Identifier::is_valid_namespace(namespace))
                && Identifier::is_valid_path(bare);
            valid.then_some(Cow::Borrowed(name))
        }
    }
}

pub(crate) fn read_list(
    tag: &Tag,
    mut resolve: impl FnMut(&str) -> Option<TickTypeId>,
) -> io::Result<Vec<SavedTick>> {
    let Tag::List(entries) = tag else {
        return Err(invalid("saved ticks are not a list"));
    };
    // The entry count is known up front: one exact allocation
    // instead of the collect growth series. The `?`s keep the
    // collect short-circuit: entries after the first error are
    // never resolved.
    let mut ticks = Vec::with_capacity(entries.len());
    for entry in entries {
        // One pass over the compound collects all six fields.
        // Six `entry.get` calls instead each re-encoded the key
        // into a thread-local buffer and searched the `BTreeMap`
        // again, per tick. Fields are only collected here and
        // checked below in the original order (name, resolve,
        // then x/y/z/t/p), so error precedence is unchanged;
        // extra keys are ignored and a non-compound entry still
        // reports the missing type name.
        const I: u16 = b'i' as u16;
        const X: u16 = b'x' as u16;
        const Y: u16 = b'y' as u16;
        const Z: u16 = b'z' as u16;
        const T: u16 = b't' as u16;
        const P: u16 = b'p' as u16;
        let (mut name_tag, mut x, mut y, mut z, mut t, mut p) =
            (None, None, None, None, None, None);
        if let Tag::Compound(map) = entry {
            for (key, value) in map {
                match key.0.as_slice() {
                    [I] => name_tag = Some(value),
                    [X] => x = Some(value),
                    [Y] => y = Some(value),
                    [Z] => z = Some(value),
                    [T] => t = Some(value),
                    [P] => p = Some(value),
                    _ => {}
                }
            }
        }
        let Some(Tag::String(name)) = name_tag else {
            return Err(invalid("saved tick is missing type name"));
        };
        // A registry name is short ASCII, so decode its UTF-16
        // units into a stack buffer instead of allocating a
        // `String` per tick. Anything longer or non-ASCII (an
        // unpaired surrogate included) takes the owned decode,
        // preserving its error and the fold's refusal exactly.
        let mut buf = [0u8; 64];
        let mut ascii = name.0.len() <= buf.len();
        if ascii {
            for (dst, &unit) in buf.iter_mut().zip(&name.0) {
                if unit >= 128 {
                    ascii = false;
                    break;
                }
                *dst = unit as u8;
            }
        }
        let name: Cow<'_, str> = if ascii {
            // Every unit is < 128, so the bytes are valid UTF-8;
            // the empty fallback would only refuse the name.
            Cow::Borrowed(std::str::from_utf8(&buf[..name.0.len()]).unwrap_or_default())
        } else {
            Cow::Owned(name.to_string().map_err(|e| invalid(e.to_string()))?)
        };
        // The fold is this module's job, not each resolver's: a
        // Bedrock-authored `flowing_water`/bare name must reach the
        // Horizon registry resolver already canonical, or the same
        // list resolves or fails depending on the caller's table.
        let folded = bedrock_saved_name(&name)
            .ok_or_else(|| invalid("saved tick type name is not a valid identifier"))?;
        let kind = resolve(&folded).ok_or_else(|| invalid("unknown saved tick type"))?;
        let int = |value: Option<&Tag>, key| {
            // NbtOps/Codec.INT use Number.intValue, including narrowing
            // longs and Java's saturating float conversion.
            match value {
                Some(Tag::Byte(v)) => Ok(i32::from(*v)),
                Some(Tag::Short(v)) => Ok(i32::from(*v)),
                Some(Tag::Int(v)) => Ok(*v),
                Some(Tag::Long(v)) => Ok(*v as i32),
                Some(Tag::Float(v)) => Ok(f32::from_bits(*v) as i32),
                Some(Tag::Double(v)) => Ok(f64::from_bits(*v) as i32),
                _ => Err(invalid(format!("saved tick is missing number {key}"))),
            }
        };
        ticks.push(SavedTick {
            kind,
            pos: BlockPos::new(int(x, "x")?, int(y, "y")?, int(z, "z")?),
            delay: int(t, "t")?,
            priority: TickPriority::by_value(int(p, "p")?),
        });
    }
    Ok(ticks)
}

pub(crate) fn write_list(
    ticks: &[SavedTick],
    mut name: impl FnMut(TickTypeId) -> Option<String>,
) -> io::Result<Tag> {
    // Exact capacity up front, as in `read_list`; the `?`s stop
    // at the first unknown ID without naming later ticks.
    let mut entries = Vec::with_capacity(ticks.len());
    for tick in ticks {
        let name = name(tick.kind).ok_or_else(|| invalid("unknown saved tick type ID"))?;
        // Write the canonical Horizon name even when the caller's
        // table speaks Bedrock (`flowing_water`, bare names), so a
        // written list never depends on which side authored it.
        let name = bedrock_saved_name(&name)
            .ok_or_else(|| invalid("saved tick type name is not a valid identifier"))?;
        entries.push(Tag::compound([
            ("i", Tag::String((&*name).into())),
            ("x", Tag::Int(tick.pos.x)),
            ("y", Tag::Int(tick.pos.y)),
            ("z", Tag::Int(tick.pos.z)),
            ("t", Tag::Int(tick.delay)),
            ("p", Tag::Int(tick.priority as i32)),
        ]));
    }
    Ok(Tag::List(entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Canonical Horizon names only: `read_list` owns the Bedrock fold,
    // so a resolver never repeats it.
    fn resolve(name: &str) -> Option<TickTypeId> {
        match name {
            "minecraft:water" => Some(TickTypeId(0)),
            "minecraft:lava" => Some(TickTypeId(1)),
            "minecraft:sand" => Some(TickTypeId(2)),
            _ => None,
        }
    }

    #[test]
    fn bedrock_names_fold_onto_the_horizon_registry_name() {
        let some = |s: &str| Some(Cow::Borrowed(s));
        assert_eq!(bedrock_saved_name("flowing_water"), some("minecraft:water"));
        assert_eq!(
            bedrock_saved_name("minecraft:flowing_lava"),
            some("minecraft:lava")
        );
        assert_eq!(bedrock_saved_name("sand"), some("minecraft:sand"));
        assert_eq!(bedrock_saved_name("minecraft:sand"), some("minecraft:sand"));
        // Vanilla `Identifier.parse` defaults an empty namespace to
        // `minecraft`, so the `:path` spelling folds exactly like
        // the bare one, split fluids included, and reaches the
        // resolver already canonical.
        assert_eq!(bedrock_saved_name(":sand"), some("minecraft:sand"));
        assert_eq!(bedrock_saved_name(":water"), some("minecraft:water"));
        assert_eq!(
            bedrock_saved_name(":flowing_lava"),
            some("minecraft:lava")
        );
        let colon = Tag::List(vec![Tag::compound([
            ("i", Tag::String(":flowing_water".into())),
            ("x", Tag::Int(0)),
            ("y", Tag::Int(64)),
            ("z", Tag::Int(0)),
            ("t", Tag::Int(1)),
            ("p", Tag::Int(0)),
        ])]);
        let read = read_list(&colon, resolve).unwrap();
        assert_eq!(read[0].kind, TickTypeId(0));
        assert_eq!(read[0].delay, 1);
        // A foreign namespace is never guessed vanilla.
        assert_eq!(
            bedrock_saved_name("mod:flowing_water"),
            some("mod:flowing_water")
        );
        assert_eq!(bedrock_saved_name("mod:water"), some("mod:water"));
        // The refused lone `..` namespace does not fold either.
        assert_eq!(bedrock_saved_name("..:flowing_water"), None);
        assert_eq!(bedrock_saved_name("minecraft:.."), some("minecraft:.."));
        // Names vanilla's ResourceLocation refuses are not folded into
        // a persisted-but-unresolvable spelling. The lone `..`
        // namespace is refused even though `.` is a valid namespace
        // character; `..` as a path and `...` as a namespace are
        // valid identifiers and must not be over-refused.
        for bad in [
            "",
            ":",
            "minecraft:",
            "::water",
            ":Water",
            "..:water",
            "a:b:c",
            "Minecraft:Water",
            "wa ter",
            // Skipping the known-valid `minecraft` namespace
            // scan must not skip path validation with it.
            "minecraft:Water",
            "minecraft:wa ter",
            "minecraft:a:b",
        ] {
            assert_eq!(bedrock_saved_name(bad), None, "{bad:?}");
        }
        assert_eq!(bedrock_saved_name("mod:.."), some("mod:.."));
        assert_eq!(bedrock_saved_name("...:water"), some("...:water"));
        assert_eq!(TickKind::Block.field(), "block_ticks");
        assert_eq!(TickKind::Fluid.field(), "fluid_ticks");
    }

    #[test]
    fn canonical_saved_names_borrow_instead_of_allocating() {
        // The hot save/load spellings must not allocate per tick:
        // an already-namespaced name borrows the caller's slice
        // itself, and a split fluid folds onto a static name.
        // Only a name missing its namespace is built owned.
        let canonical = "minecraft:sand";
        assert!(matches!(
            bedrock_saved_name(canonical),
            Some(Cow::Borrowed(s)) if std::ptr::eq(s, canonical)
        ));
        let foreign = "mod:flowing_water";
        assert!(matches!(
            bedrock_saved_name(foreign),
            Some(Cow::Borrowed(s)) if std::ptr::eq(s, foreign)
        ));
        assert!(matches!(
            bedrock_saved_name("flowing_water"),
            Some(Cow::Borrowed("minecraft:water"))
        ));
        assert!(matches!(
            bedrock_saved_name("sand"),
            Some(Cow::Owned(s)) if s == "minecraft:sand"
        ));
        assert!(matches!(
            bedrock_saved_name(":sand"),
            Some(Cow::Owned(s)) if s == "minecraft:sand"
        ));
    }

    #[test]
    fn a_saved_list_round_trips_with_priority_clamped() {
        let ticks = [
            SavedTick {
                kind: TickTypeId(0),
                pos: BlockPos::new(3, 64, -5),
                delay: 7,
                priority: TickPriority::High,
            },
            SavedTick {
                kind: TickTypeId(2),
                pos: BlockPos::new(3, 65, -5),
                delay: -1,
                priority: TickPriority::ExtremelyLow,
            },
        ];
        let tag = write_list(&ticks, |id| match id.0 {
            0 => Some("minecraft:water".to_owned()),
            2 => Some("minecraft:sand".to_owned()),
            _ => None,
        })
        .unwrap();
        assert_eq!(read_list(&tag, resolve).unwrap(), ticks);
        // A Bedrock-speaking name table still writes canonical names.
        let bedrock_written = write_list(&ticks, |id| match id.0 {
            0 => Some("flowing_water".to_owned()),
            2 => Some("sand".to_owned()),
            _ => None,
        })
        .unwrap();
        assert_eq!(bedrock_written, tag);
        // An out-of-range saved priority clamps like vanilla byValue.
        let wild = Tag::List(vec![Tag::compound([
            ("i", Tag::String("flowing_lava".into())),
            ("x", Tag::Long(0x1_0000_0001)),
            ("y", Tag::Double(f64::INFINITY.to_bits())),
            ("z", Tag::Byte(-2)),
            ("t", Tag::Float(2.9f32.to_bits())),
            ("p", Tag::Int(99)),
        ])]);
        let read = read_list(&wild, resolve).unwrap();
        assert_eq!(read[0].kind, TickTypeId(1));
        assert_eq!(read[0].pos, BlockPos::new(1, i32::MAX, -2));
        assert_eq!(read[0].delay, 2);
        assert_eq!(read[0].priority, TickPriority::ExtremelyLow);
    }

    #[test]
    fn stack_decoded_names_and_exact_capacity_keep_the_old_semantics() {
        let one = |name: Tag| {
            Tag::compound([
                ("i", name),
                ("x", Tag::Int(0)),
                ("y", Tag::Int(64)),
                ("z", Tag::Int(0)),
                ("t", Tag::Int(1)),
                ("p", Tag::Int(0)),
            ])
        };
        let entry = |name: Tag| Tag::List(vec![one(name)]);
        // A 64-unit name fills the stack buffer exactly and a
        // 65-unit name takes the owned decode; both resolve.
        for total in [64, 65] {
            let expected = format!("minecraft:{}", "a".repeat(total - "minecraft:".len()));
            let read = read_list(&entry(Tag::String(expected.as_str().into())), |name| {
                (name == expected).then_some(TickTypeId(7))
            })
            .unwrap();
            assert_eq!(read[0].kind, TickTypeId(7));
        }
        // Non-ASCII and unpaired-surrogate names still refuse via
        // the owned decode, even if a resolver would accept them.
        assert!(read_list(
            &entry(Tag::String("minecraft:é".into())),
            |_| Some(TickTypeId(0))
        )
        .is_err());
        assert!(read_list(
            &entry(Tag::String(horizon_core::nbt::JavaString(vec![0xd800]))),
            |_| Some(TickTypeId(0))
        )
        .is_err());
        // Both directions allocate the output exactly once, sized
        // to the input, instead of growing by doubling.
        let tick = |delay| SavedTick {
            kind: TickTypeId(2),
            pos: BlockPos::new(0, 64, 0),
            delay,
            priority: TickPriority::Normal,
        };
        let ticks = [tick(0), tick(1), tick(2)];
        let Tag::List(written) =
            write_list(&ticks, |_| Some("minecraft:sand".to_owned())).unwrap()
        else {
            panic!("write_list returns a list");
        };
        assert_eq!(written.capacity(), ticks.len());
        let read = read_list(&Tag::List(written), resolve).unwrap();
        assert_eq!(read.capacity(), ticks.len());
        assert_eq!(read, ticks);
        // The loops still stop at the first error: later entries
        // are never resolved or named.
        let calls = std::cell::Cell::new(0);
        let mixed = Tag::List(vec![
            one(Tag::String("minecraft:sand".into())),
            one(Tag::String("minecraft:unknown".into())),
            one(Tag::String("minecraft:sand".into())),
        ]);
        assert!(read_list(&mixed, |name| {
            calls.set(calls.get() + 1);
            resolve(name)
        })
        .is_err());
        assert_eq!(calls.get(), 2);
        let named = std::cell::Cell::new(0);
        assert!(write_list(&ticks, |_| {
            named.set(named.get() + 1);
            (named.get() < 2).then(|| "minecraft:sand".to_owned())
        })
        .is_err());
        assert_eq!(named.get(), 2);
    }

    #[test]
    fn single_pass_field_collection_keeps_lookup_semantics() {
        // Distinct values per field, plus decoy keys that a
        // prefix/first-unit match would wrongly take for the real
        // one (`ii`/`xx` sort after `i`/`x`, so they would also
        // overwrite it): only the exact one-letter keys count,
        // and each lands in its own field.
        let entry = Tag::List(vec![Tag::compound([
            ("p", Tag::Int(-1)),
            ("t", Tag::Int(4)),
            ("z", Tag::Int(3)),
            ("y", Tag::Int(2)),
            ("x", Tag::Int(1)),
            ("i", Tag::String("minecraft:sand".into())),
            ("ii", Tag::String("minecraft:water".into())),
            ("xx", Tag::Int(99)),
            ("I", Tag::String("minecraft:lava".into())),
            ("X", Tag::Int(98)),
            ("extra", Tag::Int(97)),
        ])]);
        let read = read_list(&entry, resolve).unwrap();
        assert_eq!(read[0].kind, TickTypeId(2));
        assert_eq!(read[0].pos, BlockPos::new(1, 2, 3));
        assert_eq!(read[0].delay, 4);
        assert_eq!(read[0].priority, TickPriority::High);
        // Error precedence is the old lookup order, not map
        // order: an unknown type is refused before the missing
        // numbers are even looked at, then x before y/z/t/p,
        // and a non-string `i` is the missing-name error.
        let err = |tag: Tag| read_list(&tag, resolve).unwrap_err().to_string();
        let unknown_no_numbers = Tag::List(vec![Tag::compound([(
            "i",
            Tag::String("minecraft:unknown".into()),
        )])]);
        assert_eq!(err(unknown_no_numbers), "unknown saved tick type");
        let missing_x = Tag::List(vec![Tag::compound([
            ("i", Tag::String("minecraft:sand".into())),
            ("y", Tag::Int(2)),
        ])]);
        assert_eq!(err(missing_x), "saved tick is missing number x");
        let non_numeric_x = Tag::List(vec![Tag::compound([
            ("i", Tag::String("minecraft:sand".into())),
            ("x", Tag::String("1".into())),
            ("y", Tag::Int(2)),
            ("z", Tag::Int(3)),
            ("t", Tag::Int(4)),
            ("p", Tag::Int(0)),
        ])]);
        assert_eq!(err(non_numeric_x), "saved tick is missing number x");
        let non_string_i = Tag::List(vec![Tag::compound([
            ("i", Tag::Int(0)),
            ("x", Tag::Int(1)),
            ("y", Tag::Int(2)),
            ("z", Tag::Int(3)),
            ("t", Tag::Int(4)),
            ("p", Tag::Int(0)),
        ])]);
        assert_eq!(err(non_string_i), "saved tick is missing type name");
    }

    #[test]
    fn malformed_saved_lists_are_refused_not_guessed() {
        assert!(read_list(&Tag::Int(0), resolve).is_err());
        let unknown = Tag::List(vec![Tag::compound([
            ("i", Tag::String("minecraft:unknown".into())),
            ("x", Tag::Int(0)),
            ("y", Tag::Int(0)),
            ("z", Tag::Int(0)),
            ("t", Tag::Int(0)),
            ("p", Tag::Int(0)),
        ])]);
        assert!(read_list(&unknown, resolve).is_err());
        assert!(write_list(
            &[SavedTick {
                kind: TickTypeId(9),
                pos: BlockPos::new(0, 0, 0),
                delay: 0,
                priority: TickPriority::Normal,
            }],
            |_| None
        )
        .is_err());
        // A malformed type name is refused on both sides, even when a
        // resolver/name table would have accepted the raw spelling.
        let bad_name = Tag::List(vec![Tag::compound([
            ("i", Tag::String("minecraft:".into())),
            ("x", Tag::Int(0)),
            ("y", Tag::Int(0)),
            ("z", Tag::Int(0)),
            ("t", Tag::Int(0)),
            ("p", Tag::Int(0)),
        ])]);
        assert!(read_list(&bad_name, |_| Some(TickTypeId(0))).is_err());
        assert!(write_list(
            &[SavedTick {
                kind: TickTypeId(0),
                pos: BlockPos::new(0, 0, 0),
                delay: 0,
                priority: TickPriority::Normal,
            }],
            |_| Some(String::new())
        )
        .is_err());
        // A non-compound entry and a missing number are refused, and
        // an empty list is a valid empty save.
        assert!(read_list(&Tag::List(vec![Tag::Int(0)]), resolve).is_err());
        let missing = Tag::List(vec![Tag::compound([
            ("i", Tag::String("minecraft:sand".into())),
            ("x", Tag::Int(0)),
        ])]);
        assert!(read_list(&missing, resolve).is_err());
        assert_eq!(
            read_list(&write_list(&[], |_| None).unwrap(), resolve).unwrap(),
            Vec::new()
        );
    }
}
