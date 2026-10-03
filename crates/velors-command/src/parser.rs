//! Argument parsing: target selectors, coordinates, and scalar types.
//!
//! Selector and coordinate syntax follow vanilla Bedrock (as in pmmp's command
//! argument parsers): `@a @p @e @s @r` target selectors, `~`/`~N` relative and
//! `^N` local coordinates, and the usual int/float/word/greedy-string scalars.
//! The parser is a cursor over whitespace-split tokens; each `parse_*` consumes
//! one (or, for greedy strings, the rest).

use crate::error::CommandError;

/// A target selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selector {
    /// `@a` — all players.
    AllPlayers,
    /// `@p` — nearest player.
    NearestPlayer,
    /// `@r` — random player.
    RandomPlayer,
    /// `@e` — all entities.
    AllEntities,
    /// `@s` — the command's executor.
    Executor,
}

/// One coordinate component: absolute, relative (`~`), or local (`^`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Coord {
    /// An absolute world coordinate.
    Absolute(f64),
    /// `~N` — relative to the sender's position.
    Relative(f64),
    /// `^N` — relative along the sender's facing (local space).
    Local(f64),
}

impl Coord {
    /// Resolves the coordinate against a `base` (the sender's position on this
    /// axis). Local coordinates resolve as relative here; full local-space
    /// rotation is applied by the caller when it has the facing vector.
    pub fn resolve(self, base: f64) -> f64 {
        match self {
            Coord::Absolute(v) => v,
            Coord::Relative(v) | Coord::Local(v) => base + v,
        }
    }

    /// True for a local (`^`) coordinate (the caller must apply facing).
    pub fn is_local(self) -> bool {
        matches!(self, Coord::Local(_))
    }
}

/// A cursor over a command's whitespace-separated arguments.
pub struct ArgReader<'a> {
    tokens: Vec<&'a str>,
    pos: usize,
}

impl<'a> ArgReader<'a> {
    /// Splits `args` (the part after the command name) into tokens.
    pub fn new(args: &'a str) -> Self {
        Self {
            tokens: args.split_whitespace().collect(),
            pos: 0,
        }
    }

    /// Number of unconsumed tokens.
    pub fn remaining(&self) -> usize {
        self.tokens.len() - self.pos
    }

    /// True when all tokens are consumed.
    pub fn is_empty(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn next_token(&mut self, what: &'static str) -> Result<&'a str, CommandError> {
        let token = self
            .tokens
            .get(self.pos)
            .copied()
            .ok_or(CommandError::MissingArgument(what))?;
        self.pos += 1;
        Ok(token)
    }

    /// Peeks the next token without consuming it.
    pub fn peek(&self) -> Option<&'a str> {
        self.tokens.get(self.pos).copied()
    }

    /// Parses a single word.
    pub fn word(&mut self) -> Result<&'a str, CommandError> {
        self.next_token("word")
    }

    /// Parses an integer.
    pub fn integer(&mut self) -> Result<i64, CommandError> {
        let token = self.next_token("integer")?;
        token
            .parse()
            .map_err(|_| CommandError::InvalidArgument("integer", token.to_string()))
    }

    /// Parses a floating-point number.
    pub fn float(&mut self) -> Result<f64, CommandError> {
        let token = self.next_token("number")?;
        token
            .parse()
            .map_err(|_| CommandError::InvalidArgument("number", token.to_string()))
    }

    /// Parses a target selector or a bare player name.
    pub fn target(&mut self) -> Result<Target, CommandError> {
        let token = self.next_token("target")?;
        Ok(match token {
            "@a" => Target::Selector(Selector::AllPlayers),
            "@p" => Target::Selector(Selector::NearestPlayer),
            "@r" => Target::Selector(Selector::RandomPlayer),
            "@e" => Target::Selector(Selector::AllEntities),
            "@s" => Target::Selector(Selector::Executor),
            name if name.starts_with('@') => {
                return Err(CommandError::InvalidArgument("selector", name.to_string()));
            }
            name => Target::Player(name.to_string()),
        })
    }

    /// Parses one coordinate component (`~`, `~N`, `^N`, or absolute).
    pub fn coord(&mut self) -> Result<Coord, CommandError> {
        let token = self.next_token("coordinate")?;
        parse_coord(token)
    }

    /// Parses three coordinate components as a position.
    pub fn position(&mut self) -> Result<[Coord; 3], CommandError> {
        Ok([self.coord()?, self.coord()?, self.coord()?])
    }

    /// Parses one of the allowed enum values (case-insensitive), erroring with
    /// the list of valid options.
    pub fn enum_value(
        &mut self,
        options: &'static [&'static str],
    ) -> Result<&'static str, CommandError> {
        let token = self.next_token("option")?;
        options
            .iter()
            .find(|opt| opt.eq_ignore_ascii_case(token))
            .copied()
            .ok_or_else(|| CommandError::InvalidArgument("option", token.to_string()))
    }

    /// Consumes the rest of the arguments as a single string (chat, messages).
    pub fn rest(&mut self) -> String {
        let joined = self.tokens[self.pos..].join(" ");
        self.pos = self.tokens.len();
        joined
    }

    /// Errors unless every token has been consumed (rejects trailing junk).
    pub fn finish(&self) -> Result<(), CommandError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(CommandError::TooManyArguments)
        }
    }
}

/// A parsed target argument: a selector or a literal player name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A `@x` selector.
    Selector(Selector),
    /// A literal player name.
    Player(String),
}

fn parse_coord(token: &str) -> Result<Coord, CommandError> {
    let make = |prefix: char, ctor: fn(f64) -> Coord| -> Option<Result<Coord, CommandError>> {
        let rest = token.strip_prefix(prefix)?;
        if rest.is_empty() {
            return Some(Ok(ctor(0.0)));
        }
        Some(
            rest.parse::<f64>()
                .map(ctor)
                .map_err(|_| CommandError::InvalidArgument("coordinate", token.to_string())),
        )
    };
    if let Some(result) = make('~', Coord::Relative) {
        return result;
    }
    if let Some(result) = make('^', Coord::Local) {
        return result;
    }
    token
        .parse::<f64>()
        .map(Coord::Absolute)
        .map_err(|_| CommandError::InvalidArgument("coordinate", token.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scalars_in_order() {
        let mut r = ArgReader::new("hello 42 3.5");
        assert_eq!(r.word().unwrap(), "hello");
        assert_eq!(r.integer().unwrap(), 42);
        assert!((r.float().unwrap() - 3.5).abs() < 1e-9);
        assert!(r.finish().is_ok());
    }

    #[test]
    fn missing_and_extra_arguments_error() {
        let mut r = ArgReader::new("");
        assert!(matches!(
            r.integer(),
            Err(CommandError::MissingArgument("integer"))
        ));
        let mut r = ArgReader::new("1 2");
        r.integer().unwrap();
        assert!(matches!(r.finish(), Err(CommandError::TooManyArguments)));
    }

    #[test]
    fn parses_all_selectors_and_names() {
        let mut r = ArgReader::new("@a @p @r @e @s Steve");
        assert_eq!(r.target().unwrap(), Target::Selector(Selector::AllPlayers));
        assert_eq!(
            r.target().unwrap(),
            Target::Selector(Selector::NearestPlayer)
        );
        assert_eq!(
            r.target().unwrap(),
            Target::Selector(Selector::RandomPlayer)
        );
        assert_eq!(r.target().unwrap(), Target::Selector(Selector::AllEntities));
        assert_eq!(r.target().unwrap(), Target::Selector(Selector::Executor));
        assert_eq!(r.target().unwrap(), Target::Player("Steve".into()));
    }

    #[test]
    fn unknown_selector_errors() {
        let mut r = ArgReader::new("@x");
        assert!(r.target().is_err());
    }

    #[test]
    fn parses_coordinate_forms_and_resolves() {
        let mut r = ArgReader::new("10 ~ ~5 ^2 -3.5");
        assert_eq!(r.coord().unwrap(), Coord::Absolute(10.0));
        assert_eq!(r.coord().unwrap(), Coord::Relative(0.0));
        assert_eq!(r.coord().unwrap(), Coord::Relative(5.0));
        assert_eq!(r.coord().unwrap(), Coord::Local(2.0));
        assert_eq!(r.coord().unwrap(), Coord::Absolute(-3.5));

        assert!((Coord::Absolute(10.0).resolve(100.0) - 10.0).abs() < 1e-9);
        assert!((Coord::Relative(5.0).resolve(100.0) - 105.0).abs() < 1e-9);
        assert!(Coord::Local(2.0).is_local());
    }

    #[test]
    fn enum_values_are_case_insensitive() {
        let mut r = ArgReader::new("SURVIVAL");
        assert_eq!(r.enum_value(&["survival", "creative"]).unwrap(), "survival");
        let mut bad = ArgReader::new("flying");
        assert!(bad.enum_value(&["survival", "creative"]).is_err());
    }

    #[test]
    fn rest_captures_the_remaining_text() {
        let mut r = ArgReader::new("say hello there world");
        assert_eq!(r.word().unwrap(), "say");
        assert_eq!(r.rest(), "hello there world");
        assert!(r.is_empty());
    }
}
