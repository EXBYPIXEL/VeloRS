//! `/tag`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::host::{CommandHost, R};
use horizon_client::{
    command::{Arg, Context},
    scoreboard_cmd::{Holder, Tracker, format_list},
    text::Text,
};

/// What `/tag` needs from the game. The host keeps the entities the command acts on and
/// names them by their place in that list, so a `Target` never crosses this trait.
pub trait TagHost: CommandHost {
    /// The command's `targets` (`EntityArgument.getEntities`), kept by the host. With
    /// `skip_knots` a natural leash knot is left out (and a selector that found only knots
    /// fails). Returns how many there are.
    fn select_targets(&mut self, ctx: &Context, skip_knots: bool) -> R<usize>;
    /// `Entity.getTags` of the `index`th target.
    fn tags_of(&self, index: usize) -> Vec<String>;
    /// The name of the `index`th target.
    fn target_name(&self, index: usize) -> Text;
    /// Writes the tags of the `index`th target.
    fn set_tags(&mut self, index: usize, tags: &[String]);
}

/// The `name` argument, searched like `host::int`: a redirect
/// (`execute ... run tag @s add foo`) puts the running command's arguments in
/// a child context, so the chain is searched from the deepest child upwards
/// and a same-named non-string argument there shadows the outer one. Reading
/// only the outer context made a redirected `add`/`remove` act on `""`.
fn name_arg(ctx: &Context) -> String {
    let mut chain = Vec::new();
    let mut current = Some(ctx);
    while let Some(context) = current {
        chain.push(context);
        current = context.child.as_deref();
    }
    for context in chain.into_iter().rev() {
        if let Some(arg) = context.get("name") {
            return match arg {
                Arg::Str(n) => n.clone(),
                _ => String::new(),
            };
        }
    }
    String::new()
}

/// `/tag <targets> add|remove|list`.
pub fn tag(host: &mut dyn TagHost, id: &str, ctx: &Context) -> R<i32> {
    // A natural knot is listed but keeps no tags yet: `tag add`/`remove` leave it out.
    let count = host.select_targets(ctx, matches!(id, "tag.add" | "tag.remove"))?;
    let name = name_arg(ctx);
    let mut tracker = Tracker::default();
    let mut all: Vec<String> = Vec::new();
    for index in 0..count {
        let mut tags = host.tags_of(index);
        let h = Holder {
            name: String::new(),
            text: host.target_name(index),
            display: None,
        };
        match id {
            "tag.add" => {
                let added = tags.len() < 1024 && !tags.contains(&name);
                if added {
                    tags.push(name.clone());
                    host.set_tags(index, &tags);
                }
                tracker.track(&h, i32::from(added));
            }
            "tag.remove" => {
                let before = tags.len();
                tags.retain(|x| x != &name);
                let removed = tags.len() != before;
                if removed {
                    host.set_tags(index, &tags);
                }
                tracker.track(&h, i32::from(removed));
            }
            _ => {
                tracker.track(&h, tags.len() as i32);
                for tag in tags {
                    if !all.contains(&tag) {
                        all.push(tag);
                    }
                }
            }
        }
    }
    let num = |n: usize| Text::literal(n.to_string());
    let n = name.clone();
    let (message, total) = match id {
        "tag.add" => tracker.message(
            false,
            Some(host.error("commands.tag.add.failed", &[])),
            |h, _| {
                Text::translate(
                    "commands.tag.add.success.single",
                    &[Text::literal(n.clone()), h.text.clone()],
                )
            },
            |c, _| {
                Text::translate(
                    "commands.tag.add.success.multiple",
                    &[Text::literal(n.clone()), num(c)],
                )
            },
        ),
        "tag.remove" => tracker.message(
            false,
            Some(host.error("commands.tag.remove.failed", &[])),
            |h, _| {
                Text::translate(
                    "commands.tag.remove.success.single",
                    &[Text::literal(n.clone()), h.text.clone()],
                )
            },
            |c, _| {
                Text::translate(
                    "commands.tag.remove.success.multiple",
                    &[Text::literal(n.clone()), num(c)],
                )
            },
        ),
        _ => {
            let count = all.len();
            let message = if all.is_empty() {
                tracker
                    .message(
                        false,
                        None,
                        |h, _| {
                            Text::translate(
                                "commands.tag.list.single.empty",
                                std::slice::from_ref(&h.text),
                            )
                        },
                        |c, _| Text::translate("commands.tag.list.multiple.empty", &[num(c)]),
                    )?
                    .0
            } else {
                let list = {
                    let mut sorted = all.clone();
                    sorted.sort();
                    format_list(
                        sorted
                            .into_iter()
                            .map(|s| Text::literal(s).with_color(horizon_client::text::GREEN))
                            .collect(),
                    )
                };
                // `TagCommand.listTags` tracks each entity's tag count and
                // sends with `sendFeedback`'s default element type, NON_ZERO:
                // the single form names the one entity that has tags.
                tracker
                    .message(
                        false,
                        None,
                        |h, _| {
                            Text::translate(
                                "commands.tag.list.single.success",
                                &[h.text.clone(), num(count), list.clone()],
                            )
                        },
                        |c, _| {
                            Text::translate(
                                "commands.tag.list.multiple.success",
                                &[num(c), num(count), list.clone()],
                            )
                        },
                    )?
                    .0
            };
            // `TagCommand.listTags` reports with `sendFeedback(source, false, …)`:
            // the operators are not told, unlike `addTag`/`removeTag` (`true`).
            host.feedback_unbroadcast(message);
            return Ok(count as i32);
        }
    }?;
    host.feedback(message);
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::command::{CommandError, ParsedArg};

    #[derive(Default)]
    struct Host {
        tags: Vec<String>,
    }

    impl CommandHost for Host {
        fn error(&self, key: &str, args: &[&dyn std::fmt::Display]) -> CommandError {
            CommandError::tr(key, args)
        }
        fn feedback(&mut self, _message: Text) {}
        fn feedback_unbroadcast(&mut self, _message: Text) {}
    }

    impl TagHost for Host {
        fn select_targets(&mut self, _ctx: &Context, _skip_knots: bool) -> R<usize> {
            Ok(1)
        }
        fn tags_of(&self, _index: usize) -> Vec<String> {
            self.tags.clone()
        }
        fn target_name(&self, _index: usize) -> Text {
            Text::literal("target")
        }
        fn set_tags(&mut self, _index: usize, tags: &[String]) {
            self.tags = tags.to_vec();
        }
    }

    fn context(name: Option<&str>, child: Option<Context>) -> Context {
        Context {
            root: 0,
            nodes: Vec::new(),
            args: name
                .map(|n| ParsedArg {
                    name: "name".to_owned(),
                    value: Arg::Str(n.to_owned()),
                    range: (0, 0),
                })
                .into_iter()
                .collect(),
            command: None,
            range: (0, 0),
            child: child.map(Box::new),
            literals: Vec::new(),
        }
    }

    #[test]
    fn redirected_add_uses_the_child_contexts_name() {
        // `execute ... run tag @s add foo`: `name` lives in the child
        // context; the outer one must not win, and `""` must not be added.
        let ctx = context(Some("outer"), Some(context(Some("foo"), None)));
        let mut host = Host::default();
        assert_eq!(tag(&mut host, "tag.add", &ctx).unwrap(), 1);
        assert_eq!(host.tags, vec!["foo".to_owned()]);
    }
}
