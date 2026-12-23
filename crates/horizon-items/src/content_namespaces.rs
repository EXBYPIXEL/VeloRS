//! The namespaces content mods add to a resource root, which loaders read
//! besides `minecraft`.
//!
//! Bedrock production callers: `src/config.rs::ensure_layout` reads
//! the marker from the `datapacks/` resource root at startup and on
//! `/reload` (via `src/server.rs`), excludes the marker itself from
//! the datapack entry count, and reports the validated namespaces in
//! the layout/reload log; and the operator-datapack loaders reached
//! from `src/crafting.rs` (`recipe_sources::load_bedrock` and
//! `recipe_filters::RecipeFilters::load_bedrock`) discover a pack
//! root's namespaces through [`datapack_namespaces`] -- the one
//! owner of that scan, replacing the two hand-rolled copies those
//! loaders carried (one validated through `qualified`, which let
//! trailing-dot and Win32 device names through, the other not
//! validated at all). The tag walk is the union of both owners:
//! `recipe_sources`' item-condition facts load item tags through
//! `items::load_tags`, whose namespace walk is [`tag_namespaces`]
//! over the pack root -- the marker's namespaces plus the scan's,
//! so an operator pack needs no marker for its own namespaces'
//! item tags to answer `item_tag_empty` (and so for a conditioned
//! recipe to load) either, exactly as it needs none for its
//! recipes or filters; the marker alone gated that walk before,
//! so a pack whose recipes loaded by scan still answered every
//! foreign tag empty unless the operator also wrote a marker no
//! recipe/filter loader asked for. The built-root entry points that
//! read the marker for recipe/filter namespaces (`recipe_sources::sources`,
//! `RecipeFilters::load`) have no production caller from `src/`
//! yet (tests, and `sources_with` with filters applied, which the
//! operator path disables).
//!
//! Known gap (integrator-owned caller, not fixable in this file):
//! a capitalised operator folder (`data/Salvage/`) is returned
//! under its folder spelling so loaders can join the real
//! directory. The recipe/filter loaders canonicalise the ids
//! they mint from it (through `qualified`), but the sole
//! [`tag_namespaces`] caller, `items::load_tag_lists`, uses the
//! returned string both as the directory component and verbatim
//! as the tag id's namespace, so that pack's tags key as
//! `Salvage:<path>` while canonical lookups ask
//! `salvage:<path>`; only the consumers that canonicalise keys
//! on the way in (`recipe_sources`' `item_tag_empty` facts,
//! `enchant::holder_sets`) see them. What this file can do --
//! and now does for every canonical slot it lists (`minecraft`,
//! `c`, a marker namespace), not just `c` -- is list the folder
//! spelling beside the canonical one when only a capitalised
//! folder exists, so the walk at least joins the real directory
//! on a case-sensitive filesystem instead of joining
//! `data/salvage/...` and missing a `Salvage/` folder (or
//! `data/minecraft/...` and missing `Minecraft/`'s tag
//! overrides, which the recipe/filter loaders already read).
//! Lowercasing here would miss the folder instead:
//! `Vec<String>` conflates folder spelling with canonical
//! namespace, so the remaining fix is in `items.rs` -- carry
//! both (join the folder spelling, key tags by the lowercased
//! namespace). Exact-spelling folders are unaffected.
//!
//! Visibility is compile-enforced to that wiring: only [`MARKER`]
//! and [`namespaces`] are `pub`, because `src/config.rs` (outside
//! this crate) calls both in production; [`datapack_namespaces`]
//! and [`tag_namespaces`] are `pub(crate)`, reached only by this
//! crate's loaders above.
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::Path,
};

/// In a root built here: the namespaces the content mods own (their ids and
/// listed namespaces), which loaders read besides `minecraft`.
pub const MARKER: &str = "horizon-mod-content.json";

/// A generated marker lists one short string per content mod, so even
/// thousands of mods stay far below this. Anything larger is not a
/// marker this build wrote.
const MAX_MARKER_BYTES: u64 = 1024 * 1024;

/// The content mods' namespaces in a root built by `mod_content::build`; none in any
/// other root, so vanilla's loaders read exactly what they did.
///
/// The marker sits in the operator's `datapacks/` root, read at
/// startup and on `/reload`, so only a bounded regular file in the
/// root itself is read: a FIFO/device there would block `fs::read`
/// (and startup) forever, an unbounded file would be slurped whole
/// before decoding, and a symbolic link there would name whatever
/// file outside the root it points at, not a marker the root holds.
pub fn namespaces(root: &Path) -> Vec<String> {
    let marker = root.join(MARKER);
    // Open first, then judge the opened handle: checking the path and
    // re-opening it for `fs::read` left a window where the marker
    // could be swapped for a FIFO (blocking startup) or grown past
    // the bound (slurped whole). The open is
    // `horizon_core::no_follow::open`, the one owner of that test:
    // non-blocking and no-follow on Unix (a FIFO or link already in
    // place can neither hang it nor lead it out of the root),
    // reparse-point open plus handle check on Windows. The
    // hand-rolled `O_NONBLOCK | O_NOFOLLOW` branch that lived here
    // for Linux/Android is deleted -- its premise (that owner
    // replaced custom flags with NOFOLLOW alone, so a FIFO marker
    // would block) is stale: the owner adds NONBLOCK itself. The
    // handle's metadata then rejects anything but a regular file,
    // and the read is capped at the bound plus one byte so a file
    // growing mid-read is rejected, not truncated into a prefix
    // that might still decode.
    let opened = {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        horizon_core::no_follow::open(&options, &marker)
    };
    let Ok(file) = opened else {
        return Vec::new();
    };
    let Ok(metadata) = file.metadata() else {
        return Vec::new();
    };
    if !metadata.is_file() || metadata.len() > MAX_MARKER_BYTES {
        return Vec::new();
    }
    // Capacity from the length just checked against the bound, so
    // the capped read does not regrow the buffer as it fills.
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    if file
        .take(MAX_MARKER_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_MARKER_BYTES
    {
        return Vec::new();
    }
    decode_namespaces(&bytes)
}

/// Namespaces from the generated content marker.
/// Never `minecraft`, which a root built before that was left out could list.
///
/// Every caller joins a namespace straight into a path under the root
/// (`data/<ns>/tags/...`, `data/<ns>/recipe_filter`, `data/<ns>/recipe`),
/// so only a real Minecraft namespace survives (one owner:
/// `horizon_core::level_id::valid_level_namespace`): non-empty, lowercase
/// `[a-z0-9_.-]`, not ending in `.`, and not a Win32 device name.
/// Anything else (`../elsewhere`, `a/b`,
/// `a:b`, uppercase, empty, `...`, `salvage.`, `nul`) is dropped instead of
/// letting a malformed or hostile marker read outside `data/` or name a
/// namespace no loader could ever match. Duplicates collapse to their
/// first occurrence, so a marker listing a mod twice cannot make loaders
/// walk its directories twice
/// (double tag layers, double recipe filters). A non-string entry is
/// dropped on its own, like any other malformed entry, instead of
/// failing the whole decode and silently losing every mod namespace
/// listed beside it -- a number past `f64`'s range included: `1e400`
/// is well-formed JSON, but converting it, as the entry decode once
/// did, errors `number out of range` and took every namespace
/// beside it down with it. A UTF-8 BOM (the marker sits in the
/// operator's `datapacks/` root, where a Windows editor
/// round-trip adds one, as with the other operator files) is
/// stripped first instead of failing the whole decode the same
/// silent way.
fn decode_namespaces(bytes: &[u8]) -> Vec<String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    serde_json::from_slice::<DecodedNamespaces>(bytes)
        .map(|decoded| decoded.0)
        .unwrap_or_default()
}

/// The marker decoded as it is read, entry by entry, instead of
/// into a `serde_json::Value` tree first: that tree allocated a
/// `String` per listed entry (and a node per nested non-string)
/// before validation dropped or deduplicated any of them, so a
/// marker repeating one namespace thousands of times -- up to the
/// size bound, hundreds of thousands of repeats -- allocated per
/// repeat at startup and on every `/reload`, despite the decode
/// keeping one. Here a plain entry borrows its bytes from the
/// marker, membership is a set lookup (not a scan of the output,
/// which made many entries quadratic), and only a surviving
/// namespace is cloned, into the output: a plain repeat allocates
/// nothing. Each entry is captured raw (`RawValue`, the feature
/// this crate's other decoders already enable) and converted only
/// when it is a string, so a non-string entry drops from its raw
/// text alone -- a number past `f64`'s range (`1e400`, or one
/// nested in an object) is never converted and cannot fail the
/// decode the way converting it did; the raw capture still
/// validates nested structure, iteratively, so a deeply nested
/// non-string drops on its own too. An escaped spelling
/// (`"\u0073alvage"`) decodes to an owned string, kept in its
/// own set so it deduplicates
/// against the plain spelling in either order, and its raw
/// spelling is remembered borrowed so a verbatim repeat of it
/// drops without decoding (and allocating) again; one that does
/// not decode (a lone surrogate) drops on its own, repeat
/// included. A malformed marker
/// -- trailing content, a malformed nested entry -- still fails
/// the whole decode, exactly as the tree parse did.
struct DecodedNamespaces(Vec<String>);

impl<'de> serde::Deserialize<'de> for DecodedNamespaces {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Vec<String>;
            fn expecting(
                &self,
                formatter: &mut std::fmt::Formatter,
            ) -> std::fmt::Result {
                formatter.write_str("a list of content namespaces")
            }
            fn visit_seq<A>(self, mut seq: A) -> Result<Vec<String>, A::Error>
            where
                A: serde::de::SeqAccess<'de>,
            {
                let mut namespaces: Vec<String> = Vec::new();
                let mut seen: HashSet<&'de str> = HashSet::new();
                let mut seen_escaped: HashSet<String> = HashSet::new();
                // Raw escaped spellings already decoded (or already
                // failed to decode): the same raw text always
                // decodes the same way, so a repeat of it -- a
                // marker repeating one escaped namespace thousands
                // of times, like the plain repeats above -- is
                // dropped borrowed instead of allocating a fresh
                // decoded `String` per repeat only for the
                // deduplication below to throw it away. A
                // different escaped spelling of the same namespace
                // still decodes and deduplicates on the decoded
                // form, in either order against the plain one.
                let mut seen_escaped_raw: HashSet<&'de str> = HashSet::new();
                while let Some(entry) =
                    seq.next_element::<&'de serde_json::value::RawValue>()?
                {
                    // Only a string entry converts (see above): a
                    // plain one borrows the bytes between its
                    // quotes, an escaped one decodes owned, and
                    // anything else -- or an escaped string that
                    // does not decode -- drops on its own.
                    let raw: &'de str = entry.get();
                    let Some(inner) = raw
                        .strip_prefix('"')
                        .and_then(|rest| rest.strip_suffix('"'))
                    else {
                        continue;
                    };
                    // Validation first: the namespace charset
                    // (`[a-z0-9_.-]`, see `decode_namespaces`)
                    // holds no backslash, so a raw spelling that
                    // validates is plain -- no escape in it could
                    // decode to anything else -- and the common
                    // generated marker's entries skip the separate
                    // backslash scan that only told the two
                    // spellings apart before validation scanned
                    // the same bytes again. A raw spelling that
                    // does not validate is escaped (decoded, then
                    // judged on its decoded form, as before) or
                    // plain and invalid, dropping on its own.
                    if horizon_core::level_id::valid_level_namespace(inner) {
                        if inner != "minecraft"
                            // An empty set cannot hold the name:
                            // looking it up anyway hashed every
                            // plain entry a second time on the
                            // common marker with no escaped
                            // spelling at all.
                            && (seen_escaped.is_empty()
                                || !seen_escaped.contains(inner))
                            && seen.insert(inner)
                        {
                            namespaces.push(inner.to_owned());
                        }
                    } else if inner.contains('\\') {
                        if !seen_escaped_raw.insert(inner) {
                            continue;
                        }
                        let Ok(namespace) =
                            serde_json::from_str::<String>(raw)
                        else {
                            continue;
                        };
                        if namespace != "minecraft"
                            && horizon_core::level_id::valid_level_namespace(
                                &namespace,
                            )
                            && (seen.is_empty()
                                || !seen.contains(namespace.as_str()))
                            // Membership before the clone the set
                            // insert needs: a repeat of an escaped
                            // spelling cloned the string only to
                            // drop the clone when the insert
                            // reported the duplicate. An empty
                            // set skips that lookup's hash too.
                            && (seen_escaped.is_empty()
                                || !seen_escaped.contains(&namespace))
                            && seen_escaped.insert(namespace.clone())
                        {
                            namespaces.push(namespace);
                        }
                    }
                }
                Ok(namespaces)
            }
        }
        deserializer.deserialize_seq(Visitor).map(DecodedNamespaces)
    }
}

/// The namespaces an operator datapack root actually holds: every
/// directory under `data/` besides an exact `minecraft` (the vanilla
/// override folder every loader reads explicitly; a capitalised
/// variant beside no exact folder is returned, see below), in name
/// order, each once.
///
/// This is the Bedrock harmonization of Horizon's marker list for a
/// root no `mod_content::build` produced: an operator pack declares
/// its namespaces by holding them, so discovery is the scan -- but
/// through the same validation the marker decode applies, which the
/// loaders' own scans did not share. A directory whose name no
/// namespace can be (`my mod`, `salvage.`, `con`, `nul.json`) selects
/// nothing: its files' ids could never match a canonical lookup, and
/// on Windows the trailing-dot/device spellings name a different
/// folder or device than the one listed. Case is the one leniency
/// the scan keeps over the marker: a `Salvage/` folder an operator
/// copied in still loads (the loaders join the real directory name
/// and canonicalise ids through `qualified`), so validation judges
/// the lowercased name while the returned name is the folder's own.
/// That canonicalisation is also the identity: `Salvage/` beside
/// `salvage/` is one namespace, not two walks of it -- the
/// exact-spelling folder wins when both exist, as the canonical
/// one. The vanilla folder follows the same rule, not a blanket
/// exclusion: an exact `minecraft/` is the folder the loaders
/// already read explicitly and is left to that read, but a pack
/// holding only a capitalised `Minecraft/` (copied in from a
/// case-insensitive filesystem) holds its vanilla overrides
/// there, and on a case-sensitive filesystem the loaders'
/// explicit `data/minecraft/...` join misses that folder
/// entirely -- excluding it from the scan too silently dropped
/// every recipe/filter override the pack ships, where the same
/// capitalisation on any other namespace loads. So the variant
/// spelling is returned like any other capitalised folder and
/// the recipe/filter loaders canonicalise the ids they mint
/// from it to `minecraft:...` (on a case-insensitive filesystem
/// their explicit read reaches the same folder, and both merges
/// replace by canonical id, so the second walk changes
/// nothing); beside an exact `minecraft/` the exact folder wins
/// and the variant is not returned, as with any other namespace.
/// A plain file under `data/` is not a namespace, and neither is a
/// linked folder (a symlink, or a Windows junction) -- `data/`
/// itself included: scanning through a linked `data/` would list
/// every namespace folder of wherever it points, none of them held
/// by the pack, so that is an error for the caller to report like
/// any other unreadable `data/`, not a scan. The loaders join
/// the returned name straight under `data/`, so following a link
/// would read recipes/filters from wherever it points -- outside
/// the pack, or a second walk of a namespace already listed --
/// instead of a folder the pack itself holds, the same no-follow
/// rule the marker read above applies. Neither is a folder whose
/// name is not UTF-8: the namespace charset is ASCII, so such a name
/// can only be dropped, never lossily respelled into a folder it
/// does not name. An unreadable `data/` -- including an entry the
/// listing itself fails on partway, or a candidate entry (one
/// whose name could select a namespace) whose type cannot be
/// read -- is the caller's to report or swallow, as each loader did before
/// this owner existed:
/// silently flattening that error away would return a partial scan
/// as success, dropping a namespace's recipes/filters with no
/// warning anywhere. The one exception is a candidate that
/// vanished between the listing and its stat (`NotFound`): it
/// selects nothing, like a candidate replaced by a plain file or
/// a link in the same window, instead of dropping every namespace
/// beside it when an operator swaps pack folders under a
/// `/reload`; any other type-read failure still errors.
pub(crate) fn datapack_namespaces(root: &Path) -> std::io::Result<Vec<String>> {
    let data = root.join("data");
    // The link test is on `data/` itself, before listing it:
    // `read_dir` follows a link there and would report the target's
    // namespace folders as the pack's own (see above). A missing
    // `data/` keeps its `NotFound` error from this same check.
    if horizon_core::no_follow::is_link(&fs::symlink_metadata(&data)?) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "datapack data folder is a link",
        ));
    }
    // One entry per canonical namespace (see above): the
    // exact-spelling folder wins when both exist, else the
    // smallest spelling, so the choice never depends on listing
    // order. Grouping is a sort of the selected spellings by
    // canonical name once the scan ends, the comparator
    // lowercasing bytes on the fly: keying the grouping in a
    // tree allocated a cloned canonical key and a tree node per
    // kept namespace past a few dozen folders, only to drop the
    // keys again below, and a linearly scanned list's
    // comparisons grow quadratically in the folders held. The
    // sort allocates neither, at any folder count. A name with
    // no uppercase letter is already its canonical form, so it
    // is judged borrowed: lowercasing it first allocated a copy
    // per entry under `data/` -- wasted outright for a name no
    // namespace can be (`my mod`, `con`, `salvage.`). Only a
    // capitalised name allocates its lowercase form, to be
    // judged on it. Each name is judged borrowed first, as its
    // own canonical form: a valid namespace's charset is
    // lowercase-only, so a name that validates already holds no
    // uppercase letter, and the separate uppercase scan that
    // once ran before validation rescanned every ordinary
    // lowercase folder -- the common case, `minecraft` included
    // -- only to rediscover that. Only a name validation
    // refuses pays that scan, to tell a capitalised folder
    // (lowercased, then judged again) from an invalid lowercase
    // one (the same two scans as before, in the other order); a
    // capitalised folder additionally pays validation up to its
    // first uppercase byte, where the charset check refuses it
    // -- one byte for the usual `Salvage/` spelling.
    let mut candidates: Vec<String> = Vec::new();
    for entry in fs::read_dir(data)? {
        let entry = entry?;
        // The name is judged before the entry is stat'ed: a name
        // that is not UTF-8 or no namespace can be selects nothing
        // whatever its type, so reading that type was a wasted
        // syscall per such entry -- and, worse, a type read that
        // failed on an entry that could never select anything
        // failed the whole scan, dropping every real namespace
        // beside it. A candidate name still gets the metadata
        // read below, and its failure still errors for the caller,
        // unless it vanished in between (see `candidate_selects`).
        let Ok(namespace) = entry.file_name().into_string() else {
            continue;
        };
        let valid =
            if horizon_core::level_id::valid_level_namespace(&namespace) {
                true
            } else if namespace.bytes().any(|byte| byte.is_ascii_uppercase()) {
                horizon_core::level_id::valid_level_namespace(
                    &namespace.to_ascii_lowercase(),
                )
            } else {
                false
            };
        if valid {
            // The entry's own metadata, never `path().is_dir()`: that
            // follows links and swallows stat errors as "not a
            // folder", silently dropping a namespace the listing
            // did return. `DirEntry::metadata` does not traverse
            // the link; `candidate_selects` judges it.
            if candidate_selects(entry.metadata())? {
                candidates.push(namespace);
            }
        }
    }
    // Canonical order groups case twins adjacently (see above):
    // spellings equal ignoring case are one namespace, and the
    // comparator's equivalence is exactly that, so each adjacent
    // run collapses in place to its best spelling -- the exact
    // one (no uppercase byte: a validated spelling's canonical
    // form is its lowercase, so exactness is exactly that), else
    // the smallest -- whichever order the listing, and so the
    // sort, handed the run over in.
    candidates.sort_unstable_by(|a, b| {
        a.bytes()
            .map(|byte| byte.to_ascii_lowercase())
            .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
    });
    let mut write = 0;
    let mut read = 0;
    while read < candidates.len() {
        let mut best = read;
        let mut next = read + 1;
        while next < candidates.len()
            && candidates[next].eq_ignore_ascii_case(&candidates[read])
        {
            let better = (
                candidates[next]
                    .bytes()
                    .any(|byte| byte.is_ascii_uppercase()),
                candidates[next].as_str(),
            ) < (
                candidates[best]
                    .bytes()
                    .any(|byte| byte.is_ascii_uppercase()),
                candidates[best].as_str(),
            );
            if better {
                best = next;
            }
            next += 1;
        }
        candidates.swap(write, best);
        write += 1;
        read = next;
    }
    candidates.truncate(write);
    // An exact `minecraft/` is left to the loaders' explicit read
    // (see above); only a capitalised variant with no exact folder
    // beside it -- the kept spelling is then the variant, the exact
    // folder winning the grouping whenever both exist -- stays in
    // the scan, so its overrides load on a case-sensitive
    // filesystem instead of being missed by both reads.
    candidates.retain(|namespace| namespace != "minecraft");
    // Plain name order for the loaders, as the scan listed before
    // canonical grouping existed. The unstable sort is enough:
    // the grouping above kept one spelling per canonical
    // namespace, so no two entries here are equal and a stable
    // sort's tie order could never be observed -- it only paid
    // for a scratch buffer on every scan past a handful of
    // namespaces.
    candidates.sort_unstable();
    let namespaces = candidates;
    Ok(namespaces)
}

/// Whether a candidate entry's own metadata selects its namespace:
/// a real folder the pack itself holds, not a plain file and not a
/// linked folder (a symlink, or a Windows junction -- the link
/// test is `horizon_core::no_follow::is_link`, not
/// `file_type().is_symlink()`, which a junction's file type is
/// not, so the file-type check let a junction namespace folder
/// through to be walked outside the pack). A candidate that
/// vanished between the listing and its stat (`NotFound`) selects
/// nothing either, like one replaced by a file or a link in the
/// same window: erroring there dropped every namespace beside it
/// when an operator swapped pack folders under a `/reload`, for a
/// folder the pack by then plainly did not hold. Any other
/// metadata failure is the caller's to report (see
/// [`datapack_namespaces`]).
fn candidate_selects(metadata: std::io::Result<fs::Metadata>) -> std::io::Result<bool> {
    match metadata {
        Ok(metadata) => {
            Ok(metadata.is_dir() && !horizon_core::no_follow::is_link(&metadata))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// The namespaces whose tags loaders read in `root`: `minecraft`, the
/// convention tags (`c`, shared between mods as on NeoForge and Fabric)
/// whenever any content namespace is present, the content mods' own
/// from the marker (a root built by `mod_content::build`, whose folders
/// may live only in the prepared data file the scan cannot see), and
/// every namespace folder the root actually holds
/// ([`datapack_namespaces`], an operator pack, which declares its
/// namespaces by holding them and writes no marker). The union, not
/// the marker alone: recipe/filter discovery on the operator path is
/// the scan, so gating the tag walk on the marker left an operator
/// pack's foreign item tags unread -- `item_tag_empty` answered empty
/// for a tag the pack itself ships, loading the fallback recipe a
/// present tag should have suppressed. A discovered folder whose
/// lowercased name a canonical slot below already lists
/// (`minecraft`, `c`, a marker namespace) is the same namespace,
/// listed under both spellings when the folder's differs: the
/// canonical spelling is what the caller seeds/gates by and what
/// joins a built root's prepared data or an exact-spelling
/// folder, the folder spelling is the only one that joins the
/// real directory on a case-sensitive filesystem when no exact
/// folder exists (the scan keeps one spelling per canonical
/// namespace, the exact one winning, so a variant here proves
/// there is none). Listing the canonical alone -- the previous
/// rule outside the `c` slot -- never walked a lone `Salvage/`
/// folder beside a marker listing `salvage`, nor a lone
/// `Minecraft/` folder's tag overrides at all, while the
/// recipe/filter loaders read both. A scan that fails
/// (no `data/`, a linked or unreadable one) leaves the marker's list
/// standing, as before the scan joined this walk; the operator
/// recipe/filter loaders report that same unreadable `data/` on
/// their own path.
pub(crate) fn tag_namespaces(root: &Path) -> Vec<String> {
    let mods = namespaces(root);
    let discovered = datapack_namespaces(root).unwrap_or_default();
    // The folder spelling of a canonical slot, when the scan kept
    // a capitalised variant: proof no exact-spelling folder
    // exists (the exact one wins the scan's grouping), so only
    // this spelling joins the real directory on a case-sensitive
    // filesystem, while the canonical spelling is what the
    // caller seeds/gates by and what joins a built root's
    // prepared data. Both are listed, canonical first (see the
    // doc above); on a case-insensitive filesystem both joins
    // reach the same folder, as the `c`/`C` pair already did,
    // and the consumers that canonicalise tag keys merge the
    // alias spellings instead of double-counting them.
    // Precomputed once, keyed by canonical namespace: looking a
    // variant up by rescanning `discovered` for every marker
    // namespace made the walk quadratic in the number of mods
    // (a marker may list thousands) times the folders held.
    // Only a spelling that differs from its lowercase form is a
    // variant; discovered names are validated ASCII, so that
    // difference is exactly a capitalised folder. With only a
    // handful of marker namespaces -- no marker at all (the
    // operator pack, the production Bedrock path) up to a few
    // mods, the common marker -- only that handful plus the
    // `minecraft`/`c` variants are ever queried, so the map (a
    // lowercased allocation and a hash insert per capitalised
    // folder held, however many, to answer those few queries)
    // is not built at all: each variant is found by scanning
    // `discovered`, which the scan already deduplicated by
    // canonical namespace, so at most one spelling can match and
    // an exact-spelling folder is not a variant. Past the
    // handful the queries outnumber what a scan per query can
    // save, and the map is built as before.
    const SCAN_VARIANT_LIMIT: usize = 8;
    let scan_variants = mods.len() <= SCAN_VARIANT_LIMIT;
    let variants: std::collections::HashMap<String, &str> = if scan_variants {
        std::collections::HashMap::new()
    } else {
        discovered
            .iter()
            .filter_map(|namespace| {
                // Only a capitalised folder is a variant, and
                // discovered names are validated ASCII, so that
                // is exactly an uppercase byte: lowercasing
                // first allocated a copy of every discovered
                // folder -- the lowercase majority included --
                // only to compare it equal and drop it, on
                // every tag load beside a marker.
                namespace
                    .bytes()
                    .any(|byte| byte.is_ascii_uppercase())
                    .then(|| {
                        (
                            namespace.to_ascii_lowercase(),
                            namespace.as_str(),
                        )
                    })
            })
            .collect()
    };
    let variant_of = |canonical: &str| {
        if scan_variants {
            discovered
                .iter()
                .find(|namespace| {
                    namespace.as_str() != canonical
                        && namespace.eq_ignore_ascii_case(canonical)
                })
                .map(String::as_str)
        } else {
            variants.get(canonical).copied()
        }
    };
    // Sized once to the walk's exact upper bound -- the
    // `minecraft`/`c` slots, every marker namespace, and every
    // discovered folder (a variant listed beside its canonical
    // slot is one of those folders, then excluded below) -- so
    // the pushes below never regrow and copy the list.
    let mut out = Vec::with_capacity(2 + mods.len() + discovered.len());
    out.push("minecraft".to_owned());
    // A discovered capitalised `Minecraft/` variant is the vanilla
    // folder under its folder spelling (returned so the
    // recipe/filter loaders can join it), not a content namespace:
    // it alone does not bring the convention slot in, but its tag
    // overrides are walked under the folder spelling beside
    // `minecraft`, like any other canonical slot's variant.
    if let Some(variant) = variant_of("minecraft") {
        out.push(variant.to_owned());
    }
    let has_content = !mods.is_empty()
        || discovered
            .iter()
            .any(|namespace| !namespace.eq_ignore_ascii_case("minecraft"));
    if !has_content {
        return out;
    }
    // The convention slot is always the canonical `c`, with a
    // capitalised `C/` folder's spelling beside it: the caller
    // seeds the vanilla convention item tags -- keyed `c:...`,
    // the ids conditioned recipes ask for -- only when the exact
    // `c` is listed, and a built root's `c` may live in the
    // prepared data file the scan cannot see. Listing the variant
    // alone (the previous spelling of this slot) walked `C/` but
    // silently dropped that seeding, so a pack whose only
    // convention folder is `C/` -- or a marker pack beside one --
    // lost the vanilla `c:` tags an exact `c/` pack keeps.
    out.push("c".to_owned());
    if let Some(variant) = variant_of("c") {
        out.push(variant.to_owned());
    }
    // No owned seen-set: the marker decode already deduplicates
    // its namespaces and drops `minecraft`, and the scan already
    // deduplicates discovered folders by canonical namespace, so
    // the only collisions left are the `c` slot against a marker
    // `c` and a discovered folder against a canonical slot
    // (`minecraft`, `c`, a marker namespace). The set that
    // stood here cloned every marker namespace into itself and
    // lowercased (allocated) every discovered folder on every
    // tag load -- on the operator path, where there is no marker
    // at all, purely to rediscover what the scan had already
    // deduplicated. The marker set below borrows instead, is
    // built only when folders were discovered to check against
    // it and the marker lists more than the handful above --
    // with a handful, each folder is checked against the marker
    // list itself, case-insensitively and without lowercasing
    // (allocating) every capitalised folder to hash it -- and
    // past the handful a discovered folder is lowercased only
    // when it is capitalised and a marker namespace could
    // claim it.
    let listed_mods: HashSet<&str> = if scan_variants || discovered.is_empty() {
        HashSet::new()
    } else {
        mods.iter().map(String::as_str).collect()
    };
    for namespace in &mods {
        if namespace.as_str() != "c" {
            // A marker namespace beside only a capitalised folder
            // gets the same pair: the canonical slot joins the
            // prepared data (or nothing), the folder spelling
            // joins the real directory.
            out.push(namespace.clone());
            if let Some(variant) = variant_of(namespace.as_str()) {
                out.push(variant.to_owned());
            }
        }
    }
    drop(variant_of);
    drop(variants);
    for namespace in discovered {
        let already_listed = namespace.eq_ignore_ascii_case("minecraft")
            || namespace.eq_ignore_ascii_case("c")
            || if scan_variants {
                mods.iter()
                    .any(|listed| namespace.eq_ignore_ascii_case(listed))
            } else {
                !listed_mods.is_empty()
                    && if namespace.bytes().any(|byte| byte.is_ascii_uppercase()) {
                        listed_mods.contains(namespace.to_ascii_lowercase().as_str())
                    } else {
                        listed_mods.contains(namespace.as_str())
                    }
            };
        if !already_listed {
            out.push(namespace);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// A root built while a mod's `data/minecraft/...` files still listed
    /// vanilla's namespace reads as if they hadn't.
    #[test]
    fn vanilla_is_never_a_content_namespace() {
        assert_eq!(
            super::decode_namespaces(br#"["minecraft", "salvage"]"#),
            ["salvage"]
        );
    }

    /// Callers join namespaces into paths under the root, so traversal,
    /// separators, uppercase and empty entries never survive decoding,
    /// and a mod listed twice is read once. Trailing dots go too: on
    /// Windows `...` collapses onto the parent directory and `salvage.`
    /// aliases `salvage`, walking it a second time. Real namespaces
    /// (inner dots, dashes, underscores, digits) pass in listed order.
    #[test]
    fn only_real_namespaces_survive_once() {
        assert_eq!(
            super::decode_namespaces(
                br#"["../elsewhere", "a/b", "a:b", "Upper", "", ".", "..",
                     "...", "salvage.", "salvage", "my-mod_2.0", "salvage"]"#
            ),
            ["salvage", "my-mod_2.0"]
        );
        // One non-string entry drops alone; the mods beside it survive.
        assert_eq!(
            super::decode_namespaces(br#"["salvage", 42, null, {"id": "x"}, "gem"]"#),
            ["salvage", "gem"]
        );
        // The decode streams entries instead of building a value
        // tree: a nested non-string is consumed and dropped like
        // a flat one, an escaped spelling deduplicates against
        // the plain one in either order, and a malformed marker
        // (a malformed nested entry, trailing content) still
        // fails the whole decode rather than keeping a prefix.
        assert_eq!(
            super::decode_namespaces(
                br#"["salvage", {"a": [1, {"b": "c"}]}, ["gem"], "gem"]"#
            ),
            ["salvage", "gem"]
        );
        assert_eq!(
            super::decode_namespaces(
                br#"["\u0073alvage", "salvage", "gem", "\u0067em"]"#
            ),
            ["salvage", "gem"]
        );
        // A non-string entry is captured raw, never converted: a
        // number past `f64`'s range -- well-formed JSON whose
        // conversion errors `number out of range` -- drops on its
        // own, flat or nested, instead of failing the whole
        // decode and losing the mods beside it; a deeply nested
        // non-string (the raw capture validates structure
        // iteratively) and an escaped string that does not
        // decode (a lone surrogate) drop on their own too.
        assert_eq!(
            super::decode_namespaces(
                br#"["salvage", 1e400, {"a": 1e400}, "\ud800", "gem"]"#
            ),
            ["salvage", "gem"]
        );
        let deep = format!(
            "[\"salvage\", {}{}, \"gem\"]",
            "[".repeat(300),
            "]".repeat(300)
        );
        assert_eq!(super::decode_namespaces(deep.as_bytes()), ["salvage", "gem"]);
        assert!(super::decode_namespaces(br#"[{"a":}, "salvage"]"#).is_empty());
        assert!(super::decode_namespaces(br#"["salvage"] trailing"#).is_empty());
        // A BOM from a Windows-editor round-trip keeps every namespace.
        assert_eq!(
            super::decode_namespaces(b"\xef\xbb\xbf[\"salvage\", \"gem\"]"),
            ["salvage", "gem"]
        );
        // A namespace names one folder under `data/`: 255 bytes is
        // the component limit, 256 names no directory a loader
        // could open and drops like any other malformed entry.
        let at_limit = "a".repeat(255);
        let over_limit = "a".repeat(256);
        assert_eq!(
            super::decode_namespaces(
                format!(r#"["{over_limit}", "{at_limit}"]"#).as_bytes()
            ),
            [at_limit]
        );
        assert!(super::decode_namespaces(b"not json").is_empty());
        assert!(super::decode_namespaces(br#"{"salvage": true}"#).is_empty());
        // Win32 device names, bare or with an extension stem, never
        // survive; near misses are ordinary namespaces.
        assert_eq!(
            super::decode_namespaces(
                br#"["con", "prn", "aux", "nul", "nul.json", "com0", "com9.foo",
                     "lpt0", "lpt9", "console", "auxiliary", "com10", "con-foo"]"#
            ),
            ["console", "auxiliary", "com10", "con-foo"]
        );
    }

    /// A mod owning the convention namespace does not get its tag
    /// directory walked twice; a vanilla root reads `minecraft` only.
    #[test]
    fn convention_namespace_is_listed_once() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(super::tag_namespaces(&root), ["minecraft"]);
        std::fs::write(root.join(super::MARKER), br#"["c", "salvage"]"#).unwrap();
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "salvage"]
        );
        // An operator pack declares its namespaces by holding them
        // and writes no marker: its folders join the walk (the
        // convention slot with them), and a capitalised twin
        // beside the exact-spelling folder the marker already
        // listed is not a second walk (the exact folder wins the
        // scan's grouping; a lone variant joins beside the
        // canonical slot, pinned below).
        for namespace in ["salvage", "Salvage", "gem"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "salvage", "gem"]
        );
        std::fs::remove_file(root.join(super::MARKER)).unwrap();
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "gem", "salvage"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The marker is read at startup/`/reload` from the operator's
    /// root: a directory in its place, or a file past the size bound
    /// (even otherwise-valid JSON padded with whitespace), reads as
    /// no content namespaces instead of blocking or slurping.
    #[test]
    fn only_a_bounded_regular_marker_is_read() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-bounded-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(super::MARKER)).unwrap();
        assert!(super::namespaces(&root).is_empty());
        std::fs::remove_dir_all(root.join(super::MARKER)).unwrap();
        let mut padded = br#"["salvage"]"#.to_vec();
        padded.resize(super::MAX_MARKER_BYTES as usize + 1, b' ');
        std::fs::write(root.join(super::MARKER), padded).unwrap();
        assert!(super::namespaces(&root).is_empty());
        assert_eq!(super::tag_namespaces(&root), ["minecraft"]);
        // A FIFO in the marker's place must not block the read
        // (the open is non-blocking and the handle is not a file).
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            std::fs::remove_file(root.join(super::MARKER)).unwrap();
            let made = std::process::Command::new("mkfifo")
                .arg(root.join(super::MARKER))
                .status()
                .is_ok_and(|status| status.success());
            if made {
                assert!(super::namespaces(&root).is_empty());
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Operator-pack discovery: real namespace folders under `data/`
    /// in name order, an exact `minecraft` (winning over its
    /// capitalised twin below) left to the loaders'
    /// explicit read, a copied-in capitalised folder kept under its
    /// own name but not beside its exact-spelling twin (one
    /// canonical namespace, walked once), and names no namespace
    /// can be (space, trailing dot, Win32 device) plus plain files
    /// and linked folders selecting nothing. No `data/` is an
    /// error for the caller to
    /// report or swallow.
    #[test]
    fn datapack_discovery_validates_like_the_marker() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-datapack-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        // The portable core every shipped filesystem can hold.
        for namespace in ["salvage", "Upper", "my mod"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        // Case twins, trailing-dot and Win32 device folder names
        // need a case-sensitive filesystem that allows creating
        // them: on Windows `con`/`nul.json` cannot be created at
        // all, `salvage.` aliases `salvage`, and the plain file
        // `gem` below collides with the `Gem` folder (likewise on
        // a case-insensitive macOS volume) -- creating the full
        // fixture there panicked the test instead of testing the
        // scan. Linux/Android are the shipped case-sensitive
        // targets, so the full fixture is theirs alone.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        for namespace in [
            "Salvage",
            "GEM",
            "Gem",
            "Minecraft",
            "minecraft",
            "salvage.",
            "con",
            "nul.json",
        ] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            std::fs::write(root.join("data").join("gem"), b"not a folder").unwrap();
        }
        // A folder name that is not UTF-8 cannot be an ASCII
        // namespace; it selects nothing instead of a lossy respelling.
        // A linked folder likewise selects nothing: following it
        // would walk a directory outside the pack (or `salvage`
        // a second time under the link's name).
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let name = std::ffi::OsStr::from_bytes(b"salvage\xff");
            std::fs::create_dir_all(root.join("data").join(name)).unwrap();
            std::os::unix::fs::symlink(
                root.join("data").join("salvage"),
                root.join("data").join("gemlink"),
            )
            .unwrap();
        }
        // `GEM`/`Gem` have no exact-spelling twin: the smallest
        // spelling is the one walk, whichever the listing saw first.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        assert_eq!(
            super::datapack_namespaces(&root).unwrap(),
            ["GEM", "Upper", "salvage"]
        );
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        assert_eq!(
            super::datapack_namespaces(&root).unwrap(),
            ["Upper", "salvage"]
        );
        // Folder spelling is what the tag walk gets (`Upper`, not
        // canonical `upper`): the pin for the header's known gap,
        // whose fix is the `items.rs` caller carrying both
        // spellings, not a lowercasing here that would miss the
        // folder on a case-sensitive filesystem.
        assert!(super::tag_namespaces(&root)
            .iter()
            .any(|namespace| namespace == "Upper"));
        // A linked `data/` itself selects nothing either: scanning
        // through it would list the target root's namespaces
        // (`salvage` above) as this pack's own, so it errors for
        // the caller to report instead.
        #[cfg(unix)]
        {
            let linked = root.with_extension("linked-data");
            let _ = std::fs::remove_dir_all(&linked);
            std::fs::create_dir_all(&linked).unwrap();
            std::os::unix::fs::symlink(root.join("data"), linked.join("data")).unwrap();
            assert!(super::datapack_namespaces(&linked).is_err());
            let _ = std::fs::remove_dir_all(&linked);
        }
        let _ = std::fs::remove_dir_all(&root);
        assert!(super::datapack_namespaces(&root).is_err());
    }

    /// A symbolic link in the marker's place names a file outside
    /// the root, however valid its contents: it reads as no content
    /// namespaces instead of following the link out of the root,
    /// while the same bytes as a regular file in the root read.
    #[cfg(unix)]
    #[test]
    fn a_linked_marker_is_not_followed() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-linked-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let outside = root.with_extension("outside.json");
        std::fs::write(&outside, br#"["salvage"]"#).unwrap();
        std::os::unix::fs::symlink(&outside, root.join(super::MARKER)).unwrap();
        assert!(super::namespaces(&root).is_empty());
        assert_eq!(super::tag_namespaces(&root), ["minecraft"]);
        std::fs::remove_file(root.join(super::MARKER)).unwrap();
        std::fs::write(root.join(super::MARKER), br#"["salvage"]"#).unwrap();
        assert_eq!(super::namespaces(&root), ["salvage"]);
        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A pack holding only a capitalised `Minecraft/` folder holds
    /// its vanilla overrides there: discovery returns the folder
    /// spelling so the recipe/filter loaders can join it (their
    /// explicit `data/minecraft/...` read misses it on a
    /// case-sensitive filesystem), instead of excluding it as if
    /// the exact folder were there. It is still the vanilla
    /// folder, not a content namespace: alone it does not bring
    /// the convention slot in, but the tag walk lists the folder
    /// spelling beside `minecraft` so its tag overrides are
    /// walked too, not just its recipes/filters. (Beside an
    /// exact `minecraft/` the variant is not returned at all --
    /// the exact folder wins the grouping, pinned in
    /// `datapack_discovery_validates_like_the_marker`.)
    #[test]
    fn a_lone_capitalised_vanilla_folder_is_discovered() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-vanilla-variant-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data").join("Minecraft")).unwrap();
        assert_eq!(
            super::datapack_namespaces(&root).unwrap(),
            ["Minecraft"]
        );
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "Minecraft"]
        );
        std::fs::create_dir_all(root.join("data").join("salvage")).unwrap();
        assert_eq!(
            super::datapack_namespaces(&root).unwrap(),
            ["Minecraft", "salvage"]
        );
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "Minecraft", "c", "salvage"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A marker listing `salvage` beside only a capitalised
    /// `Salvage/` folder: the tag walk lists both spellings, the
    /// canonical slot (the prepared data a built root holds) and
    /// the folder spelling (the only join that reaches the real
    /// directory on a case-sensitive filesystem). The canonical
    /// alone -- the previous rule -- joined `data/salvage/...`
    /// and never walked the folder, so the pack's item tags
    /// answered empty to the canonicalising consumers
    /// (`item_tag_empty`) while its recipes loaded by scan. An
    /// exact-spelling folder beside the variant wins the scan's
    /// grouping, so no variant joins then.
    #[test]
    fn a_marker_namespace_beside_a_capitalised_folder_walks_both() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-marker-variant-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data").join("Salvage")).unwrap();
        std::fs::write(root.join(super::MARKER), br#"["salvage"]"#).unwrap();
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "salvage", "Salvage"]
        );
        // Case twins need a case-sensitive filesystem (see
        // `datapack_discovery_validates_like_the_marker`).
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            std::fs::create_dir_all(root.join("data").join("salvage")).unwrap();
            assert_eq!(
                super::tag_namespaces(&root),
                ["minecraft", "c", "salvage"]
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A pack holding only a capitalised `C/` convention folder
    /// holds its convention tags there: the tag walk lists the
    /// canonical `c` (the spelling the caller seeds the vanilla
    /// convention item tags by, and a built root's prepared-file
    /// `c`) beside the folder spelling `C`, so the caller both
    /// seeds `c:` and joins the real directory -- neither spelling
    /// alone does both. A marker listing another mod, or the exact
    /// `c` itself, keeps both entries, with no second walk of
    /// either.
    #[test]
    fn a_lone_capitalised_convention_folder_is_walked() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-convention-variant-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data").join("C")).unwrap();
        assert_eq!(super::tag_namespaces(&root), ["minecraft", "c", "C"]);
        std::fs::create_dir_all(root.join("data").join("salvage")).unwrap();
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "C", "salvage"]
        );
        // A marker that does not list `c` does not displace the
        // canonical slot either: content is present, so the
        // vanilla convention seeding the slot gates still applies.
        std::fs::write(root.join(super::MARKER), br#"["gem"]"#).unwrap();
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "C", "gem", "salvage"]
        );
        std::fs::write(root.join(super::MARKER), br#"["c"]"#).unwrap();
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "C", "salvage"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The variant lookup is precomputed by canonical namespace
    /// (it once rescanned every discovered folder for every
    /// marker namespace): among hundreds of marker namespaces
    /// the one capitalised folder still joins beside its
    /// canonical slot, in marker order, and nothing else moves.
    /// The same fixture pins the name-first scan: an invalid
    /// name and a plain file under `data/` select nothing, so
    /// discovery returns the one real namespace folder alone.
    #[test]
    fn variant_lookup_holds_among_many_namespaces() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-many-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data").join("my mod")).unwrap();
        std::fs::create_dir_all(root.join("data").join("Gem")).unwrap();
        std::fs::write(root.join("data").join("plainfile"), b"not a folder").unwrap();
        let mut marker: Vec<String> =
            (0..200).map(|index| format!("mod{index:03}")).collect();
        marker.push("gem".to_owned());
        let listed = marker
            .iter()
            .map(|namespace| format!("\"{namespace}\""))
            .collect::<Vec<_>>()
            .join(",");
        std::fs::write(root.join(super::MARKER), format!("[{listed}]")).unwrap();
        assert_eq!(super::datapack_namespaces(&root).unwrap(), ["Gem"]);
        let mut expected = vec!["minecraft".to_owned(), "c".to_owned()];
        expected.extend(marker.iter().cloned());
        expected.push("Gem".to_owned());
        assert_eq!(super::tag_namespaces(&root), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A candidate folder deleted between the `data/` listing and
    /// its stat (an operator swapping pack folders under a
    /// `/reload`) selects nothing instead of failing the whole
    /// scan and dropping every namespace beside it -- the same
    /// outcome as a candidate replaced by a plain file or a link
    /// in that window. Any other metadata failure still errors
    /// for the caller to report, and a real folder still selects.
    #[test]
    fn a_vanished_candidate_selects_nothing() {
        use std::io::ErrorKind;
        assert!(
            !super::candidate_selects(Err(ErrorKind::NotFound.into())).unwrap()
        );
        assert_eq!(
            super::candidate_selects(Err(ErrorKind::PermissionDenied.into()))
                .unwrap_err()
                .kind(),
            ErrorKind::PermissionDenied
        );
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-candidate-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("folder")).unwrap();
        std::fs::write(root.join("file"), b"not a folder").unwrap();
        assert!(super::candidate_selects(std::fs::symlink_metadata(
            root.join("folder")
        ))
        .unwrap());
        assert!(!super::candidate_selects(std::fs::symlink_metadata(
            root.join("file")
        ))
        .unwrap());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("folder"), root.join("link"))
                .unwrap();
            assert!(!super::candidate_selects(std::fs::symlink_metadata(
                root.join("link")
            ))
            .unwrap());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The tag walk lists each canonical namespace once without
    /// an owned seen-set or a lowercased copy of every discovered
    /// folder: the marker decode and the folder scan already
    /// deduplicate their own lists, so only the canonical slots
    /// (`minecraft`, `c`, a marker namespace) can collide with a
    /// discovered folder. Pinned in both shapes -- an operator
    /// pack with no marker (its `Minecraft`/`C` variants found
    /// without the variant map, every other folder under its own
    /// spelling, in scan order) and a marker beside capitalised
    /// folders (each canonical slot beside its folder spelling,
    /// no folder walked a second time under either spelling).
    #[test]
    fn tag_walk_lists_each_canonical_namespace_once() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-once-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for namespace in ["Minecraft", "C", "Salvage", "Upper", "gem"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "Minecraft", "c", "C", "Salvage", "Upper", "gem"]
        );
        for namespace in ["Upper", "gem"] {
            std::fs::remove_dir_all(root.join("data").join(namespace)).unwrap();
        }
        for namespace in ["Gem", "other"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        std::fs::write(root.join(super::MARKER), br#"["salvage", "gem"]"#).unwrap();
        assert_eq!(
            super::tag_namespaces(&root),
            [
                "minecraft", "Minecraft", "c", "C", "salvage", "Salvage", "gem",
                "Gem", "other"
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The scan judges a name with no uppercase letter borrowed,
    /// as its own canonical form, instead of allocating its
    /// lowercase copy first: names no namespace can be select
    /// nothing exactly as before, a plain file with a valid
    /// lowercase name still selects nothing, the exact-spelling
    /// folder still wins over its capitalised twin whichever the
    /// listing saw first, and a lone capitalised folder is still
    /// kept under its own spelling. The marker decode's escaped
    /// repeats likewise still collapse to the first occurrence.
    #[test]
    fn borrowed_canonical_scan_selects_the_same_folders() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-borrowed-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for namespace in ["salvage", "Upper", "my mod"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        std::fs::write(root.join("data").join("gem"), b"not a folder").unwrap();
        // Case twins, trailing-dot and Win32 device folder names
        // need a case-sensitive filesystem that allows creating
        // them (see `datapack_discovery_validates_like_the_marker`).
        #[cfg(any(target_os = "linux", target_os = "android"))]
        for namespace in ["Salvage", "salvage.", "con", "nul.json"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        assert_eq!(
            super::datapack_namespaces(&root).unwrap(),
            ["Upper", "salvage"]
        );
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "Upper", "salvage"]
        );
        assert_eq!(
            super::decode_namespaces(
                br#"["\u0073alvage", "\u0073alvage", "salvage", "\u0067em", "\u0067em"]"#
            ),
            ["salvage", "gem"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An escaped spelling repeated verbatim decodes once: the
    /// repeat is dropped on its raw text, borrowed, instead of
    /// allocating a decoded string per repeat for the
    /// deduplication to discard -- the escaped twin of the plain
    /// repeat above. A different escaped spelling of the same
    /// namespace still collapses onto the first occurrence, an
    /// escaped spelling that does not decode (a lone surrogate)
    /// drops on every repeat, and the plain spelling beside them
    /// is unaffected in either order.
    #[test]
    fn escaped_repeats_collapse_on_their_raw_spelling() {
        assert_eq!(
            super::decode_namespaces(
                br#"["\u0073alvage", "\u0073alvage", "s\u0061lvage",
                     "salvage", "\ud800", "\ud800", "\u0067em",
                     "\u0067em", "gem"]"#
            ),
            ["salvage", "gem"]
        );
        assert_eq!(
            super::decode_namespaces(
                br#"["gem", "\u0067em", "\u0067em", "salvage",
                     "\u0073alvage", "\u0073alvage"]"#
            ),
            ["gem", "salvage"]
        );
        // Validation judges the raw spelling first (a valid raw
        // spelling holds no backslash, so it is plain): an
        // escaped spelling is still decoded and judged on its
        // decoded form, so an escaped `minecraft` and an escaped
        // uppercase name drop beside the plain namespace that
        // survives, exactly as when the backslash scan ran first.
        assert_eq!(
            super::decode_namespaces(
                br#"["\u006dinecraft", "\u0055pper", "Upper", "salvage"]"#
            ),
            ["salvage"]
        );
    }

    /// The empty-set guards in the marker decode and the
    /// uppercase-byte test in the variant map skip work, not
    /// entries: an escaped spelling first (the plain set still
    /// empty) and a plain spelling first (the escaped set still
    /// empty) both survive once, their twins in the other
    /// spelling still collapse, and beside a marker the one
    /// capitalised folder among many lowercase ones still joins
    /// beside its canonical slot while every lowercase folder
    /// is listed once, in scan order, with no variant invented
    /// for it.
    #[test]
    fn skipped_lookups_and_lowercases_select_the_same_namespaces() {
        assert_eq!(
            super::decode_namespaces(
                br#"["\u0073alvage", "salvage", "\u0067em", "gem"]"#
            ),
            ["salvage", "gem"]
        );
        assert_eq!(
            super::decode_namespaces(
                br#"["salvage", "\u0073alvage", "gem", "\u0067em"]"#
            ),
            ["salvage", "gem"]
        );
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-skipped-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for namespace in ["alpha", "beta", "Gem", "omega", "zeta"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        std::fs::write(root.join(super::MARKER), br#"["gem"]"#).unwrap();
        assert_eq!(
            super::tag_namespaces(&root),
            [
                "minecraft", "c", "gem", "Gem", "alpha", "beta", "omega",
                "zeta"
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The scan groups selected spellings by canonical name
    /// with a sort, at any folder count: a pack holding
    /// hundreds of namespaces still keeps one spelling per
    /// canonical namespace -- the exact spelling over its
    /// capitalised twins, the smallest variant where no exact
    /// folder exists, a lone capitalised folder under its own
    /// name -- and an exact `minecraft/` is still left to the
    /// loaders' explicit read.
    #[test]
    fn grouping_many_folders_keeps_the_same_spellings() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-grouping-many-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        // Hundreds of distinct namespaces, plus the portable
        // exact spellings.
        for index in 0..200 {
            std::fs::create_dir_all(
                root.join("data").join(format!("mod{index:03}")),
            )
            .unwrap();
        }
        for namespace in ["salvage", "zebra", "banana", "minecraft"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        // Case twins need a case-sensitive filesystem (see
        // `datapack_discovery_validates_like_the_marker`).
        #[cfg(any(target_os = "linux", target_os = "android"))]
        for namespace in [
            "Salvage", "Zebra", "GEM", "Gem", "Yak", "Minecraft", "Banana",
            "BANANA", "ORANGE", "Orange", "oRange",
        ] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        let mut expected: Vec<String> =
            (0..200).map(|index| format!("mod{index:03}")).collect();
        expected.push("salvage".to_owned());
        expected.push("zebra".to_owned());
        // The exact spelling wins over both capitalised twins;
        // with no exact folder, the smallest variant (`ORANGE`,
        // ahead of `Orange` and `oRange` by its own bytes) wins.
        expected.push("banana".to_owned());
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            expected.push("GEM".to_owned());
            expected.push("Yak".to_owned());
            expected.push("ORANGE".to_owned());
        }
        expected.sort();
        assert_eq!(super::datapack_namespaces(&root).unwrap(), expected);
        // The same scan again: the grouping sort does not let
        // listing order move a kept spelling.
        assert_eq!(super::datapack_namespaces(&root).unwrap(), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A handful of marker namespaces beside many capitalised
    /// folders: each canonical slot's variant is found by
    /// scanning the discovered folders, not by lowercasing and
    /// hashing every capitalised folder into a variant map (nor
    /// lowercasing each one again to check it against the
    /// marker) to answer those few queries. The walk is the
    /// same as past the handful, where the map is built: every
    /// canonical slot beside its folder spelling, no claimed
    /// folder walked a second time, and every unclaimed folder
    /// once, in scan order.
    #[test]
    fn few_marker_namespaces_scan_for_variants_among_many_folders() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-few-marker-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for namespace in ["Minecraft", "C", "Gem", "Salvage"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        for index in 0..40 {
            std::fs::create_dir_all(
                root.join("data").join(format!("Pack{index:02}")),
            )
            .unwrap();
        }
        let packs: Vec<String> =
            (0..40).map(|index| format!("Pack{index:02}")).collect();
        std::fs::write(root.join(super::MARKER), br#"["gem", "salvage"]"#).unwrap();
        let mut expected = vec![
            "minecraft".to_owned(),
            "Minecraft".to_owned(),
            "c".to_owned(),
            "C".to_owned(),
            "gem".to_owned(),
            "Gem".to_owned(),
            "salvage".to_owned(),
            "Salvage".to_owned(),
        ];
        expected.extend(packs.iter().cloned());
        assert_eq!(super::tag_namespaces(&root), expected);
        // Past the handful the variant map answers instead, over
        // the same folders: the claimed variants join beside
        // their slots exactly as the scan found them, and the
        // unclaimed folders still follow once, in scan order.
        std::fs::write(
            root.join(super::MARKER),
            br#"["gem", "salvage", "mod0", "mod1", "mod2", "mod3",
                 "mod4", "mod5", "mod6"]"#,
        )
        .unwrap();
        let mut expected = vec![
            "minecraft".to_owned(),
            "Minecraft".to_owned(),
            "c".to_owned(),
            "C".to_owned(),
            "gem".to_owned(),
            "Gem".to_owned(),
            "salvage".to_owned(),
            "Salvage".to_owned(),
        ];
        expected.extend((0..7).map(|index| format!("mod{index}")));
        expected.extend(packs);
        assert_eq!(super::tag_namespaces(&root), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The scan judges each folder name borrowed first, as its
    /// own canonical form -- a valid namespace's charset is
    /// lowercase-only, so validation alone proves no uppercase
    /// letter is present and the separate uppercase scan only
    /// runs for a name validation refuses, to tell a
    /// capitalised folder from an invalid lowercase one. Every
    /// branch selects what the scan-first order did: a valid
    /// lowercase folder, a capitalised one whether its
    /// uppercase letter leads (`Beta`) or trails (`gammA`,
    /// judged on its lowercased form, kept under its own
    /// spelling), and no invalid name in either case.
    #[test]
    fn validation_first_scan_selects_the_same_folders() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-validation-first-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for namespace in ["alpha", "Beta", "gammA", "my mod", "My Mod"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        // Win32 device and trailing-dot folder names need a
        // case-sensitive filesystem that allows creating them
        // (see `datapack_discovery_validates_like_the_marker`):
        // capitalised, they reach the lowercasing branch and
        // are refused on their canonical form, not waved
        // through for holding an uppercase letter.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        for namespace in ["CON", "Epsilon.", "Zeta"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        assert_eq!(
            super::datapack_namespaces(&root).unwrap(),
            ["Beta", "Zeta", "alpha", "gammA"]
        );
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        assert_eq!(
            super::datapack_namespaces(&root).unwrap(),
            ["Beta", "alpha", "gammA"]
        );
        #[cfg(any(target_os = "linux", target_os = "android"))]
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "Beta", "Zeta", "alpha", "gammA"]
        );
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        assert_eq!(
            super::tag_namespaces(&root),
            ["minecraft", "c", "Beta", "alpha", "gammA"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Discovery's plain name order needs no stable sort: the
    /// grouping keeps one spelling per canonical namespace, so
    /// the names being ordered are already unique and the
    /// unstable sort lands on exactly the stable order --
    /// capitalised spellings by their own bytes, ahead of the
    /// lowercase ones -- after the canonical grouping sort
    /// alike, whichever order the listing handed the folders
    /// over in.
    #[test]
    fn plain_name_order_holds_without_a_stable_sort() {
        let root = std::env::temp_dir().join(format!(
            "velors-content-namespaces-plain-order-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for namespace in ["zebra", "Alpha", "gem", "Beta", "apple"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        assert_eq!(
            super::datapack_namespaces(&root).unwrap(),
            ["Alpha", "Beta", "apple", "gem", "zebra"]
        );
        // Among a hundred more folders, created back to front
        // so creation order cannot be what orders the result;
        // the stable sort is the oracle the unstable one must
        // match.
        for index in (0..100).rev() {
            std::fs::create_dir_all(
                root.join("data").join(format!("mod{index:03}")),
            )
            .unwrap();
        }
        for namespace in ["Yak", "omega"] {
            std::fs::create_dir_all(root.join("data").join(namespace)).unwrap();
        }
        let mut expected: Vec<String> =
            ["zebra", "Alpha", "gem", "Beta", "apple", "Yak", "omega"]
                .iter()
                .map(|namespace| namespace.to_string())
                .collect();
        expected.extend((0..100).map(|index| format!("mod{index:03}")));
        expected.sort();
        assert_eq!(super::datapack_namespaces(&root).unwrap(), expected);
        assert_eq!(super::datapack_namespaces(&root).unwrap(), expected);
        let _ = std::fs::remove_dir_all(&root);
    }
}
