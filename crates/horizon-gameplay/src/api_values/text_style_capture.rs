use super::*;

impl TryIntoApi for engine::Style {
    type Api = mod_api::text::TextStyle;
    type Error = TextFormError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // `inline_object` is span content metadata, and `TextStyle` has no
        // field for it: capturing through a dummy span would put the object
        // in the discarded content and silently lose it. Refuse the crossing
        // instead of returning a style that dropped part of the input.
        if self.inline_object.is_some() {
            return Err(TextFormError::Malformed);
        }
        horizon_client_lib::api_text::style_to_api(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_with_inline_object_is_refused_not_silently_dropped() {
        let style = engine::Style {
            bold: Some(true),
            inline_object: Some(engine::InlineObject::Atlas {
                atlas: "minecraft:blocks".into(),
                sprite: "minecraft:stone".into(),
                fallback: "stone".into(),
            }),
            ..engine::Style::default()
        };
        assert_eq!(style.try_into_api(), Err(TextFormError::Malformed));
    }

    #[test]
    fn plain_style_still_captures() {
        let style = engine::Style {
            color: Some(0x112233),
            bold: Some(true),
            ..engine::Style::default()
        };
        let api = style.try_into_api().expect("plain style captures");
        assert_eq!(api.color.as_deref(), Some("#112233"));
        assert_eq!(api.bold, Some(true));
    }
}
