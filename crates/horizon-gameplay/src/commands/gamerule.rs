//! `/gamerule`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::host::{CommandHost, R};
use horizon_client::{
    command::{Arg, Context},
    gamerules::{Rule, Value},
    text::Text,
};

/// What `/gamerule` needs from the game.
pub trait GameRuleHost: CommandHost {
    /// The rule called `name` (its id with or without the namespace), if the game has it.
    fn find_rule(&self, name: &str) -> Option<Rule>;
    /// The rule's value now, if it has one set.
    fn rule_value(&self, name: &str) -> Option<Value>;
    /// `GameRules.set`, as the player who ran the command (a guest's own while their command runs).
    fn set_rule_as_acting_player(&mut self, rule: &Rule, value: Value);
}

/// `/gamerule <rule> [value]`.
pub fn gamerule(host: &mut dyn GameRuleHost, ctx: &Context) -> R<i32> {
    let Some(name) = ctx.literals.get(1).cloned() else {
        return Ok(0);
    };
    let Some(rule) = host.find_rule(&name) else {
        return Ok(0);
    };
    // GameRule.id(): only the default namespace is omitted in messages.
    let rule_id = rule.name.strip_prefix("minecraft:").unwrap_or(&rule.name);
    let current = host.rule_value(&rule.name).unwrap_or(rule.default);
    // The value must be of the rule's own kind and, for an int rule,
    // within its declared bounds: `GameRules::set` (behind
    // `set_rule_as_acting_player`) silently refuses anything else, so
    // accepting it here would report `commands.gamerule.set` for a
    // change that never happened. A supplied value of another kind is
    // an error too, not a query. The Brigadier tree builds a typed,
    // bounded argument per rule, but this body is the last line for
    // contexts built any other way (e.g. Bedrock's word form).
    let value = match (rule.default, ctx.get("value")) {
        (_, None) => {
            host.feedback_unbroadcast(Text::tr("commands.gamerule.query", &[&rule_id, &current]));
            return Ok(match current {
                Value::Bool(b) => i32::from(b),
                Value::Int(i) => i,
            });
        }
        (Value::Bool(_), Some(Arg::Bool(b))) => Value::Bool(*b),
        (Value::Int(_), Some(Arg::Int(i))) if *i < rule.min => {
            return Err(host.error("argument.integer.low", &[&rule.min, i]));
        }
        (Value::Int(_), Some(Arg::Int(i))) if *i > rule.max => {
            return Err(host.error("argument.integer.big", &[&rule.max, i]));
        }
        (Value::Int(_), Some(Arg::Int(i))) => Value::Int(*i),
        (Value::Bool(_), Some(other)) => {
            return Err(host.error("parsing.bool.invalid", &[&arg_text(other)]));
        }
        (Value::Int(_), Some(other)) => {
            return Err(host.error("parsing.int.invalid", &[&arg_text(other)]));
        }
    };
    if current == value {
        return Err(host.error("commands.gamerule.not_set", &[&rule_id, &value]));
    }
    host.set_rule_as_acting_player(&rule, value);
    host.feedback(Text::tr("commands.gamerule.set", &[&rule_id, &value]));
    Ok(match value {
        Value::Bool(b) => i32::from(b),
        Value::Int(i) => i,
    })
}

/// How a supplied argument reads in a parse-error message.
fn arg_text(arg: &Arg) -> String {
    match arg {
        Arg::Bool(b) => b.to_string(),
        Arg::Int(i) => i.to_string(),
        Arg::Float(f) => f.to_string(),
        Arg::Double(d) => d.to_string(),
        Arg::Str(s) | Arg::Resource(s) => s.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::host::CommandHost;
    use super::{GameRuleHost, gamerule};
    use horizon_client::{
        command::{Arg, CommandError, Context, ParsedArg},
        gamerules::{Rule, Value},
        text::Text,
    };

    /// A host with two rules (one int, bounded 0..=8, one bool) that
    /// records every set it is asked for and everything it is told.
    #[derive(Default)]
    struct Host {
        set: Vec<Value>,
        told: Vec<Text>,
    }

    impl CommandHost for Host {
        fn error(&self, key: &str, args: &[&dyn std::fmt::Display]) -> CommandError {
            CommandError::tr(key, args)
        }
        fn feedback(&mut self, message: Text) {
            self.told.push(message);
        }
        fn feedback_unbroadcast(&mut self, message: Text) {
            self.told.push(message);
        }
    }

    impl GameRuleHost for Host {
        fn find_rule(&self, name: &str) -> Option<Rule> {
            match name {
                "max_snow_accumulation_height" => Some(Rule {
                    name: "minecraft:max_snow_accumulation_height".to_owned(),
                    category: "minecraft:updates".to_owned(),
                    default: Value::Int(1),
                    min: 0,
                    max: 8,
                }),
                "keep_inventory" => Some(Rule {
                    name: "minecraft:keep_inventory".to_owned(),
                    category: "minecraft:player".to_owned(),
                    default: Value::Bool(false),
                    min: 0,
                    max: 0,
                }),
                _ => None,
            }
        }
        fn rule_value(&self, _name: &str) -> Option<Value> {
            None
        }
        fn set_rule_as_acting_player(&mut self, _rule: &Rule, value: Value) {
            self.set.push(value);
        }
    }

    fn ctx(rule: &str, value: Option<Arg>) -> Context {
        Context {
            root: 0,
            nodes: Vec::new(),
            args: value
                .map(|value| ParsedArg {
                    name: "value".to_owned(),
                    value,
                    range: (0, 0),
                })
                .into_iter()
                .collect(),
            command: None,
            range: (0, 0),
            child: None,
            literals: vec!["gamerule".to_owned(), rule.to_owned()],
        }
    }

    #[test]
    fn a_value_the_rule_refuses_is_an_error_not_a_set() {
        // Above the max, below the min, the wrong kind for an int
        // rule, a word value, and an int for a bool rule:
        // `GameRules::set` would refuse each of these silently, so
        // none of them may be reported as set (nor fall back to a
        // query, as a word value used to).
        for (rule, value, key) in [
            (
                "max_snow_accumulation_height",
                Arg::Int(9),
                "argument.integer.big",
            ),
            (
                "max_snow_accumulation_height",
                Arg::Int(-1),
                "argument.integer.low",
            ),
            (
                "max_snow_accumulation_height",
                Arg::Bool(true),
                "parsing.int.invalid",
            ),
            (
                "max_snow_accumulation_height",
                Arg::Str("5".to_owned()),
                "parsing.int.invalid",
            ),
            ("keep_inventory", Arg::Int(1), "parsing.bool.invalid"),
        ] {
            let mut host = Host::default();
            let err = gamerule(&mut host, &ctx(rule, Some(value))).unwrap_err();
            assert_eq!(err.key, key, "{rule}");
            assert!(host.set.is_empty(), "{rule}");
            assert!(host.told.is_empty(), "{rule}");
        }
    }

    #[test]
    fn a_value_within_the_rules_bounds_still_sets() {
        let mut host = Host::default();
        assert_eq!(
            gamerule(
                &mut host,
                &ctx("max_snow_accumulation_height", Some(Arg::Int(8)))
            ),
            Ok(8)
        );
        assert_eq!(host.set, [Value::Int(8)]);
        assert_eq!(
            host.told[0].translation_key(),
            Some("commands.gamerule.set")
        );
    }
}
