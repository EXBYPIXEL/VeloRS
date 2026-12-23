//! A mod's game rule declaration as the engine's rule: its type, default and range.
use super::TryIntoEngine;
use horizon_client_core::gamerules::{Rule, Value};

/// Build the engine rule for one declaration, refusing a declaration the
/// engine could never satisfy. Split from the trait impl because
/// `GameRuleDecl` is `#[non_exhaustive]` with no constructor, so tests
/// outside the SDK crate cannot build one to convert.
fn rule(name: &str, category: &str, default: mod_api::GameRuleDefault) -> Result<Rule, String> {
    // A bool rule has no range, as vanilla's `BooleanValue`; an int rule keeps the
    // declared bounds, which `GameRules::set` checks for `/gamerule`, the screen and loading.
    let (default, min, max) = match default {
        mod_api::GameRuleDefault::Int { default, min, max } => {
            // The SDK promises `default` within `min..=max`, but a guest
            // can declare otherwise: admitting it would register a rule
            // whose own default `GameRules::set` refuses (and an inverted
            // range refuses every value), so refuse it at this boundary
            // instead of claiming the conversion is infallible.
            if !(min..=max).contains(&default) {
                return Err(format!(
                    "game rule {name}: default {default} outside {min}..={max}"
                ));
            }
            (Value::Int(default), min, max)
        }
        mod_api::GameRuleDefault::Bool(value) => (Value::Bool(value), 0, 0),
        // A default kind this engine has no rule type for: refuse it
        // rather than panicking on a guest-supplied declaration.
        _ => return Err(format!("game rule {name}: unknown default kind")),
    };
    Ok(Rule {
        name: name.to_owned(),
        category: category.to_owned(),
        default,
        min,
        max,
    })
}

impl TryIntoEngine<()> for mod_api::GameRuleDecl {
    type Engine = Rule;
    type Error = String;
    fn try_into_engine(&self, _: &()) -> Result<Self::Engine, Self::Error> {
        rule(&self.name, &self.category, self.default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::GameRuleDefault;

    #[test]
    fn int_defaults_outside_their_range_are_refused() {
        // Default above max, below min, and an inverted range (which
        // contains no value at all) must not become engine rules.
        for default in [
            GameRuleDefault::Int {
                default: 70,
                min: 0,
                max: 64,
            },
            GameRuleDefault::Int {
                default: -1,
                min: 0,
                max: 64,
            },
            GameRuleDefault::Int {
                default: 5,
                min: 10,
                max: 0,
            },
        ] {
            let error = rule("example:cap", "example:machines", default).unwrap_err();
            assert!(error.contains("example:cap"), "{error}");
        }
        // Boundary and interior defaults keep their declared bounds.
        for (default, min, max) in [(0, 0, 64), (64, 0, 64), (-5, -5, 5)] {
            let converted = rule(
                "example:cap",
                "example:machines",
                GameRuleDefault::Int { default, min, max },
            )
            .unwrap();
            assert_eq!(converted.default, Value::Int(default));
            assert_eq!((converted.min, converted.max), (min, max));
            assert_eq!(converted.name, "example:cap");
            assert_eq!(converted.category, "example:machines");
        }
        // Bool rules still convert with no range.
        let converted =
            rule("example:on", "minecraft:misc", GameRuleDefault::Bool(true)).unwrap();
        assert_eq!(converted.default, Value::Bool(true));
        assert_eq!((converted.min, converted.max), (0, 0));
    }
}
