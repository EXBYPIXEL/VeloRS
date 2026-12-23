//! What every command needs from the game: telling the command source what happened.
//! A command family adds its own trait beside its logic, with this one as its supertrait.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use horizon_client::{
    command::{Arg, CommandError, Context},
    text::Text,
};

/// A command's result: the vanilla result value, or the error its source is shown.
pub type R<T> = Result<T, CommandError>;

/// An integer argument of the parsed command, if it has one.
///
/// A redirect (`execute ... run <command>`) puts the running command's
/// arguments in a child context, so the chain is searched from the deepest
/// child upwards: the running command's own argument wins over a same-named
/// one parsed before the redirect, and a same-named non-integer argument
/// there shadows the outer one instead of falling back to it.
pub fn int(ctx: &Context, name: &str) -> Option<i32> {
    let mut chain = Vec::new();
    let mut current = Some(ctx);
    while let Some(context) = current {
        chain.push(context);
        current = context.child.as_deref();
    }
    for context in chain.into_iter().rev() {
        if let Some(arg) = context.get(name) {
            return match arg {
                Arg::Int(v) => Some(*v),
                _ => None,
            };
        }
    }
    None
}

/// The feedback calls of a command source. Commands take `&mut dyn` of a trait with this
/// one as a supertrait, so a command's code is compiled here, in horizon-gameplay, and not
/// instantiated in horizon-client: an edit to it still re-checks horizon-client, but
/// incrementally, without generating the command's code there.
pub trait CommandHost {
    /// A vanilla `CommandSyntaxException` with a translated message: the game's own `err`, so a
    /// mod listening on it sees these errors too.
    fn error(&self, key: &str, args: &[&dyn std::fmt::Display]) -> CommandError;
    /// `sendSuccess(message, true)`: the source is told, and the operators when the rules say so.
    fn feedback(&mut self, message: Text);
    /// `sendSuccess(message, false)`: the source is told, the operators are not.
    fn feedback_unbroadcast(&mut self, message: Text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::command::ParsedArg;

    fn context(args: Vec<(&str, Arg)>, child: Option<Context>) -> Context {
        Context {
            root: 0,
            nodes: Vec::new(),
            args: args
                .into_iter()
                .map(|(name, value)| ParsedArg {
                    name: name.to_owned(),
                    value,
                    range: (0, 0),
                })
                .collect(),
            command: None,
            range: (0, 0),
            child: child.map(Box::new),
            literals: Vec::new(),
        }
    }

    #[test]
    fn int_reads_the_running_commands_argument_after_a_redirect() {
        // `execute ... run time set 100`: the value lives in the child.
        let ctx = context(
            Vec::new(),
            Some(context(vec![("time", Arg::Int(100))], None)),
        );
        assert_eq!(int(&ctx, "time"), Some(100));
    }

    #[test]
    fn int_child_argument_wins_over_same_named_outer_argument() {
        let ctx = context(
            vec![("duration", Arg::Int(5))],
            Some(context(vec![("duration", Arg::Int(600))], None)),
        );
        assert_eq!(int(&ctx, "duration"), Some(600));
    }

    #[test]
    fn int_non_integer_child_argument_shadows_outer_integer() {
        let ctx = context(
            vec![("duration", Arg::Int(5))],
            Some(context(
                vec![("duration", Arg::Str("soon".to_owned()))],
                None,
            )),
        );
        assert_eq!(int(&ctx, "duration"), None);
    }

    #[test]
    fn int_without_redirect_and_missing_argument() {
        let ctx = context(vec![("time", Arg::Int(-500))], None);
        assert_eq!(int(&ctx, "time"), Some(-500));
        assert_eq!(int(&ctx, "duration"), None);
    }
}
