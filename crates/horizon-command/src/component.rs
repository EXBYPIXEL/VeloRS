//! ComponentSerialization.CODEC and Style.Serializer.MAP_CODEC decoding of
//! SNBT text components, with the data-fixer-upper error messages
//! (ComponentArgument, StyleArgument and component-valued item data).
//!
//! Bedrock wiring: `bedrock_plain_text` below is the single owner of
//! JSON-component -> plain-text flattening for the Bedrock command
//! engine. `src/commands.rs` calls it from `/tellraw`, `/titleraw`
//! and `/title` text, scoreboard objective display names, team
//! display names (add and modify, with prefix/suffix) and bossbar
//! names, and the flattened text reaches
//! the message/title/scoreboard effects those commands emit. A Java
//! component is flattened only when `decode` accepts it; Bedrock
//! `{"rawtext":[...]}` is flattened element-wise (`text`/`translate`
//! parts, `with` arguments substituted into the template, nested
//! rawtext recursed; `score`/`selector` parts are not evaluated, as
//! before). A translatable resolves through the client core's
//! `TranslatableContents` owner (`Language.getOrDefault(key,
//! fallback)`, so a loaded translation wins over the fallback and
//! a missing key falls back to the fallback, else the key itself,
//! as the template its `with` arguments fill; a numeric `with`
//! argument is valid and fills it with its Java number text), a
//! score contents'
//! fixed `value` is its plain text, and an object contents'
//! `fallback` component (else its default fallback) is its plain
//! text, as `ObjectContents.visit` yields, and a keybind contents'
//! plain text is the client core's key-display owner
//! (`KeybindContents.getNestedComponent`: the bound key's display
//! name), not dropped.
//! The former hand-written extractor in `src/commands.rs`
//! (`json_text`) was deleted in the same change. Identifier
//! validation likewise delegates to horizon-core's `Identifier`
//! owner; the local validator copy that used to live here is
//! deleted, only the codec refusal message is rendered here.
use super::codec::{get, no_key, not_list, not_map};
use horizon_core::nbt::{Compound, Tag};
use std::fmt::Write as _;

/// A DataResult error: its message and whether it carries a partial result.
struct E {
    msg: String,
    partial: bool,
}
type R = Result<(), E>;
fn err<T>(msg: impl Into<String>) -> Result<T, E> {
    Err(E {
        msg: msg.into(),
        partial: false,
    })
}
fn partial<T>(msg: impl Into<String>) -> Result<T, E> {
    Err(E {
        msg: msg.into(),
        partial: true,
    })
}
/// The DataFixerUpper either codec. A first-branch error carrying
/// a partial result is the result on its own, so the second branch
/// is not decoded at all: decoding it anyway only built a refusal
/// (for a component list, an SNBT serialization of the whole
/// subtree) that was then discarded.
fn either(first: R, second: impl FnOnce() -> R) -> R {
    let a = match first {
        Ok(()) => return Ok(()),
        Err(e) if e.partial => return Err(e),
        Err(e) => e,
    };
    let b = match second() {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    if b.partial {
        return Err(b);
    }
    err(format!(
        "Failed to parse either. First: {}; Second: {}",
        a.msg, b.msg
    ))
}
fn is_string(t: &Tag) -> bool {
    matches!(t, Tag::String(_))
}
fn string(t: &Tag) -> R {
    if is_string(t) {
        Ok(())
    } else {
        err("Not a string")
    }
}
fn string_of(t: &Tag) -> Option<String> {
    match t {
        Tag::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}
/// Whether a string tag is exactly `text` (an ASCII discriminator:
/// a contents `type`, an event `action`, an nbt `source`, an object
/// kind), compared unit by unit against the tag's UTF-16 instead of
/// materializing it with `string_of` first. Every typed compound,
/// event and object paid that allocation (plus the lossy UTF-16 ->
/// UTF-8 conversion) just to match a known name, twice for a typed
/// component (decode, then flattening's selection). Exact units
/// match exactly when the lossy text would: a unit that is not the
/// ASCII byte — an unpaired surrogate included — equals no name.
fn units_is(units: &[u16], text: &str) -> bool {
    units.len() == text.len()
        && units
            .iter()
            .zip(text.bytes())
            .all(|(&unit, byte)| unit == u16::from(byte))
}
fn string_is(t: &Tag, text: &str) -> bool {
    match t {
        Tag::String(s) => units_is(&s.0, text),
        _ => false,
    }
}
/// `String::from_utf16_lossy(units)` appended straight into `out`:
/// flattening a string/text part used to materialize that whole
/// conversion as a temporary `String` only for `push_str` to copy
/// it again (one extra allocation and copy per text leaf, on top
/// of the output buffer the caller already owns). ASCII runs go
/// through a stack chunk, a surrogate pair decodes to its scalar,
/// and each unpaired surrogate becomes U+FFFD, exactly as the
/// lossy conversion replaces it.
fn push_lossy(out: &mut String, units: &[u16]) {
    out.reserve(units.len());
    let mut ascii = [0u8; 64];
    let mut used = 0;
    let mut i = 0;
    while i < units.len() {
        let unit = units[i];
        if unit < 0x80 {
            ascii[used] = unit as u8;
            used += 1;
            i += 1;
            if used == ascii.len() {
                out.push_str(std::str::from_utf8(&ascii).unwrap_or_default());
                used = 0;
            }
            continue;
        }
        if used > 0 {
            out.push_str(std::str::from_utf8(&ascii[..used]).unwrap_or_default());
            used = 0;
        }
        if (0xD800..0xDC00).contains(&unit)
            && let Some(&low) = units.get(i + 1)
            && (0xDC00..0xE000).contains(&low)
        {
            let scalar =
                0x1_0000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
            out.push(char::from_u32(scalar).unwrap_or(char::REPLACEMENT_CHARACTER));
            i += 2;
        } else if (0xD800..0xE000).contains(&unit) {
            out.push(char::REPLACEMENT_CHARACTER);
            i += 1;
        } else {
            out.push(char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER));
            i += 1;
        }
    }
    if used > 0 {
        out.push_str(std::str::from_utf8(&ascii[..used]).unwrap_or_default());
    }
}
/// ListCodec: element errors (newest first) with the decoded rest as
/// partial. Returns how many elements decoded (an element that failed
/// with a partial result still decoded into the list, ListCodec keeps
/// it) alongside the error, so callers never re-decode the elements
/// to recount them: re-decoding on the error path made nested `extra`
/// lists cost exponential time in their depth. Under NbtOps a list
/// codec reads any collection tag (`NbtOps.getStream` streams a
/// `CollectionTag`), so a byte/int/long array is a list of its
/// numeric elements, not a "Not a list" refusal: an `extra` written
/// `[I;123]` reports its element's refusal and the contents refusal,
/// exactly as `[123]` does. An array's numeric elements are decoded
/// through a stack temporary one at a time instead of materializing
/// a `Vec<Tag>` for the whole array first (a player-supplied
/// `[B;...]` `extra` paid that allocation, tens of bytes per
/// element, before its first element was even refused): the element
/// codec is `component`, which caches only container tags (see
/// `ValidCache`), so no element identity outlives the call for the
/// temporary's reused address to alias.
fn list(t: &Tag, element: &dyn Fn(&Tag) -> R) -> (usize, Option<E>) {
    let mut errors: Vec<String> = Vec::new();
    let mut ok = 0;
    let mut visit = |item: &Tag| match element(item) {
        Ok(()) => ok += 1,
        Err(e) => {
            if e.partial {
                ok += 1;
            }
            errors.push(e.msg);
        }
    };
    match t {
        Tag::List(items) => {
            for item in items {
                visit(item);
            }
        }
        Tag::ByteArray(values) => {
            for v in values {
                visit(&Tag::Byte(*v as i8));
            }
        }
        Tag::IntArray(values) => {
            for v in values {
                visit(&Tag::Int(*v as i32));
            }
        }
        Tag::LongArray(values) => {
            for v in values {
                visit(&Tag::Long(*v as i64));
            }
        }
        _ => {
            return (
                0,
                Some(E {
                    msg: not_list(t),
                    partial: false,
                }),
            );
        }
    }
    if errors.is_empty() {
        return (ok, None);
    }
    // A single error is already the joined message: `join` would
    // allocate and copy it again, and that message can carry an
    // SNBT serialization of a whole refused subtree.
    let msg = if errors.len() == 1 {
        errors.pop().unwrap_or_default()
    } else {
        errors.reverse();
        errors.join("; ")
    };
    (
        ok,
        Some(E {
            msg,
            partial: true,
        }),
    )
}
/// ExtraCodecs.nonEmptyList(listOf(element)). The validation error
/// carries the decoded list as its partial result (even when that
/// list is empty), so an enclosing either codec reports it alone
/// instead of combining it with the other branch's refusal.
fn non_empty_list(t: &Tag, element: &dyn Fn(&Tag) -> R) -> R {
    match list(t, element) {
        (0, None) => partial("List must have contents"),
        (_, None) => Ok(()),
        (_, Some(e)) if !e.partial => Err(e),
        // The partial result is validated too: only elements with no
        // partial result are absent from it, so a decoded count of
        // zero gains the contents refusal, any other count does not.
        // Append in place instead of `format!` copying the whole
        // refusal (which can carry a subtree serialization) again.
        (0, Some(mut e)) => {
            e.msg.push_str("; List must have contents");
            partial(e.msg)
        }
        (_, Some(e)) => Err(e),
    }
}
/// `Codec.BOOL` under NbtOps: any numeric tag decodes (its
/// `byteValue() != 0`), a non-numeric tag refuses. Validation is
/// the client core's `nbt_bool` owner (the former local numeric
/// predicate copy here is deleted); only the refusal message is
/// rendered here.
/// The boolean predicate alone, for callers that only keep the
/// yes/no: asking `bool_value(..).is_ok()` there built the refusal
/// message — an SNBT serialization of the tag — only to discard it.
fn is_bool(t: &Tag) -> bool {
    horizon_client_core::component_codec::nbt_bool(t).is_some()
}
fn bool_value(t: &Tag) -> R {
    if is_bool(t) {
        Ok(())
    } else {
        err(format!("Not a boolean: {}", super::codec::snbt(t)))
    }
}
/// Identifier.CODEC. Validation is horizon-core's `Identifier`
/// owner (the former local validator copy here is deleted); this
/// only renders the data-fixer-upper refusal message. A valid id
/// is decided on the tag's UTF-16 units through the owner's
/// borrowed `validated_utf16_parts`: materializing the lossy text
/// and building an owned `Identifier` (its boxed canonical string
/// and `Arc`) only to drop both paid those allocations for every
/// font/sprite/atlas/storage/custom/show-item/show-entity id a
/// component carries, so the text is materialized only for a
/// refusal. That refusal is always the path form: `splitOn`
/// splits only when the namespace is valid and something follows
/// the ':', otherwise the whole text is the path under
/// `minecraft` (the owner's `parse` likewise refuses only as a
/// path error), so a namespace-invalid spelling (`..:x`, `a/b:x`,
/// `Bad NS:x`) refuses as a bad path of `minecraft:<whole text>`,
/// never as a namespace error of the spelling as written.
fn identifier(t: &Tag) -> Result<(), String> {
    use horizon_core::identifier::Identifier;
    let Tag::String(s) = t else {
        return Err("Not a string".into());
    };
    if Identifier::validated_utf16_parts(&s.0).is_some() {
        return Ok(());
    }
    let s = s.to_string_lossy();
    let location = match s.split_once(':') {
        Some((namespace, path))
            if !path.is_empty() && Identifier::is_valid_namespace(namespace) =>
        {
            if namespace.is_empty() {
                format!("minecraft:{path}")
            } else {
                s.clone()
            }
        }
        _ => format!("minecraft:{s}"),
    };
    Err(format!(
        "Not a valid resource location: {s} Non [a-z0-9/._-] character in path of location: {location}"
    ))
}
/// TextColor.CODEC.
fn color(t: &Tag) -> R {
    let Some(s) = string_of(t) else {
        return partial("Not a string");
    };
    if let Some(hex) = s.strip_prefix('#') {
        // `Integer.parseInt(rest, 16)`: a sign and any number of
        // leading zeroes are accepted; only a magnitude past the
        // signed 32-bit range is an invalid value, while a parsed
        // value outside the RGB range is out of range instead.
        // Single owner: `horizon_core::text::parse_java_integer_radix`
        // (JDK `Integer.parseInt(rest, 16)`, BMP hex digits included).
        let parsed = horizon_core::text::parse_java_integer_radix(hex, 16).map(i64::from);
        return match parsed {
            Some(v) if (0..=0xFF_FFFF).contains(&v) => Ok(()),
            Some(_) => partial(format!("Color value out of range: {s}")),
            None => partial(format!("Invalid color value: {s}")),
        };
    }
    if horizon_client_core::text::named_color(&s).is_some() {
        Ok(())
    } else {
        partial(format!("Invalid color name: {s}"))
    }
}
/// A KeyDispatch over an action enum (`Unknown element name:`), with
/// required fields per action and the action's own payload codec.
fn action_event(t: &Tag, actions: &[(&str, &[&str])], payload: &dyn Fn(&str, &Compound) -> R) -> R {
    let Tag::Compound(map) = t else {
        return partial(not_map(t));
    };
    let Some(action) = get(map, "action") else {
        return partial(no_key("action", t));
    };
    if !is_string(action) {
        return partial("Not a string");
    }
    // The matched table entry is the name the payload codec keys
    // on; the tag's text is materialized only for the unknown-name
    // refusal that reports it.
    let Some((name, fields)) = actions.iter().find(|(a, _)| string_is(action, a)) else {
        return partial(format!(
            "Unknown element name:{}",
            string_of(action).unwrap_or_default()
        ));
    };
    // The action is decoded (and filtered) before its value codec runs.
    payload(*name, map)?;
    for f in *fields {
        if get(map, f).is_none() {
            return partial(no_key(f, t));
        }
    }
    Ok(())
}
/// `Codec.INT`: `NbtOps.getNumberValue().intValue()`, so every numeric
/// tag truncates/wraps the way Java's `Number.intValue` does.
fn int_value(t: &Tag) -> Option<i64> {
    Some(match t {
        Tag::Byte(v) => i64::from(*v),
        Tag::Short(v) => i64::from(*v),
        Tag::Int(v) => i64::from(*v),
        Tag::Long(v) => *v as i32 as i64,
        Tag::Float(v) => f32::from_bits(*v) as i32 as i64,
        Tag::Double(v) => f64::from_bits(*v) as i32 as i64,
        _ => return None,
    })
}
/// `Codec.INT` then `ExtraCodecs.POSITIVE_INT`'s range check.
fn positive_int(t: &Tag) -> R {
    let Some(n) = int_value(t) else {
        return partial("Not a number");
    };
    if n < 1 {
        return partial(format!("Value must be positive: {n}"));
    }
    Ok(())
}
/// `Codec.INT` then `ExtraCodecs.intRange(1, 99)` (`ItemStackTemplate`
/// count), with the range codec's own refusal message.
fn item_count(t: &Tag) -> R {
    let Some(n) = int_value(t) else {
        return partial("Not a number");
    };
    if !(1..=99).contains(&n) {
        return partial(format!("Value must be within range [1;99]: {n}"));
    }
    Ok(())
}
/// A hover `show_item` template's `components` patch: each key is a
/// component id (a `!`-prefixed removal carries the empty compound
/// `DataComponentPatch.CODEC` writes), and the persistent patch
/// contents are checked by horizon-items' patch owner instead of a
/// local copy. Registry membership of the ids is not checked here:
/// this codec has no registries, as with the item/entity ids above.
fn item_components(t: &Tag) -> R {
    let Tag::Compound(patch) = t else {
        return partial(not_map(t));
    };
    for (key, value) in patch {
        let raw = key.to_string_lossy();
        let (id, removed) = match raw.strip_prefix('!') {
            Some(id) => (id, true),
            None => (raw.as_str(), false),
        };
        if super::args::parse_identifier(id).is_none() {
            return partial(format!("Not a valid resource location: {id}"));
        }
        if removed && !matches!(value, Tag::Compound(_)) {
            return partial(not_map(value));
        }
    }
    horizon_items::item_data::component_values::validate_modifier_patch(patch)
        .map_err(|msg| E { msg, partial: true })
}
/// `UUIDUtil.CODEC`: its string form, or the `Codec.INT_STREAM`
/// arm — under NbtOps an int stream is any collection tag of four
/// numeric values (`NbtOps.getIntStream`: an int/byte/long array
/// or a list, each element read through `Number.intValue`), not
/// only an int array. The list form is also how the JSON spelling
/// (`"uuid":[1,2,3,4]`) reaches this codec through
/// `bedrock_plain_text`'s SNBT parse.
fn uuid_tag(t: &Tag) -> bool {
    match t {
        Tag::IntArray(values) => values.len() == 4,
        Tag::ByteArray(values) => values.len() == 4,
        Tag::LongArray(values) => values.len() == 4,
        Tag::List(values) => {
            values.len() == 4 && values.iter().all(|v| int_value(v).is_some())
        }
        Tag::String(s) => horizon_core::text::parse_java_uuid(&s.to_string_lossy()).is_some(),
        _ => false,
    }
}
/// `ExtraCodecs.UNTRUSTED_URI`: `Util.parseAndValidateUntrustedUri`, the
/// `URISyntaxException`'s message as the error.
fn untrusted_uri(t: &Tag) -> R {
    let Some(uri) = string_of(t) else {
        return partial("Not a string");
    };
    crate::uri::parse_untrusted_uri(&uri).or_else(partial)
}
/// `ClickEvent.Action.CODEC` (`filterForSerialization`) and each action's
/// value codec, before the field-presence check.
fn click_payload(action: &str, map: &Compound) -> R {
    match action {
        // `OPEN_FILE` is not allowed from a server: the action's own codec
        // is never reached.
        "open_file" => partial("Click event type not allowed: OPEN_FILE"),
        "open_url" => match get(map, "url") {
            Some(url) => untrusted_uri(url),
            None => Ok(()),
        },
        "change_page" => match get(map, "page") {
            Some(page) => positive_int(page),
            None => Ok(()),
        },
        // The remaining actions carry a plain string (or, for `custom`, an
        // identifier); a present field of the wrong type is refused by its
        // codec, not waved through to the field-presence check.
        "run_command" | "suggest_command" => match get(map, "command") {
            Some(command) if !is_string(command) => partial("Not a string"),
            _ => Ok(()),
        },
        "copy_to_clipboard" => match get(map, "value") {
            Some(value) if !is_string(value) => partial("Not a string"),
            _ => Ok(()),
        },
        "custom" => match get(map, "id") {
            Some(id) => identifier(id).map_err(|msg| E { msg, partial: true }),
            None => Ok(()),
        },
        // `show_dialog`: an inline dialog compound or a holder reference id.
        // The inline form is decoded by codec.rs's dialog owner (type
        // dispatch + CommonDialogData title + the type's own fields),
        // not waved through on being a compound; this codec has no
        // registries, so dialog-type membership is not checked, as
        // with the item/entity ids above.
        "show_dialog" => match get(map, "dialog") {
            Some(dialog @ Tag::Compound(_)) => super::codec::decode(
                "minecraft:dialog",
                dialog,
                &super::args::Registries::default(),
            )
            .map_err(|msg| E { msg, partial: true }),
            None => Ok(()),
            Some(dialog) => identifier(dialog).map_err(|msg| E { msg, partial: true }),
        },
        _ => Ok(()),
    }
}
/// Each `HoverEvent` action's value codec, before the field-presence check:
/// `show_text` holds a component, `show_item` an item template's
/// `{id, count?, components?}`, `show_entity` `{id, uuid, name?}`. Absent
/// fields stay for `action_event`'s presence check, as with click events.
fn hover_payload(action: &str, map: &Compound, cache: Option<&ValidCache>) -> R {
    match action {
        "show_text" => match get(map, "value") {
            Some(value) => component(value, cache).map_err(|e| E {
                msg: e.msg,
                partial: true,
            }),
            None => Ok(()),
        },
        "show_item" => {
            if let Some(id) = get(map, "id") {
                identifier(id).map_err(|msg| E { msg, partial: true })?;
            }
            if let Some(count) = get(map, "count") {
                item_count(count)?;
            }
            match get(map, "components") {
                Some(components) => item_components(components),
                None => Ok(()),
            }
        }
        "show_entity" => {
            if let Some(id) = get(map, "id") {
                identifier(id).map_err(|msg| E { msg, partial: true })?;
            }
            if let Some(uuid) = get(map, "uuid") {
                if !uuid_tag(uuid) {
                    return partial(format!("Invalid UUID: {}", super::codec::snbt(uuid)));
                }
            }
            match get(map, "name") {
                Some(name) => component(name, cache).map_err(|e| E {
                    msg: e.msg,
                    partial: true,
                }),
                None => Ok(()),
            }
        }
        _ => Ok(()),
    }
}
/// `ExtraCodecs.ARGB_COLOR_CODEC` (`Style.shadow_color`): a packed ARGB int
/// or a list of four normalized RGBA floats.
fn shadow_color(t: &Tag) -> R {
    // The packed branch is `Codec.INT`: any numeric tag decodes
    // through `Number.intValue` (a float truncates, a long wraps),
    // it is not refused for not already being an int tag.
    let int_codec = || -> R {
        if int_value(t).is_some() {
            Ok(())
        } else {
            err("Not a number")
        }
    };
    let list_codec = || -> R {
        // The list branch is a ListCodec, so under NbtOps a
        // byte/int/long array of four channels decodes too, each
        // element through `Number.floatValue` as a list element is.
        let len = match t {
            Tag::List(items) => items.len(),
            Tag::ByteArray(values) => values.len(),
            Tag::IntArray(values) => values.len(),
            Tag::LongArray(values) => values.len(),
            _ => return err(not_list(t)),
        };
        if len != 4 {
            return err(format!("List must have 4 elements, got {len}"));
        }
        // `Codec.FLOAT`: `Number.floatValue`, so a double just
        // past 1 that rounds to 1.0f is in range; the
        // `floatRange(0, 1)` check compares with
        // `Float.compareTo`, which also refuses `-0.0` and NaN.
        let channel = |channel: f32| -> R {
            if channel.is_sign_negative() || !(0.0..=1.0).contains(&channel) {
                err(format!(
                    "Channel out of range [0, 1]: {}",
                    horizon_core::java_number::float_to_string(channel)
                ))
            } else {
                Ok(())
            }
        };
        match t {
            Tag::List(items) => {
                for item in items {
                    channel(match item {
                        Tag::Byte(v) => f32::from(*v),
                        Tag::Short(v) => f32::from(*v),
                        Tag::Int(v) => *v as f32,
                        Tag::Long(v) => *v as f32,
                        Tag::Float(v) => f32::from_bits(*v),
                        Tag::Double(v) => f64::from_bits(*v) as f32,
                        _ => return err("Not a number"),
                    })?;
                }
            }
            Tag::ByteArray(values) => {
                for v in values {
                    channel(f32::from(*v as i8))?;
                }
            }
            Tag::IntArray(values) => {
                for v in values {
                    channel(*v as i32 as f32)?;
                }
            }
            Tag::LongArray(values) => {
                for v in values {
                    channel(*v as i64 as f32)?;
                }
            }
            _ => unreachable!("the length match above refused every other tag"),
        }
        Ok(())
    };
    either(int_codec(), list_codec).map_err(|e| E {
        msg: e.msg,
        partial: true,
    })
}
const CLICK_ACTIONS: &[(&str, &[&str])] = &[
    ("open_url", &["url"]),
    ("open_file", &["path"]),
    ("run_command", &["command"]),
    ("suggest_command", &["command"]),
    ("show_dialog", &["dialog"]),
    ("change_page", &["page"]),
    ("copy_to_clipboard", &["value"]),
    ("custom", &["id"]),
];
const HOVER_ACTIONS: &[(&str, &[&str])] = &[
    ("show_text", &["value"]),
    ("show_item", &["id"]),
    ("show_entity", &["id", "uuid"]),
];
/// Style.Serializer.MAP_CODEC (every field optional; errors keep a partial style).
fn style_fields(map: &Compound, cache: Option<&ValidCache>) -> R {
    // One pass over the compound collects the style fields: the
    // eleven `get` lookups this replaces each re-encoded its key
    // and re-searched the map, per component node, although a
    // component compound carries only a few keys and most of them
    // (text/extra/translate/...) are not style fields at all; the
    // length dispatch below refuses those on length alone. The
    // validation then runs in MAP_CODEC order over the collected
    // fields, so which refusal is reported when several fields
    // are bad is unchanged.
    let mut color_field = None;
    let mut shadow_field = None;
    // bold, italic, underlined, strikethrough, obfuscated.
    let mut flags: [Option<&Tag>; 5] = [None; 5];
    let mut click_field = None;
    let mut hover_field = None;
    let mut insertion_field = None;
    let mut font_field = None;
    for (key, value) in map {
        match key.0.len() {
            4 if units_is(&key.0, "bold") => flags[0] = Some(value),
            4 if units_is(&key.0, "font") => font_field = Some(value),
            5 if units_is(&key.0, "color") => color_field = Some(value),
            6 if units_is(&key.0, "italic") => flags[1] = Some(value),
            9 if units_is(&key.0, "insertion") => insertion_field = Some(value),
            10 if units_is(&key.0, "underlined") => flags[2] = Some(value),
            10 if units_is(&key.0, "obfuscated") => flags[4] = Some(value),
            11 if units_is(&key.0, "click_event") => click_field = Some(value),
            11 if units_is(&key.0, "hover_event") => hover_field = Some(value),
            12 if units_is(&key.0, "shadow_color") => shadow_field = Some(value),
            13 if units_is(&key.0, "strikethrough") => flags[3] = Some(value),
            _ => {}
        }
    }
    if let Some(c) = color_field {
        color(c)?;
    }
    if let Some(v) = shadow_field {
        shadow_color(v)?;
    }
    for v in flags.into_iter().flatten() {
        if let Err(e) = bool_value(v) {
            return partial(e.msg);
        }
    }
    if let Some(v) = click_field {
        action_event(v, CLICK_ACTIONS, &click_payload)?;
    }
    if let Some(v) = hover_field {
        action_event(v, HOVER_ACTIONS, &|a, m| hover_payload(a, m, cache))?;
    }
    if let Some(v) = insertion_field
        && !is_string(v)
    {
        return partial("Not a string");
    }
    if let Some(v) = font_field
        && let Err(m) = identifier(v)
    {
        return partial(m);
    }
    Ok(())
}
fn selector_string(t: &Tag) -> bool {
    let Some(s) = string_of(t) else { return false };
    let reg = super::args::Registries {
        permission: 4,
        ..Default::default()
    };
    let mut r = super::Reader::new(&s);
    super::selector::parse(&mut r, &reg, true).is_ok() && !r.can_read()
}
fn optional_component(map: &Compound, key: &str, cache: Option<&ValidCache>) -> bool {
    get(map, key).is_none_or(|v| component_ok(v, cache))
}
/// `ExtraCodecs.PLAYER_NAME`: at most 16 characters, each printable ASCII.
/// Checked on the tag's UTF-16 units directly: materializing the
/// lossy text first allocated per profile checked, and the units
/// decide identically (a unit outside printable ASCII — a
/// surrogate included — is exactly what the lossy bytes refused).
fn player_name(t: &Tag) -> bool {
    match t {
        Tag::String(s) => {
            s.0.len() <= 16 && s.0.iter().all(|unit| (33..127).contains(unit))
        }
        _ => false,
    }
}
/// `ExtraCodecs.PROPERTY_MAP`: either up to 16 unsigned properties as a
/// map of name to a list of values, or up to 16 signed property records
/// `{name, value, signature?}` with bounded field lengths.
fn profile_properties(t: &Tag) -> bool {
    match t {
        Tag::Compound(map) => {
            map.len() <= 16
                && map.values().all(|v| match v {
                    Tag::List(values) => values.iter().all(is_string),
                    _ => false,
                })
        }
        Tag::List(records) => {
            records.len() <= 16
                && records.iter().all(|r| match r {
                    Tag::Compound(p) => {
                        // The bound is a UTF-16 length, which is
                        // the tag's own unit count (the lossy text
                        // re-encodes to exactly that many units,
                        // unpaired surrogates included), so no
                        // string is materialized to measure it —
                        // a `value` may run to 32767 units.
                        let bounded = |key: &str, max: usize| {
                            get(p, key).is_some_and(|v| {
                                matches!(v, Tag::String(s) if s.0.len() <= max)
                            })
                        };
                        bounded("name", 64)
                            && bounded("value", 32767)
                            && get(p, "signature").is_none_or(|_| bounded("signature", 1024))
                    }
                    _ => false,
                })
        }
        _ => false,
    }
}
/// `ResolvableProfile.CODEC`: a player name, or its `Partial` compound
/// `{name?, id?, properties?}` — each present field decoded by its own
/// codec, not waved through on the compound's mere presence.
fn player_profile(t: &Tag) -> bool {
    match t {
        Tag::String(_) => player_name(t),
        Tag::Compound(map) => {
            get(map, "name").is_none_or(player_name)
                && get(map, "id").is_none_or(uuid_tag)
                && get(map, "properties").is_none_or(profile_properties)
        }
        _ => false,
    }
}
/// Whether a tag is numeric, without building its text: a
/// translatable `with` argument may be a plain number instead of
/// a component, and deciding that by formatting the number (and,
/// worse, by first running the component codec on it, which
/// builds the either refusal only to discard it) paid an
/// allocation and an SNBT serialization per numeric argument.
fn is_number(t: &Tag) -> bool {
    matches!(
        t,
        Tag::Byte(_)
            | Tag::Short(_)
            | Tag::Int(_)
            | Tag::Long(_)
            | Tag::Float(_)
            | Tag::Double(_)
    )
}

/// A numeric tag's Java `Number.toString` text: a translatable
/// `with` argument may be a plain number instead of a component
/// (TranslatableContents), and its plain text is that string.
fn number_text(t: &Tag) -> Option<String> {
    Some(match t {
        Tag::Byte(v) => v.to_string(),
        Tag::Short(v) => v.to_string(),
        Tag::Int(v) => v.to_string(),
        Tag::Long(v) => v.to_string(),
        Tag::Float(v) => horizon_core::java_number::float_to_string(f32::from_bits(*v)),
        Tag::Double(v) => horizon_core::java_number::double_to_string(f64::from_bits(*v)),
        _ => return None,
    })
}
/// The content codecs (PlainText, Translatable, Keybind, Score, Selector, Nbt, Object).
/// `separator_ok` is the caller's once-only validation of the shared
/// `separator` component: the selector and nbt codecs both carry that
/// field, so validating it inside each branch re-decoded the same
/// subtree twice per nesting level and made a deeply nested invalid
/// separator cost exponential time in its depth.
fn content(
    kind: &str,
    map: &Compound,
    separator_ok: &dyn Fn() -> bool,
    cache: Option<&ValidCache>,
) -> bool {
    match kind {
        "text" => get(map, "text").is_some_and(is_string),
        "translatable" => {
            get(map, "translate").is_some_and(is_string)
                && get(map, "fallback").is_none_or(is_string)
                // `with` is a list of arguments (TranslatableContents
                // codec), not any list: each argument must itself decode
                // as a component or be a plain number, as the client
                // core's book-page component owner keeps numeric
                // arguments; any other tag refuses the component. A
                // byte/int/long array is that list under NbtOps, every
                // element a numeric argument.
                && get(map, "with").is_none_or(|w| match w {
                    Tag::List(items) => items
                        .iter()
                        .all(|item| is_number(item) || component_ok(item, cache)),
                    Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_) => true,
                    _ => false,
                })
        }
        "keybind" => get(map, "keybind").is_some_and(is_string),
        "score" => match get(map, "score") {
            // ScoreContents: `value` is an optional string (the fixed
            // display value), not any tag waved through on presence.
            Some(Tag::Compound(s)) => {
                get(s, "name").is_some_and(is_string)
                    && get(s, "objective").is_some_and(is_string)
                    && get(s, "value").is_none_or(is_string)
            }
            _ => false,
        },
        "selector" => {
            get(map, "selector").is_some_and(selector_string) && separator_ok()
        }
        "nbt" => {
            let path_ok = get(map, "nbt")
                .and_then(string_of)
                .is_some_and(|p| horizon_client_core::nbt_path::NbtPath::parse(&p).is_ok());
            // `NbtContents.DataSources`: an explicit `source` selects
            // exactly that field (an unknown source, or the selected
            // field absent/invalid, refuses the component even when a
            // sibling source field is valid); without it the legacy
            // fields are tried in entity/block/storage order, so an
            // invalid earlier field does not block a valid later one.
            let decode_source = |kind: &str| match kind {
                "entity" => get(map, "entity").is_some_and(selector_string),
                "block" => get(map, "block").and_then(string_of).is_some_and(|s| {
                    let reg = super::args::Registries::default();
                    let mut r = super::Reader::new(&s);
                    super::ArgType::BlockPos.parse(&mut r, &reg).is_ok() && !r.can_read()
                }),
                "storage" => get(map, "storage").is_some_and(|s| identifier(s).is_ok()),
                _ => false,
            };
            let source = match get(map, "source") {
                Some(kind) => ["entity", "block", "storage"]
                    .iter()
                    .any(|name| string_is(kind, name) && decode_source(name)),
                None => ["entity", "block", "storage"]
                    .iter()
                    .any(|kind| decode_source(kind)),
            };
            // NbtContents: `interpret` and `plain` are optional booleans;
            // a present non-boolean refuses the component, and the two
            // are mutually exclusive (both true refuses it too, as the
            // client core's book-page component owner has it).
            let flag = |key: &str| {
                get(map, key).and_then(horizon_client_core::component_codec::nbt_bool)
            };
            let flags_ok = ["interpret", "plain"]
                .iter()
                .all(|key| get(map, key).is_none_or(is_bool))
                && !(flag("interpret") == Some(true) && flag("plain") == Some(true));
            path_ok && source && flags_ok && separator_ok()
        }
        "object" => {
            // A present `object` discriminator selects the contents
            // codec, so a non-string discriminator refuses the
            // component instead of falling through to the legacy
            // absent-discriminator atlas/player either below.
            let kind = match get(map, "object") {
                Some(discriminator) if !is_string(discriminator) => return false,
                Some(discriminator) => Some(
                    ["atlas", "player"]
                        .into_iter()
                        .find(|name| string_is(discriminator, name)),
                ),
                None => None,
            };
            let atlas = || {
                get(map, "sprite").is_some_and(|s| identifier(s).is_ok())
                    && get(map, "atlas").is_none_or(|a| identifier(a).is_ok())
            };
            // PlayerContents: `player` is a ResolvableProfile (a valid
            // player name or a typed `{name?, id?, properties?}`
            // compound) and `hat` is an optional boolean.
            let player = || {
                get(map, "player").is_some_and(player_profile)
                    && get(map, "hat").is_none_or(is_bool)
            };
            // ObjectContents: `fallback` is an optional component
            // (the plain-text stand-in), decoded by the component
            // codec like a selector's `separator`, not waved
            // through on presence.
            let contents = match kind {
                Some(Some("atlas")) => atlas(),
                Some(Some("player")) => player(),
                Some(_) => false,
                None => atlas() || player(),
            };
            contents && optional_component(map, "fallback", cache)
        }
        _ => false,
    }
}
const CONTENT_TYPES: [&str; 7] = [
    "text",
    "translatable",
    "keybind",
    "score",
    "selector",
    "nbt",
    "object",
];
/// The full codec; on success, the contents kind that validated
/// (the explicit `type`, else the first kind in either order whose
/// codec accepts), so the caller can record it beside the validity
/// instead of flattening selecting the contents all over again.
fn full(t: &Tag, cache: Option<&ValidCache>) -> Result<&'static str, E> {
    let Tag::Compound(map) = t else {
        return err(not_map(t));
    };
    let separator = std::cell::OnceCell::new();
    let separator_ok =
        || *separator.get_or_init(|| optional_component(map, "separator", cache));
    let contents = if let Some(ty) = get(map, "type") {
        if !is_string(ty) {
            return err("Not a string");
        }
        let Some(name) = CONTENT_TYPES.iter().find(|name| string_is(ty, name)) else {
            return err(format!(
                "Unknown element id: {}",
                string_of(ty).unwrap_or_default()
            ));
        };
        content(name, map, &separator_ok, cache).then_some(*name)
    } else {
        CONTENT_TYPES
            .iter()
            .copied()
            .find(|k| content(k, map, &separator_ok, cache))
    };
    let Some(kind) = contents else {
        return err("No matching codec found");
    };
    if let Some(extra) = get(map, "extra") {
        match non_empty_list(extra, &|e| component(e, cache)) {
            Ok(()) => {}
            Err(e) => return partial(e.msg),
        }
    }
    style_fields(map, cache).map(|()| kind)
}
/// Validation results by tag identity, for one `bedrock_plain_text`
/// call: the tag tree outlives the cache and a node's validity does
/// not depend on where it is reached from, so a result recorded
/// while decoding is the result flattening's contents selection
/// would recompute. A compound's entry also carries the contents
/// kind that validated, so flattening reuses that selection
/// instead of running the contents codecs a second time per node
/// (for an untagged selector/nbt/object compound that repeated
/// the selector parse, the nbt path parse and the identifier and
/// profile checks validation had just done). Without it, selection revalidated the `with`
/// argument / object `fallback` subtree at every nesting level —
/// each level validating the whole remaining chain before
/// flattening into it — so a deeply nested translatable or object
/// component cost quadratic time in its depth. Only container tags
/// (compound, list, collection array) are recorded: they are the
/// nodes whose revalidation walks a subtree, and they are nodes of
/// the parsed tree, alive and at a stable address for the whole
/// call. A leaf's validity is a shape check (a string always
/// decodes, a number never does), so recording it bought a hash
/// insert and lookup per leaf — most nodes of a typical component
/// — and, worse, the numeric elements an array list decodes
/// through a stack temporary (`list`) would have recorded that
/// reused address, aliasing whatever later occupied it. The keys
/// are tree addresses, not attacker-chosen strings, so the map
/// hashes them with the rotate-multiply pointer hasher below
/// instead of SipHash, whose per-key cost dwarfed the lookup it
/// served.
#[derive(Default)]
struct PointerHasher(u64);
impl PointerHasher {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}
impl std::hash::Hasher for PointerHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.add(u64::from(byte));
        }
    }
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }
}
type ValidCache = std::cell::RefCell<
    std::collections::HashMap<
        *const Tag,
        (bool, Option<&'static str>),
        std::hash::BuildHasherDefault<PointerHasher>,
    >,
>;
fn cacheable(t: &Tag) -> bool {
    matches!(
        t,
        Tag::Compound(_)
            | Tag::List(_)
            | Tag::ByteArray(_)
            | Tag::IntArray(_)
            | Tag::LongArray(_)
    )
}

/// Whether `t` decodes as a component, through the cache when one
/// is supplied: a recorded refusal answers here too, where
/// `component` itself must recompute it to rebuild its message.
/// The refusal message itself is discarded here, so it is not
/// built: a compound whose contents fail (an invalid `fallback`,
/// `with` argument or `separator` nested inside it) otherwise
/// SNBT-serialized its whole subtree for the either refusal at
/// every nesting level, and a deeply nested invalid chain cost
/// quadratic time and allocation in its depth for text no caller
/// ever read. Validity and the partial flag are unchanged; a
/// later message-context decode of a recorded refusal recomputes
/// it with its message, as before.
fn component_ok(t: &Tag, cache: Option<&ValidCache>) -> bool {
    if cacheable(t)
        && let Some(cache) = cache
        && let Some((ok, _)) = cache.borrow().get(&(t as *const Tag))
    {
        return *ok;
    }
    component_impl(t, cache, false).is_ok()
}

fn component(t: &Tag, cache: Option<&ValidCache>) -> R {
    component_impl(t, cache, true)
}

/// `want_msg` is false only from `component_ok`, which keeps the
/// yes/no and drops the refusal: the compound either refusal
/// below (the one message that serializes the whole subtree) is
/// then skipped and the full codec's own small refusal stands in
/// for it, with the same partial flag.
fn component_impl(t: &Tag, cache: Option<&ValidCache>, want_msg: bool) -> R {
    if cacheable(t)
        && let Some(cache) = cache
        && matches!(cache.borrow().get(&(t as *const Tag)), Some((true, _)))
    {
        return Ok(());
    }
    // The nested either's branches are decided by the tag's shape:
    // a string is the first branch, a collection tag's
    // non-empty-list result (always partial on failure) stands
    // alone, and a compound can only be the full codec. Running the either literally made
    // every compound first build the list branch's refusal, whose
    // `Not a list:` message SNBT-serializes the whole subtree, and
    // then discard it when the full codec succeeded — so a valid
    // component nested through `extra`/`with`/`fallback` cost
    // quadratic time and allocation in its depth. The compound
    // refusal text is built only when the full codec fails without
    // a partial result, the one case the either reports it in,
    // and only for a caller that keeps the message (`want_msg`);
    // every message a caller can read and every partial flag is
    // otherwise unchanged.
    let mut kind = None;
    let result = match t {
        Tag::String(_) => Ok(()),
        Tag::List(_) | Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_) => {
            non_empty_list(t, &|e| component(e, cache))
        }
        Tag::Compound(_) => match full(t, cache) {
            Ok(validated) => {
                kind = Some(validated);
                Ok(())
            }
            Err(e) if !e.partial && want_msg => err(format!(
                "Failed to parse either. First: Failed to parse either. \
                 First: Not a string; Second: {}; Second: {}",
                not_list(t),
                e.msg
            )),
            Err(e) => Err(e),
        },
        _ => either(
            either(string(t), || {
                non_empty_list(t, &|e| component(e, cache))
            }),
            || full(t, cache).map(|_| ()),
        ),
    };
    if cacheable(t)
        && let Some(cache) = cache
    {
        cache
            .borrow_mut()
            .insert(t as *const Tag, (result.is_ok(), kind));
    }
    result
}
/// `ComponentSerialization.CODEC` on failure: the error message.
pub(crate) fn decode(t: &Tag) -> Result<(), String> {
    component(t, None).map_err(|e| e.msg)
}
/// `Style.Serializer.CODEC`.
pub(crate) fn decode_style(t: &Tag) -> Result<(), String> {
    match t {
        Tag::Compound(map) => style_fields(map, None).map_err(|e| e.msg),
        _ => Err(not_map(t)),
    }
}

/// One component flattened to a fresh string (a `with` argument).
fn flattened(t: &Tag, cache: &ValidCache) -> String {
    let mut out = String::new();
    flatten_component(t, &mut out, cache);
    out
}

/// The plain-text-bearing contents selected for flattening.
enum Contents {
    Text(String),
    Translatable(String),
}

/// An object contents' plain text: its `fallback` component
/// flattened by these same rules, else the default fallback
/// (`ObjectContents.visit`), whose synthesis is the client core's
/// inline-object owner, not a local copy. Only the fields of the
/// branch that validates (the same atlas/player selection as
/// `content`) reach that owner: handing it the whole compound let
/// a sibling `player` field the atlas branch had already won over
/// — an invalid one included — select the player fallback instead
/// of the sprite's, and cloning plus JSON-converting the whole
/// compound copied the `extra`/style subtrees at every nesting
/// level, so a chain of object contents in `extra` cost quadratic
/// time and allocation in its depth. The fallback likewise writes
/// straight into the caller's buffer: returning it as a fresh
/// string for the parent to copy again made a chain of object
/// contents nested through `fallback` copy its leaf text once per
/// nesting level (depth times the leaf, for a leaf the input
/// carries once).
fn object_plain(map: &Compound, cache: &ValidCache, out: &mut String) {
    if let Some(fallback) = get(map, "fallback") {
        flatten_component(fallback, out, cache);
        return;
    }
    // An explicit discriminator already selects the branch, so the
    // atlas/player validity checks (identifier parses, the profile
    // decode) run only for the legacy absent-discriminator either,
    // not on every object contents flattening.
    let fields: &[&str] = match get(map, "object") {
        Some(kind) if string_is(kind, "atlas") => &["object", "sprite", "atlas"][..],
        Some(kind) if string_is(kind, "player") => &["object", "player", "hat"][..],
        Some(kind) if is_string(kind) => &["object", "sprite", "atlas", "player", "hat"][..],
        _ => {
            let atlas_valid = get(map, "sprite").is_some_and(|s| identifier(s).is_ok())
                && get(map, "atlas").is_none_or(|a| identifier(a).is_ok());
            if atlas_valid {
                &["sprite", "atlas"][..]
            } else if get(map, "player").is_some_and(player_profile)
                && get(map, "hat").is_none_or(is_bool)
            {
                &["player", "hat"][..]
            } else {
                &["sprite", "atlas", "player", "hat"][..]
            }
        }
    };
    let mut branch = Compound::new();
    for field in fields {
        if let Some(value) = get(map, field) {
            branch.insert((*field).into(), value.clone());
        }
    }
    let value = horizon_client_core::scoreboard::tag_to_json(&Tag::Compound(branch));
    if let Some(object) = value.as_object()
        && let Some(object) = horizon_client_core::component::inline_object(
            object,
            &mut |selector| horizon_client_core::text::Text::literal(selector),
            &mut |_| None,
        )
    {
        out.push_str(object.fallback());
    }
}

/// Flatten a validated component to its plain text: `text` contents
/// in document order, `extra` children after their parent, a
/// translatable resolved by the client core's translate owner
/// (`Language.getOrDefault(key, fallback)`) with its `with`
/// arguments substituted into that template, a score contents'
/// fixed `value`, an object contents' fallback, and a keybind
/// contents' bound-key display name (the client core's
/// `key_display` owner). Selector/nbt contents need live state
/// and contribute no plain text here.
fn flatten_component(t: &Tag, out: &mut String, cache: &ValidCache) {
    match t {
        // A numeric translatable `with` argument (or a numeric
        // rawtext `with` element reaching here) flattens to its
        // Java number text, not dropped, written straight into
        // `out` instead of through a temporary string.
        Tag::Byte(v) => {
            let _ = write!(out, "{v}");
        }
        Tag::Short(v) => {
            let _ = write!(out, "{v}");
        }
        Tag::Int(v) => {
            let _ = write!(out, "{v}");
        }
        Tag::Long(v) => {
            let _ = write!(out, "{v}");
        }
        Tag::Float(v) => {
            out.push_str(&horizon_core::java_number::float_to_string(f32::from_bits(
                *v,
            )));
        }
        Tag::Double(v) => {
            out.push_str(&horizon_core::java_number::double_to_string(
                f64::from_bits(*v),
            ));
        }
        Tag::String(s) => push_lossy(out, &s.0),
        Tag::List(items) => {
            for item in items {
                flatten_component(item, out, cache);
            }
        }
        Tag::Compound(map) => {
            // An explicit `type` selects the contents codec, so a
            // sibling field of another contents kind (ignored by
            // that codec, as vanilla ignores it) must not leak
            // into the text; without `type`, the contents codecs
            // are tried in their either order (`CONTENT_TYPES`:
            // text, translatable, keybind, score, selector, nbt,
            // object).
            // Validation already selected this node's contents
            // kind (the explicit `type`, else the first codec that
            // validates in either order) and recorded it in the
            // cache: reuse it instead of running the contents
            // codecs again here — an untagged selector/nbt/object
            // compound otherwise repeated its selector parse, nbt
            // path parse and identifier/profile checks on every
            // flattening, having just paid them to validate. A
            // recorded selector/nbt kind selects no plain-text
            // branch below, exactly as the explicit/untagged
            // selection did; only a node with no recorded valid
            // kind (never validated through this cache) falls
            // through to that selection unchanged.
            let cached_kind = match cache.borrow().get(&(t as *const Tag)) {
                Some((true, Some(kind))) => Some(*kind),
                _ => None,
            };
            // Selector/nbt contents need live state and contribute
            // no plain text here; a keybind's plain text is its
            // bound key's display name. Without a `type`, the
            // contents are whichever codec first *validates* in
            // either order (text, translatable, keybind, score,
            // selector, nbt, object — the contents `Type` order,
            // not the legacy serializer's score/selector-before-
            // keybind order) — field presence alone does not
            // select: a sibling `score`/`translate` field whose
            // own codec refuses (no name/objective, a non-component
            // `with` argument) beside a valid keybind must not
            // leak, and a valid score with no fixed `value` still
            // wins over a sibling object field.
            // Only the winning branch's field is materialized
            // below: cloning every sibling `text`/`translate`/
            // score value and resolving the keybind display name
            // for every compound paid those allocations even when
            // an explicit `type` (or an earlier either branch) had
            // already decided the contents.
            let selected_kind: Option<&str> = cached_kind.or_else(|| match get(map, "type") {
                // An explicit `type` (selector/nbt/unknown included)
                // decides alone: only a plain-text-bearing name
                // selects a branch, the rest select none and never
                // fall through to the untagged either below.
                Some(kind) => ["text", "translatable", "score", "keybind", "object"]
                    .into_iter()
                    .find(|name| string_is(kind, name)),
                None => {
                    let separator = std::cell::OnceCell::new();
                    let separator_ok =
                        || *separator
                            .get_or_init(|| optional_component(map, "separator", Some(cache)));
                    if content("text", map, &separator_ok, Some(cache)) {
                        Some("text")
                    } else if content("translatable", map, &separator_ok, Some(cache)) {
                        Some("translatable")
                    } else if content("keybind", map, &separator_ok, Some(cache)) {
                        Some("keybind")
                    } else if content("score", map, &separator_ok, Some(cache)) {
                        Some("score")
                    } else if content("selector", map, &separator_ok, Some(cache))
                        || content("nbt", map, &separator_ok, Some(cache))
                    {
                        None
                    } else if content("object", map, &separator_ok, Some(cache)) {
                        Some("object")
                    } else {
                        None
                    }
                }
            });
            let selected = match selected_kind {
                // Written straight into `out` (before `extra`
                // below, as the returned text was), like the
                // object branch: the lossy conversion is not
                // materialized only to be copied again.
                Some("text") => {
                    if let Some(Tag::String(s)) = get(map, "text") {
                        push_lossy(out, &s.0);
                    }
                    None
                }
                Some("translatable") => get(map, "translate")
                    .and_then(string_of)
                    .map(Contents::Translatable),
                Some("score") => {
                    if let Some(Tag::Compound(score)) = get(map, "score")
                        && let Some(Tag::String(s)) = get(score, "value")
                    {
                        push_lossy(out, &s.0);
                    }
                    None
                }
                Some("keybind") => get(map, "keybind")
                    .and_then(string_of)
                    .map(|key| horizon_client_core::key_display::display_name(&key).plain())
                    .map(Contents::Text),
                // Written straight into `out` (before `extra`
                // below, as the returned text was), so a fallback
                // chain copies its leaf once, not once per level.
                Some("object") => {
                    object_plain(map, cache, out);
                    None
                }
                _ => None,
            };
            match selected {
                Some(Contents::Text(value)) => out.push_str(&value),
                Some(Contents::Translatable(key)) => {
                    // TranslatableContents.decompose resolves the
                    // template as Language.getOrDefault(key,
                    // fallback): the client core's translate owner
                    // does that lookup (a loaded translation wins
                    // over the fallback; a missing key uses the
                    // fallback, else the key itself), instead of
                    // this module treating the fallback as the
                    // template outright.
                    let args: Vec<_> = match get(map, "with") {
                        Some(Tag::List(items)) => items
                            .iter()
                            .map(|item| {
                                horizon_client_core::text::Text::literal(flattened(item, cache))
                            })
                            .collect(),
                        // A collection-tag `with` (see `content`):
                        // each numeric element substitutes its Java
                        // number text, as a numeric list argument does.
                        Some(Tag::ByteArray(values)) => values
                            .iter()
                            .map(|v| {
                                horizon_client_core::text::Text::literal(
                                    (*v as i8).to_string(),
                                )
                            })
                            .collect(),
                        Some(Tag::IntArray(values)) => values
                            .iter()
                            .map(|v| {
                                horizon_client_core::text::Text::literal(
                                    (*v as i32).to_string(),
                                )
                            })
                            .collect(),
                        Some(Tag::LongArray(values)) => values
                            .iter()
                            .map(|v| {
                                horizon_client_core::text::Text::literal(
                                    (*v as i64).to_string(),
                                )
                            })
                            .collect(),
                        _ => Vec::new(),
                    };
                    let text = match get(map, "fallback").and_then(string_of) {
                        Some(fallback) => horizon_client_core::text::Text::translate_with_fallback(
                            &key, &fallback, &args,
                        ),
                        None => horizon_client_core::text::Text::translate(&key, &args),
                    };
                    out.push_str(&text.plain());
                }
                None => {}
            }
            if let Some(extra) = get(map, "extra") {
                flatten_component(extra, out, cache);
            }
        }
        _ => {}
    }
}

/// One rawtext part flattened: a bare string, a `translate` part
/// with its `with` arguments substituted (Bedrock checks
/// `translate` before `text`, so a part carrying both shows the
/// translation and its `text` is ignored, whatever its type), a
/// `text` part, or a nested rawtext object recursed into.
/// `score`/`selector` parts need live world state and contribute
/// nothing (the caller's
/// documented partial). A part of any other shape (a bare number,
/// a non-string `text`/`translate`/`selector`, a malformed
/// `score`, an unknown object) is not rawtext at all: `false`, so
/// the whole input falls through to the verbatim return instead
/// of the valid parts being partially extracted and the invalid
/// one silently dropped. The text is written straight into the
/// caller's buffer (and rolled back on refusal) instead of each
/// part — and each nesting level of rawtext inside rawtext —
/// allocating its own string for the parent to copy again, which
/// made a leaf text cost one copy per level above it.
fn flatten_rawtext_part(part: &Tag, cache: &ValidCache, out: &mut String) -> bool {
    match part {
        Tag::String(s) => {
            push_lossy(out, &s.0);
            true
        }
        Tag::Compound(map) => {
            if let Some(key) = get(map, "translate") {
                let Some(key) = string_of(key) else {
                    return false;
                };
                // Resolve through the same `Language.getOrDefault`
                // owner as a Java translatable (a loaded translation
                // wins; a missing key is itself the template its
                // `with` arguments fill, `%%` still collapsing and a
                // missing argument leaving it verbatim), instead of
                // treating the rawtext key as the template outright.
                let Some(args) = rawtext_args(map, cache) else {
                    return false;
                };
                let args: Vec<_> = args
                    .into_iter()
                    .map(horizon_client_core::text::Text::literal)
                    .collect();
                out.push_str(&horizon_client_core::text::Text::translate(&key, &args).plain());
                true
            } else if let Some(text) = get(map, "text") {
                match text {
                    Tag::String(s) => {
                        push_lossy(out, &s.0);
                        true
                    }
                    _ => false,
                }
            } else if let Some(score) = get(map, "score") {
                matches!(
                    score,
                    Tag::Compound(score)
                        if get(score, "name").is_some_and(is_string)
                            && get(score, "objective").is_some_and(is_string)
                )
            } else if let Some(selector) = get(map, "selector") {
                is_string(selector)
            } else {
                flatten_rawtext(part, cache, out)
            }
        }
        _ => false,
    }
}

/// A rawtext `translate` part's `with` arguments, flattened: Bedrock
/// writes them either as a list of strings/components or as one
/// nested `{"rawtext":[...]}` object, whose elements are the
/// arguments one by one (not one concatenated argument). A `with`
/// of any other shape, or an element that is neither a string, a
/// number, valid rawtext nor a valid Java component, refuses the
/// part (`None`) instead of being dropped to an empty argument.
fn rawtext_args(part: &Compound, cache: &ValidCache) -> Option<Vec<String>> {
    match get(part, "with") {
        None => Some(Vec::new()),
        Some(Tag::List(items)) => items
            .iter()
            .map(|item| match item {
                Tag::String(s) => Some(s.to_string_lossy()),
                other => number_text(other)
                    .or_else(|| {
                        // An argument is its own string (it fills
                        // one template slot), so the nested
                        // rawtext writes into a fresh buffer here;
                        // a refusal leaves that buffer discarded.
                        let mut arg = String::new();
                        flatten_rawtext(other, cache, &mut arg).then_some(arg)
                    })
                    .or_else(|| component_ok(other, Some(cache)).then(|| flattened(other, cache))),
            })
            .collect(),
        Some(with @ Tag::Compound(map)) => match get(map, "rawtext") {
            Some(Tag::List(parts)) => parts
                .iter()
                .map(|part| {
                    let mut arg = String::new();
                    flatten_rawtext_part(part, cache, &mut arg).then_some(arg)
                })
                .collect(),
            Some(_) => None,
            None => component_ok(with, Some(cache)).then(|| vec![flattened(with, cache)]),
        },
        Some(_) => None,
    }
}

/// Bedrock rawtext (`{"rawtext":[...]}`) flattened element-wise
/// into `out`; `false` when the shape is not rawtext, or any
/// element is not a valid rawtext part, with `out` rolled back
/// to the length it had on entry so no valid prefix leaks into
/// the caller's verbatim/component fallback.
fn flatten_rawtext(t: &Tag, cache: &ValidCache, out: &mut String) -> bool {
    let Tag::Compound(map) = t else { return false };
    let Some(Tag::List(parts)) = get(map, "rawtext") else {
        return false;
    };
    let checkpoint = out.len();
    for part in parts {
        if !flatten_rawtext_part(part, cache, out) {
            out.truncate(checkpoint);
            return false;
        }
    }
    true
}

/// JSON text component (or Bedrock rawtext, or plain text) -> the
/// plain text Bedrock command effects carry. Plain non-JSON text
/// passes through verbatim (quotes it merely contains or ends with
/// are its own characters, not stripped); a quoted string
/// component is decoded by the SNBT parser so its escapes reach
/// the effect as the characters they name; a Java component
/// flattens only when `decode` accepts it, and anything
/// unparseable or invalid is returned verbatim rather than
/// partially extracted.
pub fn bedrock_plain_text(raw: &str) -> String {
    // Surrounding whitespace only frames a component for parsing;
    // it is part of the text itself, so every verbatim return
    // below hands back the original input, not the trimmed frame
    // (plain text and invalid components alike).
    let framed = raw.trim();
    if framed.starts_with('"') || framed.starts_with('\'') {
        if let Ok(Tag::String(text)) = super::snbt::parse_fully(framed) {
            return text.to_string_lossy();
        }
        // Not a decodable quoted string: verbatim, like every
        // other unparseable input below, instead of stripping
        // whichever quote characters happen to sit at its ends.
        return raw.to_string();
    }
    if !framed.starts_with('{') && !framed.starts_with('[') {
        return raw.to_string();
    }
    let Ok(tag) = super::snbt::parse_fully(framed) else {
        return raw.to_string();
    };
    // One validation cache for the whole call: decoding records
    // every node's result, so flattening's contents selection
    // reuses them instead of revalidating each nested `with` /
    // `fallback` subtree level by level.
    let cache = ValidCache::default();
    let mut out = String::new();
    if flatten_rawtext(&tag, &cache, &mut out) {
        return out;
    }
    // Only the yes/no is kept here (an invalid component returns
    // verbatim), so the refusal message is not built either.
    if !component_ok(&tag, Some(&cache)) {
        return raw.to_string();
    }
    // A refused rawtext attempt rolled `out` back to empty, so
    // the component flattening reuses the same buffer.
    flatten_component(&tag, &mut out, &cache);
    out
}

#[cfg(test)]
mod tests {
    use super::{bedrock_plain_text, decode};
    use crate::snbt::parse_fully;

    /// The reason the codec refuses `snbt`: the component codec is a nested
    /// `Codec.either`, so the innermost `Second:` is the click event's own.
    fn reason(snbt: &str) -> String {
        let message = decode(&parse_fully(snbt).unwrap()).unwrap_err();
        message.rsplit("Second: ").next().unwrap().to_owned()
    }

    /// ClickEvent.Action.CODEC (`filterForSerialization`), ExtraCodecs
    /// UNTRUSTED_URI and POSITIVE_INT refuse what vanilla refuses, with its
    /// message; the clicks a server may send still decode.
    #[test]
    fn a_click_event_payload_is_validated() {
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_file",path:"a"}}"#),
            "Click event type not allowed: OPEN_FILE"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"file:///etc/passwd"}}"#),
            "Unsupported protocol in URI: file:///etc/passwd: file:///etc/passwd"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"a.b"}}"#),
            "Missing protocol in URI: a.b: a.b"
        );
        // `new URI(uri)` refuses it before the protocol is checked.
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"http://a b"}}"#),
            "Illegal character in authority at index 8: http://a b"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"https://a.b/%zz"}}"#),
            "Malformed escape pair at index 12: https://a.b/%zz"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"http://u[v]@[::1]/"}}"#),
            "Illegal character in user info at index 8: http://u[v]@[::1]/"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"http://[::1]:9999999999/"}}"#),
            "Malformed port number at index 13: http://[::1]:9999999999/"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"http://[::1]:12a3/"}}"#),
            "Illegal character in port number at index 15: http://[::1]:12a3/"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"http://[::1%]/"}}"#),
            "scope id expected: http://[::1%]/"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"open_url",url:"http://[::1%a+b]/"}}"#),
            "Illegal character in scope id at index 13: http://[::1%a+b]/"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"change_page",page:0}}"#),
            "Value must be positive: 0"
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"change_page",page:"2"}}"#),
            "Not a number"
        );
        assert_eq!(
            decode(
                &parse_fully(r#"{text:"x",click_event:{action:"open_url",url:"HTTPS://a.b"}}"#)
                    .unwrap()
            ),
            Ok(())
        );
        // A scoped IPv6 literal, and a port at (not over) `i32::MAX`, decode.
        for url in [
            "http://[::1%eth0]/",
            "http://[::1]:2147483647/",
            "http://[::1]:/",
        ] {
            let snbt = format!(r#"{{text:"x",click_event:{{action:"open_url",url:"{url}"}}}}"#);
            assert_eq!(decode(&parse_fully(&snbt).unwrap()), Ok(()), "{url}");
        }
    }

    /// Hover payloads, string-valued click fields and `shadow_color` are
    /// decoded by their own codecs, not waved through on field presence.
    #[test]
    fn hover_click_and_shadow_payloads_are_validated() {
        for snbt in [
            // Valid payloads still decode.
            r#"{text:"x",hover_event:{action:"show_text",value:{text:"y"}}}"#,
            r#"{text:"x",hover_event:{action:"show_item",id:"minecraft:stone",count:2}}"#,
            // ItemStackTemplate count is intRange(1, 99); its patch
            // keys/removals and persistent contents decode too.
            r#"{text:"x",hover_event:{action:"show_item",id:"minecraft:stone",count:99,components:{"!minecraft:custom_name":{},"minecraft:max_stack_size":64}}}"#,
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:[I;1,2,3,4]}}"#,
            // The INT_STREAM arm also accepts a numeric list (the
            // JSON spelling) and byte/long arrays of four, each
            // element through Number.intValue.
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:[1,2,3,4]}}"#,
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:[1.9,2l,3b,4s]}}"#,
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:[B;1,2,3,4]}}"#,
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:[L;1,2,3,4]}}"#,
            r#"{text:"x",click_event:{action:"run_command",command:"/say hi"}}"#,
            r#"{text:"x",click_event:{action:"custom",id:"minecraft:thing"}}"#,
            // Inline show_dialog decodes through the dialog codec:
            // type + title (+ the type's own fields), or a holder id.
            r#"{text:"x",click_event:{action:"show_dialog",dialog:{type:"minecraft:notice",title:{text:"Hi"}}}}"#,
            r#"{text:"x",click_event:{action:"show_dialog",dialog:{type:"minecraft:confirmation",title:"Hi",yes:{label:"Y"},no:{label:"N"}}}}"#,
            r#"{text:"x",click_event:{action:"show_dialog",dialog:"minecraft:thing"}}"#,
            r#"{text:"x",shadow_color:-16777216}"#,
            r#"{text:"x",shadow_color:[1.0,0.5,0.0,1.0]}"#,
            // Codec.INT truncates/wraps any numeric tag; Codec.FLOAT
            // rounds the double channel to 1.0f before the range check.
            r#"{text:"x",shadow_color:1.9}"#,
            r#"{text:"x",shadow_color:4294967296l}"#,
            r#"{text:"x",shadow_color:[1.00000001,0.0,0.0,1.0]}"#,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        for snbt in [
            r#"{text:"x",hover_event:{action:"show_text",value:{bogus:1}}}"#,
            r#"{text:"x",hover_event:{action:"show_item",id:"Not Valid!"}}"#,
            r#"{text:"x",hover_event:{action:"show_item",id:"minecraft:stone",count:0}}"#,
            r#"{text:"x",hover_event:{action:"show_item",id:"minecraft:stone",count:100}}"#,
            r#"{text:"x",hover_event:{action:"show_item",id:"minecraft:stone",components:{"!minecraft:custom_name":1}}}"#,
            r#"{text:"x",hover_event:{action:"show_item",id:"minecraft:stone",components:{"Not Valid":1}}}"#,
            r#"{text:"x",hover_event:{action:"show_item",id:"minecraft:stone",components:{"minecraft:max_stack_size":100}}}"#,
            r#"{text:"x",hover_event:{action:"show_item",id:"minecraft:stone",components:{"minecraft:map_post_processing":{}}}}"#,
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:[I;1,2,3]}}"#,
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:[1,2,3]}}"#,
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:[1,2,3,"x"]}}"#,
            r#"{text:"x",hover_event:{action:"show_entity",id:"minecraft:pig",uuid:"nope"}}"#,
            r#"{text:"x",click_event:{action:"run_command",command:7}}"#,
            r#"{text:"x",click_event:{action:"copy_to_clipboard",value:7}}"#,
            r#"{text:"x",click_event:{action:"custom",id:"Not Valid!"}}"#,
            // An inline dialog without its type/title (or a
            // confirmation without yes/no) is refused, not waved
            // through as any compound.
            r#"{text:"x",click_event:{action:"show_dialog",dialog:{bogus:1}}}"#,
            r#"{text:"x",click_event:{action:"show_dialog",dialog:{type:"minecraft:notice"}}}"#,
            r#"{text:"x",click_event:{action:"show_dialog",dialog:{type:"minecraft:confirmation",title:"Hi"}}}"#,
            r#"{text:"x",shadow_color:"red"}"#,
            r#"{text:"x",shadow_color:[1.0,0.5,0.0]}"#,
            r#"{text:"x",shadow_color:[2.0,0.5,0.0,1.0]}"#,
            // floatRange compares with Float.compareTo: -0.0 is out.
            r#"{text:"x",shadow_color:[-0.0,0.5,0.0,1.0]}"#,
        ] {
            assert!(decode(&parse_fully(snbt).unwrap()).is_err(), "{snbt}");
        }
    }

    /// Style fields decode in `Style.Serializer.MAP_CODEC` order
    /// (color, shadow_color, flags, events, insertion, font), a
    /// non-numeric flag carries `Codec.BOOL`'s own refusal, and a
    /// hex color is `Integer.parseInt(rest, 16)`: leading zeroes
    /// never overflow it, a parsed RGB overflow is out of range,
    /// and only a magnitude past signed 32 bits is invalid.
    #[test]
    fn style_order_bool_and_hex_color_match_the_codecs() {
        for snbt in [
            r##"{text:"x",color:"#0000000000000000000001"}"##,
            r##"{text:"x",color:"#-0000000000000000000000"}"##,
            r##"{text:"x",color:"#+00000000000000000000ff"}"##,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        assert_eq!(
            reason(r##"{text:"x",color:"#00000000000000001000000"}"##),
            "Color value out of range: #00000000000000001000000"
        );
        assert_eq!(
            reason(r##"{text:"x",color:"#-000000000000000080000000"}"##),
            "Color value out of range: #-000000000000000080000000"
        );
        assert_eq!(
            reason(r##"{text:"x",color:"#000000000000000080000000"}"##),
            "Invalid color value: #000000000000000080000000"
        );
        assert_eq!(
            reason(r#"{text:"x",bold:"yes"}"#),
            "Not a boolean: \"yes\""
        );
        // Codec.BOOL under NbtOps accepts any numeric tag (the
        // client core's nbt_bool owner), not only a byte 0/1.
        for snbt in [
            r#"{text:"x",bold:2}"#,
            r#"{text:"x",italic:0.5}"#,
            r#"{text:"x",underlined:256l}"#,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        // shadow_color precedes the flags and events, so its
        // refusal is the one reported when several fields are bad.
        assert!(
            reason(r#"{text:"x",shadow_color:"red",bold:"yes"}"#)
                .starts_with("Failed to parse either.")
        );
    }

    /// A translatable's `with` arguments are components or plain
    /// numbers: valid string, compound and numeric arguments decode,
    /// any other argument refuses the whole component instead of
    /// being waved through as any list.
    #[test]
    fn translatable_with_arguments_are_components_or_numbers() {
        for snbt in [
            r#"{translate:"chat.type.text",with:["Steve",{text:"hi"}]}"#,
            r#"{translate:"chat.type.text",with:[123,1.5,2b,3l]}"#,
            r#"{translate:"chat.type.text",with:[]}"#,
            r#"{translate:"chat.type.text"}"#,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        for snbt in [
            r#"{translate:"chat.type.text",with:[{bogus:1}]}"#,
            r#"{translate:"chat.type.text",with:[[123]]}"#,
            r#"{translate:"chat.type.text",with:"Steve"}"#,
        ] {
            assert!(decode(&parse_fully(snbt).unwrap()).is_err(), "{snbt}");
        }
    }

    /// `Identifier.bySeparator` splits only when something follows the
    /// ':': a trailing ':' leaves the whole text as the path, where ':'
    /// is invalid, instead of an empty path under that namespace. A
    /// leading ':' with a path still defaults the namespace.
    #[test]
    fn identifier_trailing_colon_is_refused() {
        for snbt in [
            r#"{text:"x",font:"minecraft:default"}"#,
            r#"{text:"x",font:":default"}"#,
            r#"{text:"x",font:"default"}"#,
            // The empty spelling is `minecraft:` and a slash with
            // no ':' is a path character under that namespace.
            r#"{text:"x",font:""}"#,
            r#"{text:"x",font:"a/b"}"#,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        for snbt in [r#"{text:"x",font:"a:"}"#, r#"{text:"x",font:":"}"#] {
            assert!(decode(&parse_fully(snbt).unwrap()).is_err(), "{snbt}");
        }
        // Validation delegates to horizon-core's Identifier owner;
        // the data-fixer-upper refusal messages stay exact.
        // `splitOn` splits only for a valid namespace with a
        // nonempty path, so a namespace-invalid spelling refuses
        // as a bad path of the whole text under `minecraft`
        // (never a namespace error), while a valid split keeps
        // its own location and a trailing ':' is no split.
        assert_eq!(
            reason(r#"{text:"x",font:"Bad NS:x"}"#),
            "Not a valid resource location: Bad NS:x Non [a-z0-9/._-] character in path of location: minecraft:Bad NS:x"
        );
        assert_eq!(
            reason(r#"{text:"x",font:"..:x"}"#),
            "Not a valid resource location: ..:x Non [a-z0-9/._-] character in path of location: minecraft:..:x"
        );
        assert_eq!(
            reason(r#"{text:"x",font:"a/b:x"}"#),
            "Not a valid resource location: a/b:x Non [a-z0-9/._-] character in path of location: minecraft:a/b:x"
        );
        assert_eq!(
            reason(r#"{text:"x",font:"a:B"}"#),
            "Not a valid resource location: a:B Non [a-z0-9/._-] character in path of location: a:B"
        );
        assert_eq!(
            reason(r#"{text:"x",font:":B"}"#),
            "Not a valid resource location: :B Non [a-z0-9/._-] character in path of location: minecraft:B"
        );
        assert_eq!(
            reason(r#"{text:"x",font:"B"}"#),
            "Not a valid resource location: B Non [a-z0-9/._-] character in path of location: minecraft:B"
        );
        assert_eq!(
            reason(r#"{text:"x",font:"a:"}"#),
            "Not a valid resource location: a: Non [a-z0-9/._-] character in path of location: minecraft:a:"
        );
    }

    /// Optional typed content fields decode by their own codecs:
    /// `score.value` is a string, `nbt.interpret`/`plain` and the object
    /// player's `hat` are booleans, and `player` is a name or profile
    /// compound — none is waved through on mere presence.
    #[test]
    fn optional_content_fields_are_typed() {
        for snbt in [
            r#"{score:{name:"@a",objective:"kills",value:"3"}}"#,
            r#"{score:{name:"@a",objective:"kills"}}"#,
            r#"{nbt:"Health",entity:"@a",interpret:true,plain:false}"#,
            r#"{nbt:"Health",entity:"@a",plain:true}"#,
            // Explicit `source` selects its field; legacy fields are
            // tried in order past an invalid earlier one.
            r#"{nbt:"x",source:"storage",storage:"minecraft:x",entity:123}"#,
            r#"{nbt:"x",entity:123,storage:"minecraft:x"}"#,
            r#"{object:"player",player:"Steve",hat:true}"#,
            r#"{object:"player",player:{name:"Steve"}}"#,
            // ObjectContents' `fallback` is a component.
            r#"{object:"atlas",sprite:"minecraft:item/porkchop",fallback:"[icon]"}"#,
            r#"{object:"atlas",sprite:"minecraft:item/porkchop",fallback:{text:"icon"}}"#,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        for snbt in [
            r#"{score:{name:"@a",objective:"kills",value:3}}"#,
            r#"{nbt:"Health",entity:"@a",interpret:"yes"}"#,
            r#"{nbt:"Health",entity:"@a",plain:"no"}"#,
            // `interpret` and `plain` are mutually exclusive.
            r#"{nbt:"Health",entity:"@a",interpret:true,plain:true}"#,
            r#"{nbt:"x",source:"bogus",entity:"@a"}"#,
            r#"{nbt:"x",source:"block",entity:"@a"}"#,
            r#"{nbt:"x",source:"entity",entity:123,storage:"minecraft:x"}"#,
            r#"{object:"player",player:123}"#,
            r#"{object:"player",player:"Steve",hat:"yes"}"#,
            r#"{object:"atlas",sprite:"minecraft:item/porkchop",fallback:123}"#,
            // A present non-string `object` discriminator refuses
            // the component; it does not fall through to the
            // legacy absent-discriminator atlas/player either.
            r#"{object:123,sprite:"minecraft:item/porkchop"}"#,
            r#"{object:123,player:"Steve"}"#,
            r#"{object:"atlas",sprite:"minecraft:item/porkchop",fallback:{bogus:1}}"#,
        ] {
            assert!(decode(&parse_fully(snbt).unwrap()).is_err(), "{snbt}");
        }
    }

    /// The object player's profile is a ResolvableProfile: a bare name
    /// must satisfy PLAYER_NAME, and a Partial compound's `name`, `id`
    /// and `properties` (unsigned map or signed records) are each
    /// decoded by their own codec instead of waved through.
    #[test]
    fn object_player_profile_is_typed() {
        for snbt in [
            r#"{object:"player",player:"Steve"}"#,
            r#"{object:"player",player:{name:"Steve"}}"#,
            r#"{object:"player",player:{id:[I;1,2,3,4]}}"#,
            r#"{object:"player",player:{id:[1,2,3,4]}}"#,
            r#"{object:"player",player:{id:"123e4567-e89b-12d3-a456-426614174000"}}"#,
            r#"{object:"player",player:{name:"Steve",properties:{textures:["abc"]}}}"#,
            r#"{object:"player",player:{properties:[{name:"textures",value:"abc",signature:"sig"}]}}"#,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        for snbt in [
            r#"{object:"player",player:"ThisNameIsWayTooLong"}"#,
            r#"{object:"player",player:"has space"}"#,
            r#"{object:"player",player:{name:123}}"#,
            r#"{object:"player",player:{name:"has space"}}"#,
            r#"{object:"player",player:{id:[I;1,2,3]}}"#,
            r#"{object:"player",player:{id:"nope"}}"#,
            r#"{object:"player",player:{properties:{textures:"abc"}}}"#,
            r#"{object:"player",player:{properties:{textures:[123]}}}"#,
            r#"{object:"player",player:{properties:[{name:"textures"}]}}"#,
            r#"{object:"player",player:{properties:[{name:"textures",value:7}]}}"#,
            r#"{object:"player",player:{properties:"x"}}"#,
        ] {
            assert!(decode(&parse_fully(snbt).unwrap()).is_err(), "{snbt}");
        }
    }

    /// `extra` is a nonEmptyList of components: an element that
    /// decodes with a partial result (a bad style field) is still
    /// contents of the partial list, so its error stands alone
    /// instead of gaining a spurious "List must have contents";
    /// an element with no partial result leaves the partial list
    /// empty and does gain it.
    #[test]
    fn extra_partial_element_is_still_contents() {
        assert_eq!(
            decode(&parse_fully(r#"{text:"x",extra:[{text:"y",color:"bogus"}]}"#).unwrap())
                .unwrap_err(),
            "Invalid color name: bogus"
        );
        assert!(
            decode(&parse_fully(r#"{text:"x",extra:[123]}"#).unwrap())
                .unwrap_err()
                .ends_with("List must have contents")
        );
    }

    /// Counting the decoded elements of a partial `extra` list must
    /// not re-decode them: each nesting level used to decode its
    /// subtree twice on the error path, so a deeply nested component
    /// with one bad style field at the bottom took exponential time
    /// (a player-supplied `/tellraw` component could hang the decode).
    /// Depth 64 finishes instantly and keeps the innermost refusal.
    #[test]
    fn deeply_nested_partial_extra_decodes_in_linear_time() {
        let mut snbt = r#"{text:"x",color:"bogus"}"#.to_owned();
        for _ in 0..64 {
            snbt = format!(r#"{{text:"x",extra:[{snbt}]}}"#);
        }
        assert_eq!(
            decode(&parse_fully(&snbt).unwrap()).unwrap_err(),
            "Invalid color name: bogus"
        );
    }

    /// The selector and nbt content codecs share the `separator`
    /// field: validating it inside both branches re-decoded the
    /// same subtree twice per nesting level, so a deeply nested
    /// invalid separator (each level carrying both a valid
    /// `selector` and a valid nbt source, so both branches reach
    /// the separator check) took exponential time. Depth 64
    /// finishes instantly and still refuses the component.
    #[test]
    fn deeply_nested_invalid_separator_decodes_in_linear_time() {
        let mut snbt = r#"{bogus:1}"#.to_owned();
        for _ in 0..64 {
            snbt = format!(r#"{{selector:"@a",nbt:"x",entity:"@a",separator:{snbt}}}"#);
        }
        assert!(
            decode(&parse_fully(&snbt).unwrap())
                .unwrap_err()
                .contains("No matching codec found")
        );
        // A valid separator still satisfies the selector branch.
        assert_eq!(
            decode(
                &parse_fully(r#"{selector:"@a",nbt:"x",entity:"@a",separator:{text:", "}}"#)
                    .unwrap()
            ),
            Ok(())
        );
    }

    /// A valid compound component must not pay for the list
    /// branch's refusal: that message SNBT-serializes the whole
    /// subtree, so building (and discarding) it at every nesting
    /// level made a valid `extra` chain cost quadratic time and
    /// allocation in its depth. Depth 256 decodes instantly, and
    /// the refusal a compound with no matching contents codec
    /// reports is still the nested either's exact text.
    #[test]
    fn deeply_nested_valid_extra_decodes_without_subtree_serialization() {
        let mut snbt = r#"{text:"x"}"#.to_owned();
        for _ in 0..256 {
            snbt = format!(r#"{{text:"x",extra:[{snbt}]}}"#);
        }
        assert_eq!(decode(&parse_fully(&snbt).unwrap()), Ok(()));
        assert_eq!(
            decode(&parse_fully(r#"{bogus:1}"#).unwrap()).unwrap_err(),
            "Failed to parse either. First: Failed to parse either. \
             First: Not a string; Second: Not a list: {bogus:1}; \
             Second: No matching codec found"
        );
    }

    /// `nonEmptyList`'s validation error carries the decoded list
    /// as a partial result, empty or not, so the component either
    /// codec reports it alone: an empty component list is refused
    /// with just "List must have contents", not wrapped in the
    /// string/full branches' "Failed to parse either" refusals, and
    /// a list whose only element fails outright ends with that
    /// message instead of the full codec's not-a-map refusal.
    #[test]
    fn empty_component_list_error_carries_its_partial() {
        assert_eq!(
            decode(&parse_fully("[]").unwrap()).unwrap_err(),
            "List must have contents"
        );
        let message = decode(&parse_fully("[123]").unwrap()).unwrap_err();
        assert!(
            message.starts_with("Failed to parse either. First: Not a string;"),
            "{message}"
        );
        assert!(message.ends_with("; List must have contents"), "{message}");
    }

    /// The Bedrock production flattening: validated Java components
    /// and Bedrock rawtext flatten structurally; invalid or
    /// unparseable input is returned verbatim, plain text passes
    /// through.
    #[test]
    fn bedrock_plain_text_flattens_components_and_rawtext() {
        assert_eq!(
            bedrock_plain_text(r#"{"text":"hi ","extra":[{"text":"there"}]}"#),
            "hi there"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"rawtext":[{"text":"Hi"},{"text":"!"}]}"#),
            "Hi!"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"translate":"chat.type.text","fallback":"hello"}"#),
            "hello"
        );
        // No fallback and no loaded language: Language.getOrDefault
        // leaves the key itself as the template its arguments fill,
        // instead of showing the key with the arguments dropped.
        assert_eq!(
            bedrock_plain_text(r#"{"translate":"missing %s","with":["Steve"]}"#),
            "missing Steve"
        );
        assert_eq!(bedrock_plain_text(r#"{"text":""}"#), "");
        // `with` arguments substitute into the fallback template
        // (sequential and numbered), a score's fixed value is its
        // text, and a missing argument leaves the template verbatim.
        assert_eq!(
            bedrock_plain_text(
                r#"{"translate":"chat.type.text","fallback":"<%s> %s","with":["Steve",{"text":"hi"}]}"#
            ),
            "<Steve> hi"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"translate":"x","fallback":"%2$s then %1$s (100%%)","with":["a","b"]}"#
            ),
            "b then a (100%)"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"translate":"x","fallback":"%s %s","with":["a"]}"#),
            "%s %s"
        );
        // decomposeTemplate collapses `%%` even with no arguments
        // at all, in a Java fallback and a rawtext translate alike.
        assert_eq!(
            bedrock_plain_text(r#"{"translate":"x","fallback":"100%%"}"#),
            "100%"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"rawtext":[{"translate":"100%%"}]}"#),
            "100%"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"score":{"name":"@a","objective":"kills","value":"3"}}"#),
            "3"
        );
        // Rawtext: nested rawtext recurses and `with` (list or nested
        // rawtext object) substitutes into the translate template.
        assert_eq!(
            bedrock_plain_text(r#"{"rawtext":[{"rawtext":[{"text":"in"}]},{"text":"!"}]}"#),
            "in!"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"rawtext":[{"translate":"Hi %s","with":["Steve"]}]}"#),
            "Hi Steve"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"rawtext":[{"translate":"Hi %s","with":{"rawtext":[{"text":"Alex"}]}}]}"#
            ),
            "Hi Alex"
        );
        // A `with` rawtext object's elements are the arguments one
        // by one, not one concatenated argument: two elements fill
        // two placeholders, and a translate element substitutes its
        // own arguments before filling its placeholder.
        assert_eq!(
            bedrock_plain_text(
                r#"{"rawtext":[{"translate":"%s and %s","with":{"rawtext":[{"text":"Alex"},{"translate":"<%s>","with":["Steve"]}]}}]}"#
            ),
            "Alex and <Steve>"
        );
        // An explicit `type` selects the contents: a sibling field
        // of another contents kind is ignored by that codec and
        // must not leak into the flattened text.
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"translatable","translate":"x","fallback":"shown","text":"leaked"}"#
            ),
            "shown"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"text","text":"shown","translate":"x","fallback":"leaked"}"#
            ),
            "shown"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"score","text":"leaked","score":{"name":"@a","objective":"kills","value":"3"}}"#
            ),
            "3"
        );
        // A keybind flattens to its bound key's display name (the
        // client core's key-display owner), not dropped, and the
        // sibling text field still does not leak.
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"keybind","keybind":"key.keyboard.q","text":"leaked","extra":[{"text":"!"}]}"#
            ),
            "Q!"
        );
        // Object contents flatten to their fallback component,
        // else the default fallback; a sibling text field beside
        // an explicit object type does not leak.
        assert_eq!(
            bedrock_plain_text(
                r#"{"object":"atlas","sprite":"minecraft:item/porkchop","fallback":"[icon]"}"#
            ),
            "[icon]"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"object","object":"player","player":"Steve","fallback":{"text":"head"},"text":"leaked"}"#
            ),
            "head"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"object":"atlas","sprite":"minecraft:item/porkchop"}"#),
            "[item/porkchop]"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"object":"player","player":{"name":"Steve"}}"#),
            "[Steve head]"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"object":"player","player":{"id":[I;1,2,3,4]}}"#),
            "[unknown player head]"
        );
        // The JSON spelling of a UUID is a plain list of four ints
        // (profile id and hover show_entity alike), not the SNBT
        // int-array form: it decodes and flattens instead of the
        // whole component being refused and returned verbatim.
        assert_eq!(
            bedrock_plain_text(r#"{"object":"player","player":{"id":[1,2,3,4]}}"#),
            "[unknown player head]"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"text":"hi","hover_event":{"action":"show_entity","id":"minecraft:pig","uuid":[0,0,0,1]}}"#
            ),
            "hi"
        );
        // Without a `type`, the first contents codec that
        // validates wins: a sibling field whose own codec
        // refuses, or a valid score with no fixed value beside
        // an object field, must not leak into the text.
        assert_eq!(
            bedrock_plain_text(r#"{"score":{"value":"3"},"keybind":"key.keyboard.q"}"#),
            "Q"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"translate":"x","with":[{"bogus":1}],"keybind":"key.keyboard.q"}"#
            ),
            "Q"
        );
        // A numeric `with` argument is a valid translatable
        // argument: it substitutes its Java number text instead of
        // the whole component being refused and returned verbatim
        // (and likewise a numeric rawtext `with` element).
        assert_eq!(
            bedrock_plain_text(
                r#"{"translate":"x","fallback":"count %s of %s","with":[123,1.0]}"#
            ),
            "count 123 of 1.0"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"rawtext":[{"translate":"Hi %s","with":[42]}]}"#),
            "Hi 42"
        );
        // The contents either order is text, translatable,
        // keybind, score, selector, nbt, object: a valid keybind
        // wins over sibling score/selector fields (the legacy
        // serializer tried score/selector first), and a valid
        // score wins over a sibling selector.
        assert_eq!(
            bedrock_plain_text(r#"{"selector":"@a","keybind":"key.keyboard.q"}"#),
            "Q"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"score":{"name":"@a","objective":"kills","value":"3"},"keybind":"key.keyboard.q"}"#
            ),
            "Q"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"selector":"@a","score":{"name":"@a","objective":"kills","value":"3"}}"#
            ),
            "3"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"score":{"name":"@a","objective":"kills"},"object":"atlas","sprite":"minecraft:item/porkchop"}"#
            ),
            ""
        );
        assert_eq!(bedrock_plain_text("hello"), "hello");
        // Surrounding whitespace is the text's own, not framing to
        // strip: plain and invalid input return verbatim, while a
        // valid component inside the frame still flattens.
        assert_eq!(bedrock_plain_text("  hello  "), "  hello  ");
        assert_eq!(bedrock_plain_text("  {\"bogus\":1}  "), "  {\"bogus\":1}  ");
        assert_eq!(bedrock_plain_text("  {\"text\":\"hi\"}  "), "hi");
        assert_eq!(bedrock_plain_text(r#""quoted""#), "quoted");
        assert_eq!(bedrock_plain_text("'quoted'"), "quoted");
        // Plain text keeps the quotes it contains or ends with,
        // and a quoted string the parser refuses is verbatim,
        // not stripped of its end quotes.
        assert_eq!(bedrock_plain_text(r#"say "hi""#), r#"say "hi""#);
        assert_eq!(bedrock_plain_text(r#""hi"#), r#""hi"#);
        assert_eq!(bedrock_plain_text("'hi"), "'hi");
        // A quoted string component's escapes decode, not leak verbatim.
        assert_eq!(bedrock_plain_text(r#""hi\nthere""#), "hi\nthere");
        // Invalid component / broken JSON: verbatim, not partial.
        // A non-string `object` discriminator is invalid, so its
        // sprite does not flatten to the default object fallback.
        assert_eq!(
            bedrock_plain_text(r#"{"object":123,"sprite":"minecraft:item/porkchop"}"#),
            r#"{"object":123,"sprite":"minecraft:item/porkchop"}"#
        );
        assert_eq!(bedrock_plain_text(r#"{"bogus":1}"#), r#"{"bogus":1}"#);
        assert_eq!(bedrock_plain_text(r#"{"text":"hi""#), r#"{"text":"hi""#);
    }

    /// Without an `object` discriminator the branch that validates
    /// owns the default fallback: a valid sprite beside an invalid
    /// `player` field flattens to the sprite's fallback, not
    /// "[unknown player head]", and a valid player beside an
    /// invalid sprite still flattens to the head. A chain of
    /// object contents nested in `extra` flattens each level's
    /// fallback in order without re-copying the remaining subtree
    /// per level.
    #[test]
    fn object_plain_uses_the_validating_branch() {
        assert_eq!(
            bedrock_plain_text(r#"{"sprite":"minecraft:item/porkchop","player":123}"#),
            "[item/porkchop]"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"sprite":"Not Valid!","player":"Steve"}"#),
            "[Steve head]"
        );
        let mut json = r#"{"sprite":"minecraft:item/porkchop"}"#.to_owned();
        for _ in 0..63 {
            json = format!(r#"{{"sprite":"minecraft:item/porkchop","extra":[{json}]}}"#);
        }
        assert_eq!(bedrock_plain_text(&json), "[item/porkchop]".repeat(64));
    }

    /// An invalid rawtext part refuses the whole rawtext, like an
    /// invalid Java component: the input returns verbatim instead
    /// of the valid parts being extracted and the invalid one
    /// silently dropped. Valid `score`/`selector` parts still
    /// contribute nothing, and a Java component `with` argument
    /// still substitutes.
    #[test]
    fn invalid_rawtext_is_verbatim_not_partially_extracted() {
        for raw in [
            r#"{"rawtext":[123]}"#,
            r#"{"rawtext":[{"bogus":1},{"text":"hi"}]}"#,
            r#"{"rawtext":[{"text":123}]}"#,
            r#"{"rawtext":[{"translate":123}]}"#,
            r#"{"rawtext":[{"translate":"Hi %s","with":123}]}"#,
            r#"{"rawtext":[{"translate":"Hi %s","with":[{"bogus":1}]}]}"#,
            r#"{"rawtext":[{"translate":"Hi %s","with":{"bogus":1}}]}"#,
            r#"{"rawtext":[{"rawtext":[123]}]}"#,
            r#"{"rawtext":[{"score":{"name":"@s"}}]}"#,
            r#"{"rawtext":[{"selector":123}]}"#,
        ] {
            assert_eq!(bedrock_plain_text(raw), raw, "{raw}");
        }
        assert_eq!(bedrock_plain_text(r#"{"rawtext":[]}"#), "");
        assert_eq!(
            bedrock_plain_text(
                r#"{"rawtext":[{"score":{"name":"@s","objective":"kills"}},{"selector":"@a"},{"text":"hi"}]}"#
            ),
            "hi"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"rawtext":[{"translate":"Hi %s","with":[{"text":"Alex"}]}]}"#
            ),
            "Hi Alex"
        );
    }

    /// Bedrock checks a rawtext part's `translate` before its
    /// `text`: a part carrying both shows the translation (its
    /// `with` arguments substituted) and the `text` is ignored
    /// whatever its type, while a non-string `translate` refuses
    /// the part instead of falling back to the sibling `text`.
    #[test]
    fn rawtext_translate_overrides_text() {
        assert_eq!(
            bedrock_plain_text(
                r#"{"rawtext":[{"text":"Hello World","translate":"Hi %s","with":["Steve"]}]}"#
            ),
            "Hi Steve"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"rawtext":[{"text":123,"translate":"Hi"}]}"#),
            "Hi"
        );
        let raw = r#"{"rawtext":[{"text":"hi","translate":123}]}"#;
        assert_eq!(bedrock_plain_text(raw), raw);
    }

    /// Rawtext flattening writes into one buffer instead of each
    /// part (and each rawtext nesting level) allocating a string
    /// its parent copies again: a large leaf text under 256
    /// nested rawtext objects flattens as itself, an invalid part
    /// after a valid nested prefix still refuses the whole input
    /// verbatim (the written prefix is rolled back, not leaked),
    /// and a nested rawtext `with` argument still substitutes as
    /// one argument.
    #[test]
    fn deeply_nested_rawtext_flattens_without_recopying() {
        let leaf = "x".repeat(8192);
        let mut json = format!(r#"{{"rawtext":[{{"text":"{leaf}"}}]}}"#);
        for _ in 0..256 {
            json = format!(r#"{{"rawtext":[{json}]}}"#);
        }
        assert_eq!(bedrock_plain_text(&json), leaf);
        let invalid = format!(r#"{{"rawtext":[{json},123]}}"#);
        assert_eq!(bedrock_plain_text(&invalid), invalid);
        assert_eq!(
            bedrock_plain_text(
                r#"{"rawtext":[{"translate":"Hi %s","with":[{"rawtext":[{"text":"Al"},{"text":"ex"}]}]}]}"#
            ),
            "Hi Alex"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"rawtext":[{"translate":"Hi %s-%s","with":{"rawtext":[{"text":"Al"},{"text":"ex"}]}}]}"#
            ),
            "Hi Al-ex"
        );
    }

    /// Flattening must not revalidate the nested subtree at every
    /// level: contents selection checks the `with` argument (and an
    /// object contents' `fallback`) by decoding it, so a chain of
    /// translatables nested through `with`, or of object contents
    /// nested through `fallback`, used to validate the whole
    /// remaining chain at each level before flattening into it —
    /// quadratic time in the depth for a player-supplied
    /// `/tellraw` component. Depth 256 flattens instantly through
    /// the per-call validation cache, and an ambiguous sibling
    /// still resolves by which branch actually validates: a valid
    /// `with` wins over the keybind beside it.
    #[test]
    fn deeply_nested_with_and_fallback_flatten_without_revalidation() {
        let mut json = r#"{"text":"x"}"#.to_owned();
        for _ in 0..256 {
            json = format!(r#"{{"translate":"t","fallback":"%s","with":[{json}]}}"#);
        }
        assert_eq!(bedrock_plain_text(&json), "x");
        let mut json =
            r#"{"object":"atlas","sprite":"minecraft:item/porkchop","fallback":"[icon]"}"#
                .to_owned();
        for _ in 0..256 {
            json = format!(
                r#"{{"object":"atlas","sprite":"minecraft:item/porkchop","fallback":{json}}}"#
            );
        }
        assert_eq!(bedrock_plain_text(&json), "[icon]");
        assert_eq!(
            bedrock_plain_text(
                r#"{"translate":"t","fallback":"<%s>","with":[{"text":"hi"}],"keybind":"key.keyboard.q"}"#
            ),
            "<hi>"
        );
    }

    /// Under NbtOps a list codec streams any collection tag
    /// (`NbtOps.getStream`), so a byte/int/long array decodes
    /// wherever a list does: `shadow_color` channels, a
    /// translatable's numeric `with` arguments (which then
    /// substitute their number text), and the component list
    /// itself, whose numeric elements refuse with the contents
    /// refusal instead of "Not a list".
    #[test]
    fn collection_tags_decode_as_lists() {
        for snbt in [
            r#"{text:"x",shadow_color:[B;1,0,0,1]}"#,
            r#"{text:"x",shadow_color:[I;1,0,0,1]}"#,
            r#"{text:"x",shadow_color:[L;1,0,0,1]}"#,
            r#"{translate:"x",with:[B;1,2]}"#,
            r#"{translate:"x",with:[I;1,2]}"#,
            r#"{translate:"x",with:[L;1,2]}"#,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        assert_eq!(
            reason(r#"{text:"x",shadow_color:[I;2,0,0,1]}"#),
            "Channel out of range [0, 1]: 2.0"
        );
        assert_eq!(
            reason(r#"{text:"x",shadow_color:[I;1,0,0]}"#),
            "List must have 4 elements, got 3"
        );
        for snbt in [r#"[I;123]"#, r#"{text:"x",extra:[I;123]}"#] {
            assert!(
                decode(&parse_fully(snbt).unwrap())
                    .unwrap_err()
                    .ends_with("List must have contents"),
                "{snbt}"
            );
        }
        assert_eq!(
            bedrock_plain_text(r#"{"translate":"x","fallback":"%s %s","with":[I;1,2]}"#),
            "1 2"
        );
        assert_eq!(
            bedrock_plain_text(r#"{"translate":"x","fallback":"%s","with":[L;-3]}"#),
            "-3"
        );
    }

    /// Flattening materializes only the winning contents branch:
    /// with every sibling contents field present beside an
    /// explicit `type` (or ahead of it in the untagged either
    /// order), exactly that branch's text comes out — no sibling
    /// `text`/`translate`/`keybind`/`score`/object value leaks,
    /// selector/nbt stay empty, and an explicit object
    /// discriminator keeps its own branch's default fallback
    /// beside an invalid sibling branch field.
    #[test]
    fn flattening_selects_only_the_winning_contents_branch() {
        let siblings = r#""text":"TEXT","translate":"x","fallback":"FB","keybind":"key.keyboard.q","score":{"name":"@a","objective":"kills","value":"3"},"object":"atlas","sprite":"minecraft:item/porkchop","player":123"#;
        for (json, expected) in [
            (format!(r#"{{"type":"text",{siblings}}}"#), "TEXT"),
            (format!(r#"{{"type":"translatable",{siblings}}}"#), "FB"),
            (format!(r#"{{"type":"keybind",{siblings}}}"#), "Q"),
            (format!(r#"{{"type":"score",{siblings}}}"#), "3"),
            (
                format!(r#"{{"type":"selector","selector":"@a",{siblings}}}"#),
                "",
            ),
            (
                format!(r#"{{"type":"nbt","nbt":"Health","entity":"@a",{siblings}}}"#),
                "",
            ),
            // Untagged: text, then translatable, win the either.
            (format!(r#"{{{siblings}}}"#), "TEXT"),
        ] {
            assert_eq!(bedrock_plain_text(&json), expected, "{json}");
        }
        assert_eq!(
            bedrock_plain_text(
                r#"{"translate":"x","fallback":"FB","keybind":"key.keyboard.q","score":{"name":"@a","objective":"kills","value":"3"}}"#
            ),
            "FB"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"object","object":"atlas","sprite":"minecraft:item/porkchop","fallback":{"text":"ICON"},"text":"TEXT","keybind":"key.keyboard.q"}"#
            ),
            "ICON"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"object","object":"atlas","sprite":"minecraft:item/porkchop","player":123,"text":"TEXT"}"#
            ),
            "[item/porkchop]"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"object","object":"player","player":"Steve","sprite":"Not Valid!","text":"TEXT"}"#
            ),
            "[Steve head]"
        );
    }

    /// Discriminators (`type`, event `action`, nbt `source`, object
    /// kind) match the tag's UTF-16 units exactly, without
    /// materializing the string first: the known names still select
    /// their branch, and an unknown or non-string discriminator
    /// still refuses with the same message, the name materialized
    /// only for that refusal. An object contents' `fallback`
    /// writes straight into the output buffer, so a chain of
    /// object contents nested through `fallback` over a large leaf
    /// text flattens as the leaf itself instead of copying it once
    /// per nesting level, and its `extra` still follows it.
    #[test]
    fn discriminators_match_exactly_and_object_fallback_writes_directly() {
        assert_eq!(
            bedrock_plain_text(r#"{"type":"text","text":"hi"}"#),
            "hi"
        );
        assert_eq!(
            decode(&parse_fully(r#"{type:"bogus",text:"hi"}"#).unwrap()).unwrap_err(),
            "Failed to parse either. First: Failed to parse either. \
             First: Not a string; Second: Not a list: {text:\"hi\",type:\"bogus\"}; \
             Second: Unknown element id: bogus"
        );
        assert!(
            decode(&parse_fully(r#"{type:123,text:"hi"}"#).unwrap())
                .unwrap_err()
                .ends_with("Second: Not a string")
        );
        assert_eq!(
            reason(r#"{text:"x",click_event:{action:"bogus",url:"https://a.b"}}"#),
            "Unknown element name:bogus"
        );
        assert_eq!(
            reason(r#"{text:"x",hover_event:{action:123,value:{text:"y"}}}"#),
            "Not a string"
        );
        for snbt in [
            r#"{nbt:"x",source:"storage",storage:"minecraft:x"}"#,
            r#"{nbt:"x",source:"entity",entity:"@a"}"#,
            r#"{object:"atlas",sprite:"minecraft:item/porkchop"}"#,
            r#"{object:"player",player:"Steve"}"#,
        ] {
            assert_eq!(decode(&parse_fully(snbt).unwrap()), Ok(()), "{snbt}");
        }
        for snbt in [
            r#"{nbt:"x",source:"bogus",entity:"@a"}"#,
            r#"{nbt:"x",source:123,entity:"@a"}"#,
            r#"{object:"bogus",sprite:"minecraft:item/porkchop"}"#,
        ] {
            assert!(decode(&parse_fully(snbt).unwrap()).is_err(), "{snbt}");
        }
        let leaf = "x".repeat(8192);
        let mut json = format!(
            r#"{{"object":"atlas","sprite":"minecraft:item/porkchop","fallback":{{"text":"{leaf}"}}}}"#
        );
        for _ in 0..256 {
            json = format!(
                r#"{{"object":"atlas","sprite":"minecraft:item/porkchop","fallback":{json}}}"#
            );
        }
        assert_eq!(bedrock_plain_text(&json), leaf);
        assert_eq!(
            bedrock_plain_text(
                r#"{"object":"atlas","sprite":"minecraft:item/porkchop","fallback":{"text":"ICON"},"extra":[{"text":"!"}]}"#
            ),
            "ICON!"
        );
    }

    /// Style fields are collected in one pass over the compound
    /// instead of eleven map lookups per component node, but
    /// validation still runs in MAP_CODEC order (color,
    /// shadow_color, flags, click, hover, insertion, font), not
    /// in map order: when several fields are bad, the same
    /// refusal as before is reported. Lookalike keys of a style
    /// field's length are not style fields, and every real field
    /// still reaches its own codec.
    #[test]
    fn style_fields_single_pass_keeps_codec_error_order() {
        // Color precedes shadow_color, the flags, insertion and
        // font, wherever they sit in the compound.
        assert_eq!(
            reason(
                r#"{text:"x",font:"Bad!",insertion:123,bold:"yes",shadow_color:"red",color:"bogus"}"#
            ),
            "Invalid color name: bogus"
        );
        // The flags precede insertion and font, and run in codec
        // order among themselves: underlined before obfuscated,
        // the reverse of their map (alphabetical) order.
        assert_eq!(
            reason(r#"{text:"x",font:"Bad!",insertion:123,obfuscated:"o",underlined:"u"}"#),
            "Not a boolean: \"u\""
        );
        // Click precedes hover; insertion precedes font.
        assert_eq!(
            reason(
                r#"{text:"x",hover_event:{action:"bogus"},click_event:{action:"open_file",path:"a"}}"#
            ),
            "Click event type not allowed: OPEN_FILE"
        );
        assert_eq!(
            reason(r#"{text:"x",font:"Bad!",insertion:123}"#),
            "Not a string"
        );
        // Keys merely sharing a style field's length (or a
        // prefix of its name) are unknown fields, ignored.
        assert_eq!(
            decode(
                &parse_fully(
                    r#"{text:"x",bxyz:123,fontx:123,colorx:123,bol:123,hover_eventx:123}"#
                )
                .unwrap()
            ),
            Ok(())
        );
        // Every style field together still decodes through its
        // own codec (a swapped click/hover collection, say,
        // would refuse both actions as unknown).
        assert_eq!(
            decode(
                &parse_fully(
                    r#"{text:"x",color:"red",shadow_color:-16777216,bold:true,italic:false,underlined:true,strikethrough:false,obfuscated:true,click_event:{action:"run_command",command:"/say hi"},hover_event:{action:"show_text",value:{text:"y"}},insertion:"ins",font:"minecraft:default"}"#
                )
                .unwrap()
            ),
            Ok(())
        );
    }

    /// Direct-to-output flattening keeps the lossy text exact:
    /// ASCII runs past the stack chunk, BMP text and a surrogate
    /// pair all survive in text contents, a bare `extra` string
    /// and rawtext parts alike, and numeric `with` arguments keep
    /// their Java text. The unit-direct profile checks keep their
    /// bounds, and a non-boolean `hat`/`interpret` still refuses.
    #[test]
    fn direct_flattening_and_unit_checks_keep_their_text_and_bounds() {
        let leaf = format!("{}é😀{}", "a".repeat(70), "b".repeat(70));
        assert_eq!(
            bedrock_plain_text(&format!(r#"{{"text":"{leaf}"}}"#)),
            leaf
        );
        assert_eq!(
            bedrock_plain_text(&format!(r#"{{"text":"x","extra":["{leaf}"]}}"#)),
            format!("x{leaf}")
        );
        assert_eq!(
            bedrock_plain_text(&format!(
                r#"{{"rawtext":[{{"text":"{leaf}"}},"{leaf}"]}}"#
            )),
            format!("{leaf}{leaf}")
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"translate":"x","fallback":"%s/%s/%s","with":[42,-7,1.5]}"#
            ),
            "42/-7/1.5"
        );
        // Exactly 16 printable ASCII units decode; 17, or any
        // non-ASCII unit, refuse.
        assert_eq!(
            decode(&parse_fully(r#"{object:"player",player:"1234567890abcdef"}"#).unwrap()),
            Ok(())
        );
        for snbt in [
            r#"{object:"player",player:"1234567890abcdefg"}"#,
            r#"{object:"player",player:"é"}"#,
            r#"{object:"player",player:"Steve",hat:"yes"}"#,
            r#"{nbt:"Health",entity:"@a",interpret:"yes"}"#,
        ] {
            assert!(decode(&parse_fully(snbt).unwrap()).is_err(), "{snbt}");
        }
        // A signed property name at its 64-unit bound decodes;
        // one unit past it refuses.
        let at_bound = format!(
            r#"{{object:"player",player:{{properties:[{{name:"{}",value:"v"}}]}}}}"#,
            "n".repeat(64)
        );
        assert_eq!(decode(&parse_fully(&at_bound).unwrap()), Ok(()));
        let past_bound = format!(
            r#"{{object:"player",player:{{properties:[{{name:"{}",value:"v"}}]}}}}"#,
            "n".repeat(65)
        );
        assert!(decode(&parse_fully(&past_bound).unwrap()).is_err());
    }

    /// Only container tags enter the validation cache, and an
    /// array list decodes its numeric elements without
    /// materializing them: leaf validity (string `extra`
    /// children, a numeric separator/fallback, numeric `with`
    /// arguments) is decided by shape each time with the same
    /// result, array elements still report newest-first with
    /// the contents refusal, sibling arrays in one component do
    /// not alias each other's elements, and a valid nested list
    /// beside them still flattens in document order.
    #[test]
    fn leaves_are_uncached_and_array_lists_decode_in_place() {
        assert_eq!(
            bedrock_plain_text(r#"{"text":"a","extra":["b",{"text":"c"},["d",{"text":"e"}]]}"#),
            "abcde"
        );
        for raw in [
            r#"{"text":"x","extra":[123]}"#,
            r#"{"selector":"@a","separator":123}"#,
            r#"{"object":"atlas","sprite":"minecraft:item/porkchop","fallback":123}"#,
        ] {
            assert_eq!(bedrock_plain_text(raw), raw, "{raw}");
        }
        assert_eq!(
            bedrock_plain_text(r#"{"translate":"x","fallback":"%s %s","with":[42,"s"]}"#),
            "42 s"
        );
        // Array elements refuse exactly as the same elements
        // written as a list do, contents refusal included.
        let array = decode(&parse_fully("[I;1,2]").unwrap()).unwrap_err();
        assert_eq!(array, decode(&parse_fully("[1,2]").unwrap()).unwrap_err());
        assert!(array.ends_with("List must have contents"), "{array}");
        // Sibling arrays beside a valid sibling in one call:
        // the whole component refuses verbatim, nothing aliases.
        let raw = r#"{"text":"x","extra":[[I;1],[B;2],{"text":"y"}]}"#;
        assert_eq!(bedrock_plain_text(raw), raw);
        // A long byte array is refused element by element
        // without a materialized tag per element.
        let long = format!("{{text:\"x\",extra:[B;{}]}}", vec!["1"; 1024].join(","));
        assert!(
            decode(&parse_fully(&long).unwrap())
                .unwrap_err()
                .ends_with("List must have contents")
        );
    }

    /// A list's refusal keeps its exact text whether it carries
    /// one error (taken as-is, not copied through `join`) or
    /// several (newest first, `"; "`-joined), and the contents
    /// refusal appended to an all-refused list still follows the
    /// element errors.
    #[test]
    fn list_errors_keep_newest_first_and_contents_suffix() {
        assert_eq!(
            decode(
                &parse_fully(r#"{text:"x",extra:[{text:"a",color:"bogus1"}]}"#).unwrap()
            )
            .unwrap_err(),
            "Invalid color name: bogus1"
        );
        assert_eq!(
            decode(
                &parse_fully(
                    r#"{text:"x",extra:[{text:"a",color:"bogus1"},{text:"b",color:"bogus2"}]}"#
                )
                .unwrap()
            )
            .unwrap_err(),
            "Invalid color name: bogus2; Invalid color name: bogus1"
        );
        let message = decode(&parse_fully("[123,456]").unwrap()).unwrap_err();
        assert!(
            message.find("456").unwrap() < message.find("123").unwrap(),
            "{message}"
        );
        assert!(message.ends_with("; List must have contents"), "{message}");
    }

    /// A nested component validated only for its yes/no (an object
    /// `fallback`, a translatable `with` argument, a selector
    /// `separator`) must not build the refusal message its caller
    /// discards: that message SNBT-serializes the whole subtree, so
    /// an invalid chain nested through any of those fields cost
    /// quadratic time and allocation in its depth. Depth 256 still
    /// refuses with the contents refusal, the Bedrock flattening
    /// still returns the invalid input verbatim, and a shallow
    /// refusal a caller does read keeps its exact either text,
    /// subtree serialization included.
    #[test]
    fn deeply_nested_invalid_bool_context_skips_discarded_serialization() {
        let mut fallback = r#"{bogus:1}"#.to_owned();
        let mut with = r#"{bogus:1}"#.to_owned();
        let mut separator = r#"{bogus:1}"#.to_owned();
        for _ in 0..256 {
            fallback = format!(
                r#"{{object:"atlas",sprite:"minecraft:item/porkchop",fallback:{fallback}}}"#
            );
            with = format!(r#"{{translate:"t",with:[{with}]}}"#);
            separator = format!(r#"{{selector:"@a",separator:{separator}}}"#);
        }
        for snbt in [&fallback, &with, &separator] {
            assert!(
                decode(&parse_fully(snbt).unwrap())
                    .unwrap_err()
                    .ends_with("Second: No matching codec found"),
                "{snbt}"
            );
        }
        let mut json = r#"{"bogus":1}"#.to_owned();
        for _ in 0..256 {
            json = format!(
                r#"{{"object":"atlas","sprite":"minecraft:item/porkchop","fallback":{json}}}"#
            );
        }
        assert_eq!(bedrock_plain_text(&json), json);
        let message = decode(
            &parse_fully(
                r#"{object:"atlas",sprite:"minecraft:item/porkchop",fallback:{bogus:1}}"#,
            )
            .unwrap(),
        )
        .unwrap_err();
        assert!(
            message.starts_with(
                "Failed to parse either. First: Failed to parse either. \
                 First: Not a string; Second: Not a list: {"
            ) && message.contains("fallback:{bogus:1}")
                && message.ends_with("Second: No matching codec found"),
            "{message}"
        );
    }

    /// Flattening reuses the contents kind validation recorded
    /// instead of running the contents codecs a second time per
    /// node: a chain of untagged selector/nbt compounds (each
    /// beside a valid object sibling it wins over in either
    /// order) flattens to just the leaf through `extra`, an
    /// invalid selector beside a valid object still records the
    /// object kind, and an explicit selector/nbt type still
    /// contributes no text of its own while its `extra` shows.
    #[test]
    fn flattening_reuses_the_validated_contents_kind() {
        let mut json = r#"{"text":"x"}"#.to_owned();
        for _ in 0..128 {
            json = format!(
                r#"{{"selector":"@a","separator":{{"text":", "}},"sprite":"minecraft:item/porkchop","extra":[{json}]}}"#
            );
            json = format!(
                r#"{{"nbt":"Health","entity":"@a","sprite":"minecraft:item/porkchop","extra":[{json}]}}"#
            );
        }
        assert_eq!(bedrock_plain_text(&json), "x");
        // The selector codec refuses (a non-component separator),
        // so the object branch is the kind that validates.
        assert_eq!(
            bedrock_plain_text(
                r#"{"selector":"@a","separator":123,"sprite":"minecraft:item/porkchop"}"#
            ),
            "[item/porkchop]"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"selector","selector":"@a","text":"leaked","extra":[{"text":"!"}]}"#
            ),
            "!"
        );
        assert_eq!(
            bedrock_plain_text(
                r#"{"type":"nbt","nbt":"Health","entity":"@a","text":"leaked","extra":[{"text":"?"}]}"#
            ),
            "?"
        );
    }
}
