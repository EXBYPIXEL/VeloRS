#[path = "text_style_capture.rs"]
mod text_style_capture;
use super::{TryIntoApi, TryIntoEngine};
use horizon_client_core::text as engine;
use mod_api::text::{
    MAX_TEXT_DEPTH, Text, TextClick, TextContent, TextFormError, TextHover, TextObject, TextStyle,
};

impl TryIntoApi for engine::Text {
    type Api = Text;
    type Error = TextFormError;
    fn try_into_api(&self) -> Result<Text, TextFormError> {
        horizon_client_lib::api_text::to_api(self)
    }
}
impl<C: ?Sized> TryIntoEngine<C> for Text {
    type Engine = engine::Text;
    type Error = TextFormError;
    fn try_into_engine(&self, _: &C) -> Result<engine::Text, TextFormError> {
        horizon_client_lib::api_text::to_engine(self)
    }
}

// Mirror of the `TryIntoApi` impl for `engine::Style` in
// `text_style_capture`: without it a mod-supplied style (and, through
// the generic impls, `Option<TextStyle>` / `Vec<TextStyle>`) could be
// read from the engine but never converted back, even though the
// whole-`Text` conversion both ways exists. The style rides on a
// one-character literal through that same conversion, so click, hover
// and colour parsing stay identical to a styled component's; unknown
// style metadata has no slot in `engine::Style` and is dropped, as it
// is for any engine style.
impl<C: ?Sized> TryIntoEngine<C> for TextStyle {
    type Engine = engine::Style;
    type Error = TextFormError;
    fn try_into_engine(&self, _: &C) -> Result<engine::Style, TextFormError> {
        // The conversion below clones the style onto the carrier
        // component, and `Text`/`Tag` clones recurse. Refuse a tree
        // deeper than the bound `to_engine` itself enforces before
        // cloning any of it, walking iteratively like `validate_depth`.
        fn tags_within_depth(style: &TextStyle) -> bool {
            let click = match &style.click {
                Some(TextClick::ShowDialog(tag)) => Some(tag),
                Some(TextClick::Custom { payload, .. }) => payload.as_ref(),
                _ => None,
            };
            let hover_item = match &style.hover {
                Some(TextHover::Item { components, .. }) => components.as_ref(),
                _ => None,
            };
            [&style.metadata]
                .into_iter()
                .chain(click)
                .chain(hover_item)
                .all(|tag| horizon_core::nbt::within_depth(tag, MAX_TEXT_DEPTH))
        }
        if !tags_within_depth(self) {
            return Err(TextFormError::TooDeep);
        }
        // The carrier component is depth 1, so its hover tree starts
        // at depth 2, matching the depth `to_engine` will count.
        let mut pending: Vec<(&Text, usize)> = Vec::new();
        match &self.hover {
            Some(TextHover::Text(child)) => pending.push((child, 2)),
            Some(TextHover::Entity {
                name: Some(child), ..
            }) => pending.push((child, 2)),
            _ => {}
        }
        while let Some((text, depth)) = pending.pop() {
            if depth > MAX_TEXT_DEPTH
                || !horizon_core::nbt::within_depth(&text.metadata, MAX_TEXT_DEPTH)
                || !tags_within_depth(&text.style)
            {
                return Err(TextFormError::TooDeep);
            }
            if let TextContent::Object(TextObject::Player { profile, .. }) = &text.content
                && (!horizon_core::nbt::within_depth(&profile.metadata, MAX_TEXT_DEPTH)
                    || profile.properties.iter().any(|property| {
                        !horizon_core::nbt::within_depth(&property.metadata, MAX_TEXT_DEPTH)
                    }))
            {
                return Err(TextFormError::TooDeep);
            }
            text.visit_children(|child, _| pending.push((child, depth + 1)));
        }
        let carrier = Text::literal("x").with_style(self.clone());
        let converted = horizon_client_lib::api_text::to_engine(&carrier)?;
        Ok(converted
            .spans
            .first()
            .map(|span| span.style.clone())
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_style_converts_back_to_engine_style() {
        // `TextStyle` is non-exhaustive: build it by field assignment.
        let mut style = TextStyle::default();
        style.color = Some("#FF0000".into());
        style.bold = Some(true);
        style.italic = Some(false);
        style.insertion = Some("inserted".into());
        style.click = Some(TextClick::RunCommand("/say hi".into()));
        style.hover = Some(TextHover::Text(Box::new(Text::literal("hover"))));
        // Through the generic container impls too: these only compile
        // once the style itself converts in the engine direction.
        let converted: Option<engine::Style> = Some(style.clone()).try_into_engine(&()).unwrap();
        let converted = converted.unwrap();
        assert_eq!(converted.color, Some(0xFF0000));
        assert_eq!(converted.bold, Some(true));
        assert_eq!(converted.italic, Some(false));
        assert_eq!(converted.insertion.as_deref(), Some("inserted"));
        assert_eq!(
            converted.click,
            Some(engine::ClickEvent::RunCommand("/say hi".into()))
        );
        assert_eq!(
            converted.hover.as_ref().map(|text| text.plain()),
            Some("hover".into())
        );
        // And the engine style captures back to the same API fields.
        let captured = converted.try_into_api().unwrap();
        assert_eq!(captured.bold, Some(true));
        assert_eq!(captured.italic, Some(false));
        assert_eq!(captured.click, style.click);
        assert_eq!(captured.hover, style.hover);
    }

    #[test]
    fn over_deep_hover_style_is_refused_not_cloned() {
        let mut hover = Text::literal("leaf");
        for _ in 0..MAX_TEXT_DEPTH {
            let mut inner = TextStyle::default();
            inner.hover = Some(TextHover::Text(Box::new(hover)));
            hover = Text::literal("x").with_style(inner);
        }
        let mut style = TextStyle::default();
        style.hover = Some(TextHover::Text(Box::new(hover)));
        assert_eq!(
            style.try_into_engine(&()).unwrap_err(),
            TextFormError::TooDeep
        );
        // Dropping the refused tree must not recurse either; leak the
        // test fixture rather than overflow the test thread's stack.
        std::mem::forget(style);
    }
}
