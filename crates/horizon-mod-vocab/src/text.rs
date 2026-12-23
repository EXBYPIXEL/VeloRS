//! Owned component trees. No language is resolved until the game displays a component.
//!
//! Copied from Horizon `horizon-mod-vocab/src/text/mod.rs` (lines 1-583)
//! with the Wire derives removed; the host-rendering impl and tests that
//! need a mod host are not part of the Bedrock shim.
use crate::Tag;

/// A component tree, retaining translation keys, styles and ordered children.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
// no wire: handwritten Wire uses the validated iterative TextForm node table.
pub struct Text {
    /// The component's contents before its children.
    pub content: TextContent,
    /// Fields not set here inherit from the enclosing component.
    pub style: TextStyle,
    /// Components appended in order.
    pub children: Vec<Text>,
    /// Unrecognised component metadata survives an engine round trip, as a compound.
    pub metadata: Tag,
}

/// What supplies the characters or inline object of a component.
#[derive(Clone, Debug, PartialEq)]
// exhaustive: closed serialized component vocabulary; new cases change the link contract
pub enum TextContent {
    /// Literal characters, without interpreting legacy formatting codes.
    Literal(String),
    /// A translation remains a key and components, not a localized string.
    Translatable {
        /// Translation identifier.
        key: String,
        /// Template used when the key is not present in the language.
        fallback: Option<String>,
        /// Ordered `%s` arguments, retaining their own styles.
        arguments: Vec<Text>,
    },
    /// A key binding's localized display name.
    Keybind(String),
    /// A selector resolved by the game's component context.
    Selector {
        /// Selector expression.
        pattern: String,
        /// Component between the selected names.
        separator: Option<Box<Text>>,
    },
    /// A scoreboard value resolved by the game's component context.
    Score {
        /// Score holder or selector.
        name: String,
        /// Scoreboard objective.
        objective: String,
    },
    /// NBT resolved by the game's component context.
    Nbt {
        /// NBT path expression.
        path: String,
        /// Whether the selected strings contain components.
        interpret: bool,
        /// Where to obtain the NBT.
        source: TextNbtSource,
        /// Component between selected values.
        separator: Option<Box<Text>>,
    },
    /// A non-character inline object.
    Object(TextObject),
}

/// The source of an NBT component, not the NBT itself.
#[derive(Clone, Debug, PartialEq, Eq)]
// exhaustive: closed serialized component vocabulary; new cases change the link contract
pub enum TextNbtSource {
    /// Block position expression.
    Block(String),
    /// Entity selector expression.
    Entity(String),
    /// Command storage identifier.
    Storage(String),
}

/// An inline object embedded in text.
#[derive(Clone, Debug, PartialEq)]
// exhaustive: closed serialized component vocabulary; new cases change the link contract
pub enum TextObject {
    /// A player head, retaining the profile properties carried by the component.
    Player {
        /// Profile data, including signed skin properties when present.
        profile: TextProfile,
        /// Whether to draw the hat layer.
        hat: bool,
        /// Optional component for consumers unable to display the object; None uses the default.
        fallback: Option<Box<Text>>,
    },
    /// A sprite in a named atlas.
    Atlas {
        /// Atlas identifier.
        atlas: String,
        /// Sprite identifier.
        sprite: String,
        /// Optional component for consumers unable to display the object; None uses the default.
        fallback: Option<Box<Text>>,
    },
}

/// Optional style fields inherit; explicit `false` overrides an inherited decoration.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TextStyle {
    /// Named colour or `#RRGGBB` component colour.
    pub color: Option<String>,
    /// Packed ARGB shadow colour; zero suppresses shadows.
    pub shadow_color: Option<u32>,
    /// Bold decoration.
    pub bold: Option<bool>,
    /// Italic decoration.
    pub italic: Option<bool>,
    /// Underline decoration.
    pub underlined: Option<bool>,
    /// Strikethrough decoration.
    pub strikethrough: Option<bool>,
    /// Obfuscated decoration.
    pub obfuscated: Option<bool>,
    /// Action invoked by clicking the component.
    pub click: Option<TextClick>,
    /// Information displayed on hover.
    pub hover: Option<TextHover>,
    /// Text inserted into the chat input on Shift-click.
    pub insertion: Option<String>,
    /// Font identifier.
    pub font: Option<String>,
    /// Unknown style fields, as a compound, without engine types.
    pub metadata: Tag,
}

/// A text component's click action.
///
/// File-opening actions are intentionally absent: mods can neither produce nor
/// round-trip `OpenFile`. Capture drops untrusted file-opening action metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
// exhaustive: closed serialized component vocabulary; new cases change the link contract
pub enum TextClick {
    /// Open an HTTP or HTTPS URL.
    OpenUrl(String),
    /// Switch to the numbered page of a book.
    ChangePage(i32),
    /// Put a command in the chat input.
    SuggestCommand(String),
    /// Run a command.
    RunCommand(String),
    /// Copy text to the clipboard.
    CopyToClipboard(String),
    /// Show a dialog identifier or inline declaration.
    ShowDialog(Tag),
    /// A server-defined action with optional payload.
    Custom {
        /// Action identifier.
        id: String,
        /// Payload retained without interpretation.
        payload: Option<Tag>,
    },
}

/// A text component's hover action.
#[derive(Clone, Debug, PartialEq)]
// exhaustive: closed serialized component vocabulary; new cases change the link contract
pub enum TextHover {
    /// Show another styled component tree.
    Text(Box<Text>),
    /// Show an item with its component patch.
    Item {
        /// Item identifier, not a process-local registry slot.
        id: String,
        /// Display count.
        count: u32,
        /// Component patch carried by the component, if any.
        components: Option<Tag>,
    },
    /// Show an entity's identity and optional name.
    Entity {
        /// Entity type identifier.
        kind: String,
        /// UUID as the high and low halves.
        id: [u64; 2],
        /// Optional styled entity name.
        name: Option<Box<Text>>,
    },
}

impl Default for Text {
    fn default() -> Self {
        Self::literal("")
    }
}
impl Text {
    /// A component with the given contents, with no style overrides or children.
    pub fn new(content: TextContent) -> Self {
        Self {
            content,
            style: TextStyle::default(),
            children: Vec::new(),
            metadata: Tag::Compound(Default::default()),
        }
    }
    /// Validate component paths, opaque NBT containers and typed profile fields
    /// before constructing owned conversion payloads. This does not impose JSON
    /// representation restrictions on NBT data; engine emission may refuse those.
    pub fn validate(&self) -> Result<(), TextFormError> {
        self.validate_depth()?;
        let mut pending = vec![self];
        while let Some(text) = pending.pop() {
            let profile = match &text.content {
                TextContent::Object(TextObject::Player { profile, .. }) => Some(profile),
                _ => None,
            };
            let item = match &text.style.hover {
                Some(TextHover::Item { components, .. }) => components.as_ref(),
                _ => None,
            };
            validate_payload(
                &text.metadata,
                &text.style.metadata,
                text.style.click.as_ref(),
                item,
                profile,
            )?;
            text.visit_children(|child, _| pending.push(child));
        }
        Ok(())
    }
    /// Visit recursive component slots in their relation order, without cloning.
    /// Opaque NBT data is not a component edge. (Copied from upstream text/mod.rs.)
    pub fn visit_children<'a>(&'a self, mut visit: impl FnMut(&'a Text, TextRelation)) {
        for child in &self.children { visit(child, TextRelation::Child); }
        match &self.content {
            TextContent::Translatable { arguments, .. } => {
                for child in arguments { visit(child, TextRelation::Argument); }
            }
            TextContent::Selector { separator, .. } | TextContent::Nbt { separator, .. } => {
                if let Some(child) = separator { visit(child, TextRelation::Separator); }
            }
            TextContent::Object(
                TextObject::Player { fallback, .. } | TextObject::Atlas { fallback, .. },
            ) => {
                if let Some(child) = fallback { visit(child, TextRelation::Fallback); }
            }
            _ => {}
        }
        match &self.style.hover {
            Some(TextHover::Text(child)) => visit(child, TextRelation::HoverText),
            Some(TextHover::Entity { name: Some(child), .. }) => {
                visit(child, TextRelation::HoverEntityName)
            }
            _ => {}
        }
    }
    /// Check vanilla's component-depth bound before cloning any node payload.
    /// Counts every recursive component relation, including hover names.
    pub fn validate_depth(&self) -> Result<(), TextFormError> {
        let mut pending = vec![(self, 1)];
        while let Some((text, depth)) = pending.pop() {
            if depth > MAX_TEXT_DEPTH {
                return Err(TextFormError::TooDeep);
            }
            text.visit_children(|child, _| pending.push((child, depth + 1)));
        }
        Ok(())
    }
    /// A literal component, with no inherited style overrides or children.
    pub fn literal(value: impl Into<String>) -> Self {
        Self::new(TextContent::Literal(value.into()))
    }
    fn translatable(
        key: impl Into<String>,
        fallback: Option<String>,
        arguments: Vec<Text>,
    ) -> Self {
        Self::new(TextContent::Translatable {
            key: key.into(),
            fallback,
            arguments,
        })
    }
    /// A translatable component. The key and arguments remain unresolved data.
    pub fn translate(key: impl Into<String>, arguments: Vec<Text>) -> Self {
        Self::translatable(key, None, arguments)
    }
    /// A translatable component with a fallback template used when the key is absent.
    pub fn translate_with_fallback(
        key: impl Into<String>,
        fallback: impl Into<String>,
        arguments: Vec<Text>,
    ) -> Self {
        Self::translatable(key, Some(fallback.into()), arguments)
    }
    /// Append a child without flattening its style or translation.
    pub fn append(mut self, child: Text) -> Self {
        self.children.push(child);
        self
    }
    /// Set this component's style; children continue to inherit unset fields.
    pub fn with_style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    /// The characters of this component and its children, with no styling, as Adventure's
    /// `PlainTextComponentSerializer` writes them, apart from translation placeholders (below). A component's own content comes first, then
    /// its children in order.
    ///
    /// A translation has no language file here: its `fallback` template is used with each `%s`
    /// replaced by the plain text of the next argument, and without a fallback the key is used. Only a
    /// plain `%s` is replaced: `%1$s` and `%%` stay as written, unlike `render`, so for those forms
    /// the result is not what Adventure's serializer gives.
    /// A selector gives its pattern (it is not resolved), a keybind its key name; a score, an NBT
    /// path and an inline object give nothing, as they need the game's context to resolve.
    /// Styles, click and hover events are left out.
    pub fn plain(&self) -> String {
        // Translation arguments and children share one explicit work stack, so nesting depth
        // never grows the call stack.
        enum Work<'a> {
            Text(&'a Text),
            Str(&'a str),
        }
        let mut out = String::new();
        let mut pending = vec![Work::Text(self)];
        while let Some(work) = pending.pop() {
            let text = match work {
                Work::Str(piece) => {
                    out.push_str(piece);
                    continue;
                }
                Work::Text(text) => text,
            };
            // Pushed last-first: the content's own parts, then the children, pop in order.
            let mut ahead = Vec::new();
            match &text.content {
                TextContent::Literal(value) => out.push_str(value),
                TextContent::Translatable {
                    key,
                    fallback,
                    arguments,
                } => match fallback {
                    Some(template) => {
                        let mut arguments = arguments.iter();
                        // Scan pairs left to right so a `%%` stays literal as
                        // documented: in `%%s` the second `%` must not pair
                        // with the `s` to consume an argument.
                        let bytes = template.as_bytes();
                        let mut literal = 0;
                        let mut at = 0;
                        while at + 1 < bytes.len() {
                            if bytes[at] == b'%' {
                                match bytes[at + 1] {
                                    b'%' => {
                                        at += 2;
                                        continue;
                                    }
                                    b's' => {
                                        ahead.push(Work::Str(&template[literal..at]));
                                        if let Some(argument) = arguments.next() {
                                            ahead.push(Work::Text(argument));
                                        }
                                        at += 2;
                                        literal = at;
                                        continue;
                                    }
                                    _ => {}
                                }
                            }
                            at += 1;
                        }
                        ahead.push(Work::Str(&template[literal..]));
                    }
                    None => out.push_str(key),
                },
                TextContent::Keybind(name) => out.push_str(name),
                TextContent::Selector { pattern, .. } => out.push_str(pattern),
                TextContent::Score { .. } | TextContent::Nbt { .. } | TextContent::Object(_) => {}
            }
            pending.extend(text.children.iter().rev().map(Work::Text));
            pending.extend(ahead.into_iter().rev());
        }
        out
    }
}

/// A player profile, including ordered signed properties and unknown data.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextProfile {
    /// Player name in U+0021..U+007E, at most 16 characters (ExtraCodecs.PLAYER_NAME).
    pub name: Option<String>,
    /// UUID as high and low halves.
    pub id: Option<[u64; 2]>,
    /// Ordered signed records; unsigned map values retain their order within each name.
    pub properties: Vec<TextProfileProperty>,
    /// Unknown profile fields, as a compound.
    pub metadata: Tag,
}
/// One signed or unsigned profile property.
///
/// ExtraCodecs.PROPERTY_MAP accepts at most 16 distinct unsigned map names.
/// Signed or metadata-bearing records instead use its 16-entry list codec,
/// whose UTF-16 limits are 64 units for names, 32767 for values and 1024 for signatures.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextProfileProperty {
    /// Property name.
    pub name: String,
    /// Property value.
    pub value: String,
    /// Optional signature.
    pub signature: Option<String>,
    /// Unknown property fields, as a compound.
    pub metadata: Tag,
}
impl Default for TextProfile {
    fn default() -> Self {
        Self {
            name: None,
            id: None,
            properties: Vec::new(),
            metadata: Tag::Compound(Default::default()),
        }
    }
}
impl Default for TextProfileProperty {
    fn default() -> Self {
        Self {
            name: String::new(),
            value: String::new(),
            signature: None,
            metadata: Tag::Compound(Default::default()),
        }
    }
}
impl Default for TextStyle {
    fn default() -> Self {
        Self {
            color: None,
            shadow_color: None,
            bold: None,
            italic: None,
            underlined: None,
            strikethrough: None,
            obfuscated: None,
            click: None,
            hover: None,
            insertion: None,
            font: None,
            metadata: Tag::Compound(Default::default()),
        }
    }
}

/// Flat representation of a component tree.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextForm {
    /// Nodes in parent-before-child order.
    pub nodes: Vec<TextNode>,
}
/// One typed shallow component and its position in the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextNode {
    /// Parent node index, or None for the root.
    pub parent: Option<u32>,
    /// Relation to the parent.
    pub relation: TextRelation,
    /// Contents without recursive component slots.
    pub content: TextNodeContent,
    /// Style without recursive component slots.
    pub style: TextNodeStyle,
    /// Unknown component fields, as a compound.
    pub metadata: Tag,
}
impl TextNode {
    /// A root row with no style overrides or unknown fields.
    pub fn new(content: TextNodeContent) -> Self {
        Self {
            parent: None,
            relation: TextRelation::Child,
            content,
            style: TextNodeStyle::default(),
            metadata: Tag::Compound(Default::default()),
        }
    }
}
/// Shallow content. Recursive values appear only in related rows.
#[derive(Clone, Debug, PartialEq, Eq)]
// exhaustive: closed wire vocabulary
pub enum TextNodeContent {
    /// Literal characters.
    Literal(String),
    /// Translation key and optional literal fallback template.
    Translatable {
        /// Translation identifier.
        key: String,
        /// Literal fallback template.
        fallback: Option<String>,
    },
    /// Key binding identifier.
    Keybind(String),
    /// Selector expression.
    Selector {
        /// Selector expression.
        pattern: String,
    },
    /// Score holder and objective.
    Score {
        /// Score holder or selector.
        name: String,
        /// Scoreboard objective.
        objective: String,
    },
    /// NBT lookup.
    Nbt {
        /// NBT path expression.
        path: String,
        /// Whether selected strings contain components.
        interpret: bool,
        /// NBT lookup source.
        source: TextNbtSource,
    },
    /// Player head.
    Player {
        /// Typed player profile.
        profile: TextProfile,
        /// Whether to draw the hat layer.
        hat: bool,
    },
    /// Atlas sprite.
    Atlas {
        /// Atlas identifier.
        atlas: String,
        /// Sprite identifier.
        sprite: String,
    },
}
/// Shallow hover event. Text and entity-name values use related rows.
#[derive(Clone, Debug, PartialEq, Eq)]
// exhaustive: closed wire vocabulary
pub enum TextNodeHover {
    /// Exactly one HoverText row is required.
    Text,
    /// Item identity and optional component patch.
    Item {
        /// Item identifier.
        id: String,
        /// Displayed item count.
        count: u32,
        /// Optional opaque component patch.
        components: Option<Tag>,
    },
    /// Entity identity; a HoverEntityName row is optional.
    Entity {
        /// Entity type identifier.
        kind: String,
        /// UUID as high and low halves.
        id: [u64; 2],
    },
}
/// The nonrecursive form of TextStyle, with the same inheritance semantics.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextNodeStyle {
    /// Named colour or `#RRGGBB` component colour.
    pub color: Option<String>,
    /// Packed ARGB shadow colour; zero suppresses shadows.
    pub shadow_color: Option<u32>,
    /// Bold decoration.
    pub bold: Option<bool>,
    /// Italic decoration.
    pub italic: Option<bool>,
    /// Underline decoration.
    pub underlined: Option<bool>,
    /// Strikethrough decoration.
    pub strikethrough: Option<bool>,
    /// Obfuscated decoration.
    pub obfuscated: Option<bool>,
    /// Action invoked by clicking the component.
    pub click: Option<TextClick>,
    /// Information displayed on hover.
    pub hover: Option<TextNodeHover>,
    /// Text inserted into the chat input on Shift-click.
    pub insertion: Option<String>,
    /// Font identifier.
    pub font: Option<String>,
    /// Unknown style metadata remains owned data, without engine types.
    pub metadata: Tag,
}
impl Default for TextNodeStyle {
    fn default() -> Self {
        Self {
            color: None, shadow_color: None, bold: None, italic: None,
            underlined: None, strikethrough: None, obfuscated: None,
            click: None, hover: None, insertion: None, font: None,
            metadata: Tag::Compound(Default::default()),
        }
    }
}
/// Relation to an earlier row. Unknown discriminants are rejected by bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextRelation {
    /// Appended component.
    Child,
    /// Translation argument.
    Argument,
    /// Selector or NBT separator.
    Separator,
    /// Inline object fallback.
    Fallback,
    /// Hover text.
    HoverText,
    /// Hover entity name.
    HoverEntityName,
}
/// Maximum component depth, counted in nodes.
pub const MAX_TEXT_DEPTH: usize = 512;

/// A refused Text crossing. No partially converted fields are written.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextFormError {
    /// No backend is available.
    Unavailable,
    /// A component path or opaque NBT container path exceeds 512.
    TooDeep,
    /// Fields or parent/relation tables are inconsistent.
    Malformed,
    /// Tag→JSON emission cannot represent NaN or infinity.
    NonFinite,
    /// Tag→JSON emission cannot represent an unpaired UTF-16 surrogate.
    InvalidString,
    /// Vanilla JsonOps→NbtOps refuses null nested in metadata.
    NestedNull,
}
impl std::fmt::Display for TextFormError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "text backend unavailable",
            Self::TooDeep => "text or NBT nesting exceeds maximum depth",
            Self::Malformed => "malformed text fields or node table",
            Self::NonFinite => "JSON cannot represent a non-finite NBT number",
            Self::InvalidString => "JSON cannot represent an unpaired UTF-16 surrogate",
            Self::NestedNull => "JSON-to-NBT does not accept nested null",
        })
    }
}
impl std::error::Error for TextFormError {}

/// Whether `value` is longer than `limit` UTF-16 code units, without
/// scanning past the limit: a hostile oversized property value is refused
/// after `limit + 1` units instead of being counted in full.
fn utf16_exceeds(value: &str, limit: usize) -> bool {
    // UTF-16 units never outnumber UTF-8 bytes, so a short value passes
    // without scanning at all.
    value.len() > limit && value.encode_utf16().take(limit + 1).count() > limit
}

// Copied from upstream text/mod.rs (validate_payload).
fn validate_payload(
    metadata: &Tag,
    style_metadata: &Tag,
    click: Option<&TextClick>,
    item: Option<&Tag>,
    profile: Option<&TextProfile>,
) -> Result<(), TextFormError> {
    // Fast path for the ordinary node: empty metadata compounds are within
    // depth by construction, and with no profile, item patch or payload
    // click there is nothing else to check. Skips the roots allocation and
    // the NBT depth walks `validate` would otherwise pay for every node.
    let empty_compound = |tag: &Tag| matches!(tag, Tag::Compound(map) if map.is_empty());
    if profile.is_none()
        && item.is_none()
        && empty_compound(metadata)
        && empty_compound(style_metadata)
        && !matches!(
            click,
            Some(
                TextClick::ShowDialog(_)
                    | TextClick::Custom {
                        payload: Some(_),
                        ..
                    }
            )
        )
    {
        return Ok(());
    }
    let mut roots = vec![metadata, style_metadata];
    if let Some(profile) = profile {
        roots.push(&profile.metadata);
        roots.extend(profile.properties.iter().map(|p| &p.metadata));
        // ResolvableProfile.Partial.MAP_CODEC and ExtraCodecs.PLAYER_NAME.
        if profile
            .name
            .as_ref()
            .is_some_and(|n| n.len() > 16 || n.bytes().any(|b| b <= 32 || b >= 127))
        {
            return Err(TextFormError::Malformed);
        }
        // ExtraCodecs.PROPERTY_MAP accepts either up to16 map keys with
        // unbounded unsigned value lists, or up to16 signed property records.
        let unsigned = profile.properties.iter().all(|p| {
            p.signature.is_none() && matches!(&p.metadata, Tag::Compound(m) if m.is_empty())
        });
        if unsigned {
            // At most 16 records cannot hold more than 16 distinct names,
            // so the set is only worth building past that.
            if profile.properties.len() > 16 {
                let names: std::collections::BTreeSet<_> =
                    profile.properties.iter().map(|p| &p.name).collect();
                if names.len() > 16 {
                    return Err(TextFormError::Malformed);
                }
            }
        } else if profile.properties.len() > 16
            || profile.properties.iter().any(|p| {
                utf16_exceeds(&p.name, 64)
                    || utf16_exceeds(&p.value, 32767)
                    || p.signature
                        .as_ref()
                        .is_some_and(|s| utf16_exceeds(s, 1024))
            })
        {
            return Err(TextFormError::Malformed);
        }
    }
    if roots.iter().any(|t| !matches!(t, Tag::Compound(_))) {
        return Err(TextFormError::Malformed);
    }
    if let Some(TextClick::ShowDialog(tag)) = click {
        roots.push(tag);
    }
    if let Some(TextClick::Custom {
        payload: Some(tag), ..
    }) = click
    {
        roots.push(tag);
    }
    roots.extend(item);
    if roots
        .into_iter()
        .any(|tag| !horizon_core::nbt::within_depth(tag, MAX_TEXT_DEPTH))
    {
        return Err(TextFormError::TooDeep);
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_fallback_double_percent_does_not_consume_an_argument() {
        // `%%` stays as written (see `plain`), so the `s` after it is a
        // literal and the argument goes to the real `%s` that follows.
        let text = Text::translate_with_fallback(
            "key",
            "%%s %s",
            vec![Text::literal("argument")],
        );
        assert_eq!(text.plain(), "%%s argument");
        // A `%%` pair followed by a genuine placeholder still substitutes.
        let text = Text::translate_with_fallback(
            "key",
            "%%%s",
            vec![Text::literal("argument")],
        );
        assert_eq!(text.plain(), "%%argument");
    }

    #[test]
    fn validate_fast_path_still_rejects_bad_payloads() {
        // Ordinary node (empty metadata, payload-free click) validates.
        let mut text = Text::literal("hi");
        text.style.click = Some(TextClick::OpenUrl("https://example.com".into()));
        assert_eq!(text.validate(), Ok(()));

        // Non-compound metadata must not slip through the fast path.
        let mut text = Text::literal("hi");
        text.metadata = Tag::Int(1);
        assert_eq!(text.validate(), Err(TextFormError::Malformed));
        let mut text = Text::literal("hi");
        text.style.metadata = Tag::Int(1);
        assert_eq!(text.validate(), Err(TextFormError::Malformed));

        // A payload click is still depth-checked.
        let mut deep = Tag::Int(0);
        for _ in 0..600 {
            deep = Tag::List(vec![deep]);
        }
        let mut text = Text::literal("hi");
        text.style.click = Some(TextClick::ShowDialog(deep));
        assert_eq!(text.validate(), Err(TextFormError::TooDeep));
    }

    fn profile_text(properties: Vec<TextProfileProperty>) -> Text {
        let mut text = Text::literal("");
        text.content = TextContent::Object(TextObject::Player {
            profile: TextProfile {
                properties,
                ..TextProfile::default()
            },
            hat: true,
            fallback: None,
        });
        text
    }

    #[test]
    fn validate_profile_property_limits_count_utf16_units() {
        let signed = |name: String, value: String| TextProfileProperty {
            name,
            value,
            signature: Some("sig".into()),
            metadata: Tag::Compound(Default::default()),
        };
        // 16383 astral characters (2 units each) plus one BMP character is
        // exactly the 32767-unit value limit; one more unit exceeds it.
        let at_limit = format!("{}a", "\u{1F600}".repeat(16383));
        assert_eq!(
            profile_text(vec![signed("textures".into(), at_limit)]).validate(),
            Ok(())
        );
        let over_limit = "\u{1F600}".repeat(16384);
        assert_eq!(
            profile_text(vec![signed("textures".into(), over_limit)]).validate(),
            Err(TextFormError::Malformed)
        );
        // Name limit is 64 units.
        assert_eq!(
            profile_text(vec![signed("n".repeat(65), "v".into())]).validate(),
            Err(TextFormError::Malformed)
        );

        // Unsigned records: 17 entries sharing one name stay within the
        // 16-distinct-names limit, 17 distinct names exceed it.
        let unsigned = |name: String| TextProfileProperty {
            name,
            ..TextProfileProperty::default()
        };
        let same_name: Vec<_> = (0..17).map(|_| unsigned("textures".into())).collect();
        assert_eq!(profile_text(same_name).validate(), Ok(()));
        let distinct: Vec<_> = (0..17).map(|i| unsigned(format!("p{i}"))).collect();
        assert_eq!(
            profile_text(distinct).validate(),
            Err(TextFormError::Malformed)
        );
    }
}
