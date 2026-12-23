//! Bind resource selectors to a block's property schema and ordered states.
use super::{BlockStateDefinition, Condition, Term, Variant, VariantSet};
use crate::json::{Result, error};
use horizon_core::text::parse_java_integer;
use std::collections::{BTreeMap, BTreeSet};

pub type Properties = BTreeMap<String, String>;
pub type PropertySchema = BTreeMap<String, PropertyValues>;
#[derive(Clone, Debug)]
pub enum PropertyValues {
    Named(BTreeSet<String>),
    Integer { minimum: i32, maximum: i32 },
}
impl PropertyValues {
    fn parse(&self, text: &str) -> Option<String> {
        match self {
            Self::Named(values) => values.contains(text).then(|| text.to_owned()),
            Self::Integer { minimum, maximum } => {
                let value = parse_java_integer(text)?;
                (value >= *minimum && value <= *maximum).then(|| value.to_string())
            }
        }
    }
}
/// Indices into the original definition. An empty multipart selection is distinct
/// from an absent root: the native root exists but contributes no model parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectedModels {
    Variant(usize),
    Multipart(Vec<usize>),
}
#[derive(Clone, Debug)]
enum BoundCondition {
    Or(Vec<Self>),
    And(Vec<Self>),
    Properties(BTreeMap<String, Vec<Term>>),
}
impl BoundCondition {
    fn bind(value: &Condition, schema: &PropertySchema) -> Result<Self> {
        Ok(match value {
            Condition::Or(values) => Self::Or(
                values
                    .iter()
                    .map(|v| Self::bind(v, schema))
                    .collect::<Result<_>>()?,
            ),
            Condition::And(values) => Self::And(
                values
                    .iter()
                    .map(|v| Self::bind(v, schema))
                    .collect::<Result<_>>()?,
            ),
            Condition::Properties(values) => Self::Properties(
                values
                    .iter()
                    .map(|(key, terms)| {
                        let domain = schema
                            .get(key)
                            .ok_or_else(|| error("unknown multipart property"))?;
                        let terms = terms
                            .iter()
                            .map(|t| {
                                Ok(Term {
                                    value: domain
                                        .parse(&t.value)
                                        .ok_or_else(|| error("unknown multipart property value"))?,
                                    negated: t.negated,
                                })
                            })
                            .collect::<Result<_>>()?;
                        Ok((key.clone(), terms))
                    })
                    .collect::<Result<_>>()?,
            ),
        })
    }
    fn matches(&self, state: &Properties) -> bool {
        match self {
            Self::Or(values) => values.iter().any(|v| v.matches(state)),
            Self::And(values) => values.iter().all(|v| v.matches(state)),
            Self::Properties(values) => values.iter().all(|(key, terms)| {
                state
                    .get(key)
                    .is_some_and(|value| terms.iter().any(|t| (value == &t.value) ^ t.negated))
            }),
        }
    }
}
fn variant_predicate(text: &str, schema: &PropertySchema) -> Result<Properties> {
    let mut result = Properties::new();
    // Only the wholly empty selector is the catch-all; an empty clause or
    // key inside a non-empty selector (",", "lit=true,", "=true") is
    // malformed, not a clause to skip on the way to matching every state.
    if text.is_empty() {
        return Ok(result);
    }
    for clause in text.split(',') {
        let (key, value) = clause
            .split_once('=')
            .map_or((clause, None), |(k, v)| (k, Some(v)));
        if key.is_empty() {
            return Err(error("unknown or incomplete variant property"));
        }
        if let (Some(domain), Some(value)) = (schema.get(key), value) {
            result.insert(
                key.to_owned(),
                domain
                    .parse(value)
                    .ok_or_else(|| error("unknown variant property value"))?,
            );
        } else {
            return Err(error("unknown or incomplete variant property"));
        }
    }
    Ok(result)
}
impl BlockStateDefinition {
    /// `states` must be the block's canonical possible states in native order.
    /// Invalid variant selectors are skipped. On overlapping selectors, vanilla
    /// replaces the first overlapping state before aborting that selector's walk.
    /// Multipart predicates bind eagerly, even when variants cover every state.
    pub fn bind(
        &self,
        schema: &PropertySchema,
        states: &[Properties],
    ) -> Result<Vec<Option<SelectedModels>>> {
        let mut result = vec![None; states.len()];
        if let Some(variants) = &self.variants {
            for (index, (key, _)) in variants.iter().enumerate() {
                let Ok(predicate) = variant_predicate(key, schema) else {
                    continue;
                };
                for (target, state) in result.iter_mut().zip(states) {
                    if predicate
                        .iter()
                        .all(|(key, value)| state.get(key) == Some(value))
                        && target.replace(SelectedModels::Variant(index)).is_some()
                    {
                        break;
                    }
                }
            }
        }
        if let Some(selectors) = &self.multipart {
            let predicates = selectors
                .iter()
                .map(|s| {
                    s.condition
                        .as_ref()
                        .map(|v| BoundCondition::bind(v, schema))
                        .transpose()
                })
                .collect::<Result<Vec<_>>>()?;
            for (target, state) in result.iter_mut().zip(states) {
                if target.is_none() {
                    let selected = predicates
                        .iter()
                        .enumerate()
                        .filter_map(|(index, p)| {
                            p.as_ref().is_none_or(|p| p.matches(state)).then_some(index)
                        })
                        .collect();
                    *target = Some(SelectedModels::Multipart(selected));
                }
            }
        }
        Ok(result)
    }
}
impl BlockStateDefinition {
    /// The definition a mod's definition type makes of its picks, one per state in [`Self::bind`]'s
    /// order, bound as `bind` would: each picked state draws its variant, and a state with no pick
    /// is left unbound, as a vanilla definition leaves a state it doesn't name. Equal picks share
    /// one variant, so they bake once.
    pub fn from_picks(picks: Vec<Option<Variant>>) -> (Self, Vec<Option<SelectedModels>>) {
        let mut variants = Vec::new();
        let mut indices = BTreeMap::new();
        let bound = picks
            .into_iter()
            .map(|pick| {
                let pick = pick?;
                let key = (pick.model.clone(), pick.rotations, pick.uv_lock);
                let index = *indices.entry(key).or_insert_with(|| {
                    variants.push((String::new(), VariantSet::Single(pick)));
                    variants.len() - 1
                });
                Some(SelectedModels::Variant(index))
            })
            .collect();
        let definition = Self {
            variants: Some(variants),
            multipart: None,
        };
        (definition, bound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit_schema() -> PropertySchema {
        BTreeMap::from([(
            "lit".to_owned(),
            PropertyValues::Named(BTreeSet::from(["false".to_owned(), "true".to_owned()])),
        )])
    }

    /// An empty clause or key must not be skipped: before the fix "," and
    /// "=true" parsed to the empty predicate and bound every state, like
    /// the legitimate catch-all "".
    #[test]
    fn empty_variant_clauses_are_invalid_not_catch_all() {
        let schema = lit_schema();
        assert_eq!(variant_predicate("", &schema).unwrap(), Properties::new());
        assert_eq!(
            variant_predicate("lit=true", &schema).unwrap(),
            Properties::from([("lit".to_owned(), "true".to_owned())])
        );
        for selector in [",", "lit=true,", ",lit=true", "lit=true,,lit=false", "=true"] {
            assert!(variant_predicate(selector, &schema).is_err(), "{selector}");
        }
        // At bind level the malformed selector is skipped, leaving the
        // state unbound instead of claiming it as a catch-all variant.
        let definition = BlockStateDefinition {
            variants: Some(vec![(
                ",".to_owned(),
                VariantSet::Single(Variant {
                    model: "minecraft:block/stone".to_owned(),
                    rotations: [0; 3],
                    uv_lock: false,
                }),
            )]),
            multipart: None,
        };
        let states = [Properties::from([("lit".to_owned(), "true".to_owned())])];
        assert_eq!(definition.bind(&schema, &states).unwrap(), [None]);
    }
}
