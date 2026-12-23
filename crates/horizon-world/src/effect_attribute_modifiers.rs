//! MobEffect attribute templates and native modifier traversal/evaluation order.
//!
//! Honest wiring (grepped 2026-12-18): the production caller is
//! `stored_effect_attributes::bedrock_definitions`/`bedrock_stored_modifiers`
//! (same crate), which builds one-entry [`Definitions`] via [`add_definition`]
//! and [`Template::new`] and runs [`add_modifiers`]; the resulting modifiers
//! reach the wire/melee paths through `src/packets.rs`
//! (`movement_attribute_value`, `max_health_value`, `update_attributes_packet`)
//! and `src/gameplay.rs` (`effect_attack_modifier`). [`remove_modifiers`] is
//! reached only via `stored_effect_attributes::remove` <-
//! `LiveAttributes::remove_effect_modifiers`, which the root server does not
//! call yet, so the remove path is not production-wired; likewise
//! `add_modifiers`'s other entry, `LiveAttributes::add_effect_modifiers`,
//! has no root caller. `create_modifiers`
//! has no caller at all and is crate-internal until an integrator wires it.
//! No other crate or root module names this module; there is no duplicate
//! amplifier-scaling owner (root strength/weakness/speed amounts all route
//! through the stored dispatch above).
use crate::{
    attributes::{Modifier, Operation},
    object_open_map::ObjectOpenMap,
    object_open_set::{CursorError, ObjectKey},
};
use std::io;

/// A validated modifier definition. Each creation produces a fresh identity.
#[derive(Clone, Debug)]
pub struct Template(Modifier);
impl Template {
    pub fn new(id: &str, amount: f64, operation: Operation) -> io::Result<Self> {
        Modifier::new(id, amount, operation).map(Self)
    }
    fn id(&self) -> &str {
        self.0.id()
    }
    fn amount(&self) -> f64 {
        self.0.amount()
    }
    fn operation(&self) -> Operation {
        self.0.operation()
    }
    fn create(&self, amplifier: i32) -> Modifier {
        Modifier::new(
            self.id(),
            self.amount() * f64::from(amplifier.wrapping_add(1)),
            self.operation(),
        )
        .expect("template identifier already validated")
    }
}
pub type Definitions<H> = ObjectOpenMap<H, Template>;

#[derive(Debug)]
pub enum Error<E> {
    Cursor(CursorError),
    MissingTemplate,
    /// A `remove_modifier` callback kept swapping in a template with a
    /// different id, so the id to add/remove never settled (see
    /// `add_modifiers`/`remove_modifiers`).
    UnsettledTemplate,
    World(E),
}
impl<E> From<CursorError> for Error<E> {
    fn from(value: CursorError) -> Self {
        Self::Cursor(value)
    }
}
/// Virtual attribute methods may mutate the effect's definitions. Their
/// captured attribute-map receiver belongs to this world for the whole call.
pub trait ModifierWorld<H> {
    type Instance;
    type Error;
    fn get_instance(
        &mut self,
        definitions: &mut Definitions<H>,
        attribute: Option<H>,
    ) -> Result<Option<Self::Instance>, Self::Error>;
    fn remove_modifier(
        &mut self,
        definitions: &mut Definitions<H>,
        instance: &Self::Instance,
        id: &str,
    ) -> Result<(), Self::Error>;
    fn add_permanent(
        &mut self,
        definitions: &mut Definitions<H>,
        instance: &Self::Instance,
        modifier: Modifier,
    ) -> Result<(), Self::Error>;
}
pub fn add_definition<H: ObjectKey + Clone>(
    definitions: &mut Definitions<H>,
    attribute: Option<H>,
    template: Template,
) {
    definitions.put(attribute, Some(template));
}
/// The template currently bound to `key`, re-read after a world callback.
///
/// Horizon reads `entry.getValue()` again after `getInstance`/
/// `removeModifier`, and its entry object survives a rehash of the
/// definitions map. Here an entry is only a table index, so reading it
/// after a callback that inserted/replaced definitions (rehashing the
/// table) would pair this attribute with another entry's template, or
/// fall out of bounds. Looking the key up again is the same re-read,
/// bound to the attribute instead of the stale slot. `Ok(None)` means a
/// callback deleted this definition mid-dispatch: that attribute is
/// skipped, not fatal to the remaining definitions. A definition still
/// present but holding no template (`Definitions::put(key, None)`, which
/// `add_definition` never does) is `Err(())` instead: vanilla's template
/// is non-null and dereferenced, and `create_modifiers` already fails
/// such a definition with `MissingTemplate`, so add/remove must not
/// silently skip it and leave a previously applied modifier in place.
fn current_template<H: ObjectKey + Clone>(
    definitions: &Definitions<H>,
    key: &Option<H>,
) -> Result<Option<Template>, ()> {
    match definitions.get(key.as_ref()) {
        Some(template) => Ok(Some(template)),
        None if definitions.contains_key(key.as_ref()) => Err(()),
        None => Ok(None),
    }
}
/// Whether an earlier callback already deleted this cursor key's
/// definition. The cursor captures its keys up front, so without this
/// check dispatch would still call `get_instance` for a definition
/// that no longer exists: creating an attribute instance (and letting
/// its error abort the remaining definitions) for an effect modifier
/// that will never be added or removed. A present-but-null template
/// is not absent: vanilla looks the instance up first and only
/// dereferences the template when one exists, so that case still
/// goes through `get_instance` and fails in `current_template`.
fn definition_absent<H: ObjectKey + Clone>(definitions: &Definitions<H>, key: &Option<H>) -> bool {
    // Exactly `current_template(..) == Ok(None)`: absent iff the key is
    // not in the map at all. A present-but-null template still contains
    // its key, so it is not absent and still reaches `get_instance`.
    // Checking containment directly avoids the extra table probe and
    // template clone `current_template` would do just to be discarded.
    !definitions.contains_key(key.as_ref())
}

/// Most `remove_modifier` rounds one attribute may take while its
/// template id settles in [`add_modifiers`]/[`remove_modifiers`]. A
/// real dirty callback replaces a definition once; sixteen leaves
/// generous headroom for a chain of replacements while still
/// guaranteeing termination.
const MAX_TEMPLATE_SETTLE_REMOVALS: usize = 16;

pub fn remove_modifiers<H: ObjectKey + Clone, W: ModifierWorld<H>>(
    definitions: &mut Definitions<H>,
    world: &mut W,
) -> Result<(), Error<W::Error>> {
    let mut cursor = definitions.cursor();
    while cursor.has_next() {
        let entry = definitions.next_entry(&mut cursor)?;
        let key = definitions.entry_key(&entry)?;
        if definition_absent(definitions, &key) {
            continue;
        }
        if let Some(instance) = world
            .get_instance(definitions, key.clone())
            .map_err(Error::World)?
        {
            let Some(mut template) =
                current_template(definitions, &key).map_err(|()| Error::MissingTemplate)?
            else {
                continue;
            };
            // Same settle rule as `add_modifiers`: a remove callback
            // that swaps in a template with a different id would
            // otherwise leave that id applied on the instance after
            // the effect ends, so remove again whenever the re-read
            // id differs, bounded by MAX_TEMPLATE_SETTLE_REMOVALS.
            let mut removals = 0usize;
            loop {
                if removals == MAX_TEMPLATE_SETTLE_REMOVALS {
                    return Err(Error::UnsettledTemplate);
                }
                removals += 1;
                world
                    .remove_modifier(definitions, &instance, template.id())
                    .map_err(Error::World)?;
                match current_template(definitions, &key) {
                    Ok(Some(current)) if current.id() != template.id() => template = current,
                    // Same id (just removed), deleted, or nulled by
                    // the remove callback: the removal already
                    // happened and no other id is left to remove, so
                    // this stays the success it was before settling.
                    _ => break,
                }
            }
        }
    }
    Ok(())
}

pub fn add_modifiers<H: ObjectKey + Clone, W: ModifierWorld<H>>(
    definitions: &mut Definitions<H>,
    world: &mut W,
    amplifier: i32,
) -> Result<(), Error<W::Error>> {
    let mut cursor = definitions.cursor();
    while cursor.has_next() {
        let entry = definitions.next_entry(&mut cursor)?;
        let key = definitions.entry_key(&entry)?;
        if definition_absent(definitions, &key) {
            continue;
        }
        if let Some(instance) = world
            .get_instance(definitions, key.clone())
            .map_err(Error::World)?
        {
            // removeModifier can invoke dirty callbacks that replace/rehash
            // the definitions; the template is re-read for this attribute
            // after every callback, never from the pre-callback table slot.
            // The id finally added must be the id last removed: a callback
            // that swaps in a different modifier id would otherwise leave
            // that id applied, and the live instance's add_permanent
            // rejects it as a duplicate. So remove again whenever the
            // re-read id differs. The retries are bounded: a callback
            // that swaps the id on every remove (alternating two ids, or
            // minting a fresh one each time) would otherwise loop here
            // forever and hang the tick, so after
            // MAX_TEMPLATE_SETTLE_REMOVALS removals the dispatch fails
            // with UnsettledTemplate instead of adding anything.
            let Some(mut template) =
                current_template(definitions, &key).map_err(|()| Error::MissingTemplate)?
            else {
                continue;
            };
            let mut removals = 0usize;
            let settled = loop {
                if removals == MAX_TEMPLATE_SETTLE_REMOVALS {
                    return Err(Error::UnsettledTemplate);
                }
                removals += 1;
                // `template` is already an owned re-read, so its id can be
                // lent to the callback and compared afterwards without
                // allocating a fresh String copy on every removal round.
                world
                    .remove_modifier(definitions, &instance, template.id())
                    .map_err(Error::World)?;
                match current_template(definitions, &key) {
                    Ok(Some(current)) if current.id() == template.id() => break Some(current),
                    Ok(Some(current)) => template = current,
                    // Deleted by the remove callback: the old modifier is
                    // already removed and nothing replaces it.
                    Ok(None) => break None,
                    // Nulled by the remove callback: present but no
                    // template to add, as in `create_modifiers`.
                    Err(()) => return Err(Error::MissingTemplate),
                }
            };
            if let Some(template) = settled {
                let modifier = template.create(amplifier);
                world
                    .add_permanent(definitions, &instance, modifier)
                    .map_err(Error::World)?;
            }
        }
    }
    Ok(())
}
/// No production caller yet (see module docs); crate-internal until wired.
///
/// Same dispatch semantics as [`add_modifiers`]/[`remove_modifiers`]: the
/// cursor captures the keys up front and each template is re-read by key
/// when its turn comes, so a consumer that deletes a definition before
/// its turn skips it and one that replaces it is honoured. Walking
/// `Definitions::for_each` instead paired a deleted definition with its
/// snapshot template (the map snapshots its table on a shift-remove) and
/// still created a modifier for an effect definition that no longer
/// exists, while a replacement was read live — delete and replace must
/// not disagree. Definitions a consumer adds mid-walk are not visited,
/// matching the add/remove dispatch.
pub(crate) fn create_modifiers<H: ObjectKey + Clone, E>(
    definitions: &mut Definitions<H>,
    amplifier: i32,
    mut consumer: impl FnMut(&mut Definitions<H>, Option<H>, Modifier) -> Result<(), E>,
) -> Result<(), Error<E>> {
    let mut cursor = definitions.cursor();
    while cursor.has_next() {
        let entry = definitions.next_entry(&mut cursor)?;
        let key = definitions.entry_key(&entry)?;
        if definition_absent(definitions, &key) {
            continue;
        }
        let Some(template) =
            current_template(definitions, &key).map_err(|()| Error::MissingTemplate)?
        else {
            continue;
        };
        let modifier = template.create(amplifier);
        consumer(definitions, key, modifier).map_err(Error::World)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Attr(i32);
    impl ObjectKey for Attr {
        fn object_hash(&self) -> i32 {
            self.0
        }
    }

    fn template(id: &str, amount: f64) -> Template {
        Template::new(id, amount, Operation::AddValue).unwrap()
    }

    #[derive(Default)]
    struct World {
        present: bool,
        replace_on_get: bool,
        replace_on_remove: bool,
        swap_on_remove: bool,
        delete_on_get: bool,
        delete_on_remove: bool,
        delete_other_on_remove: bool,
        null_on_remove: bool,
        flood_on_remove: bool,
        fail_remove: bool,
        fail_add: bool,
        events: Vec<String>,
    }
    impl ModifierWorld<Attr> for World {
        type Instance = Attr;
        type Error = ();
        fn get_instance(
            &mut self,
            definitions: &mut Definitions<Attr>,
            attribute: Option<Attr>,
        ) -> Result<Option<Attr>, ()> {
            if self.replace_on_get {
                self.replace_on_get = false;
                if let Some(attribute) = &attribute {
                    add_definition(
                        definitions,
                        Some(attribute.clone()),
                        template("minecraft:effect.weakness", -4.0),
                    );
                }
            }
            if self.delete_on_get && attribute == Some(Attr(7)) {
                let _ = definitions.remove(Some(&Attr(7)));
            }
            if self.delete_other_on_remove {
                self.events
                    .push(format!("get:{}", attribute.as_ref().map_or(-1, |a| a.0)));
            }
            Ok(self.present.then_some(attribute).flatten())
        }
        fn remove_modifier(
            &mut self,
            definitions: &mut Definitions<Attr>,
            instance: &Attr,
            id: &str,
        ) -> Result<(), ()> {
            if self.fail_remove {
                return Err(());
            }
            self.events.push(format!("remove:{}:{id}", instance.0));
            if self.delete_on_remove && *instance == Attr(7) {
                let _ = definitions.remove(Some(&Attr(7)));
            }
            if self.delete_other_on_remove {
                let other = if *instance == Attr(7) { Attr(8) } else { Attr(7) };
                let _ = definitions.remove(Some(&other));
            }
            if self.null_on_remove && *instance == Attr(7) {
                definitions.put(Some(instance.clone()), None);
            }
            if self.replace_on_remove {
                self.replace_on_remove = false;
                // A dirty callback replacing the definition mid-dispatch:
                // `add_modifiers` must create from the replacement, as the
                // native entry value is read again after removeModifier.
                add_definition(
                    definitions,
                    Some(instance.clone()),
                    Template::new(
                        "minecraft:effect.replaced",
                        10.0,
                        Operation::AddMultipliedTotal,
                    )
                    .unwrap(),
                );
            }
            if self.swap_on_remove {
                // Never settles: every remove swaps in the other id, so
                // an unbounded settle loop would spin here forever.
                let next = if id == "minecraft:effect.strength" {
                    "minecraft:effect.replaced"
                } else {
                    "minecraft:effect.strength"
                };
                add_definition(definitions, Some(instance.clone()), template(next, 1.0));
            }
            if self.flood_on_remove {
                self.flood_on_remove = false;
                // Enough new definitions to rehash the table several
                // times: the pre-callback entry index then names a
                // different slot (or none), so only a key re-read can
                // still create this attribute's own modifier.
                for i in 0..64 {
                    add_definition(
                        definitions,
                        Some(Attr(1_000 + i)),
                        template("minecraft:effect.flood", 1.0),
                    );
                }
            }
            Ok(())
        }
        fn add_permanent(
            &mut self,
            _: &mut Definitions<Attr>,
            instance: &Attr,
            modifier: Modifier,
        ) -> Result<(), ()> {
            if self.fail_add {
                return Err(());
            }
            self.events.push(format!(
                "add:{}:{}:{}:{:?}",
                instance.0,
                modifier.id(),
                modifier.amount(),
                modifier.operation()
            ));
            Ok(())
        }
    }

    #[test]
    fn create_scales_by_amplifier_plus_one_with_fresh_identity() {
        // Bedrock strength/weakness amounts ride this same scaling in
        // production melee damage: +3 / -4 per effect level.
        let strength = template("minecraft:effect.strength", 3.0);
        assert_eq!(strength.create(0).amount(), 3.0);
        assert_eq!(strength.create(2).amount(), 9.0);
        assert_eq!(strength.create(-1).amount(), 0.0);
        assert_eq!(
            strength.create(i32::MAX).amount(),
            3.0 * f64::from(i32::MIN),
            "amplifier + 1 wraps as a Java int before widening"
        );
        let (a, b) = (strength.create(0), strength.create(0));
        assert!(!a.same_identity(&b));
        assert_eq!(a.id(), "minecraft:effect.strength");
        assert_eq!(a.operation(), Operation::AddValue);
        assert!(Template::new("a:", 1.0, Operation::AddValue).is_err());
    }

    #[test]
    fn add_definition_replaces_the_same_attribute() {
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            Some(Attr(1)),
            template("minecraft:effect.strength", 3.0),
        );
        add_definition(
            &mut definitions,
            Some(Attr(1)),
            template("minecraft:effect.weakness", -4.0),
        );
        assert_eq!(definitions.len(), 1);
        let stored = definitions.get(Some(&Attr(1))).unwrap();
        assert_eq!(stored.id(), "minecraft:effect.weakness");
        assert_eq!(stored.amount(), -4.0);
    }

    #[test]
    fn add_modifiers_removes_then_adds_the_reread_template() {
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.strength", 3.0),
        );
        let mut world = World {
            present: true,
            replace_on_get: false,
            replace_on_remove: true,
            swap_on_remove: false,
            delete_on_get: false,
            delete_on_remove: false,
            delete_other_on_remove: false,
            null_on_remove: false,
            flood_on_remove: true,
            fail_remove: false,
            fail_add: false,
            events: Vec::new(),
        };
        add_modifiers(&mut definitions, &mut world, 2).unwrap();
        // The replacement's id is removed too before it is added, so the
        // live instance never sees an add of an id still applied.
        assert_eq!(
            world.events,
            [
                "remove:7:minecraft:effect.strength",
                "remove:7:minecraft:effect.replaced",
                "add:7:minecraft:effect.replaced:30:AddMultipliedTotal",
            ]
        );
    }

    #[test]
    fn add_modifiers_uses_the_template_replaced_during_get_instance() {
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.strength", 3.0),
        );
        let mut world = World {
            present: true,
            replace_on_get: true,
            ..World::default()
        };
        add_modifiers(&mut definitions, &mut world, 0).unwrap();
        assert_eq!(
            world.events,
            [
                "remove:7:minecraft:effect.weakness",
                "add:7:minecraft:effect.weakness:-4:AddValue",
            ]
        );
    }

    #[test]
    fn add_modifiers_errors_instead_of_looping_on_a_template_that_never_settles() {
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.strength", 3.0),
        );
        // The remove callback alternates the template id on every
        // remove, so the re-read id never matches the id just removed:
        // dispatch must give up with an error after a bounded number of
        // removals, not hang, and must not add either id.
        let mut world = World {
            present: true,
            swap_on_remove: true,
            ..World::default()
        };
        assert!(matches!(
            add_modifiers(&mut definitions, &mut world, 0),
            Err(Error::UnsettledTemplate)
        ));
        assert_eq!(world.events.len(), MAX_TEMPLATE_SETTLE_REMOVALS);
        assert!(world.events.iter().all(|e| e.starts_with("remove:7:")));
        assert_eq!(world.events[0], "remove:7:minecraft:effect.strength");
        assert_eq!(world.events[1], "remove:7:minecraft:effect.replaced");
    }

    #[test]
    fn remove_modifiers_removes_the_id_swapped_in_during_remove() {
        // Mirror of the add-side settle rule: a remove callback that
        // swaps in a different template id must not leave that id
        // applied on the instance after the effect ends.
        let build = || {
            let mut definitions = Definitions::<Attr>::default();
            add_definition(
                &mut definitions,
                Some(Attr(7)),
                template("minecraft:effect.strength", 3.0),
            );
            definitions
        };
        let mut definitions = build();
        let mut world = World {
            present: true,
            replace_on_remove: true,
            ..World::default()
        };
        remove_modifiers(&mut definitions, &mut world).unwrap();
        assert_eq!(
            world.events,
            [
                "remove:7:minecraft:effect.strength",
                "remove:7:minecraft:effect.replaced",
            ]
        );
        // A callback alternating the id on every remove never
        // settles: bounded error, not a hang.
        let mut definitions = build();
        let mut world = World {
            present: true,
            swap_on_remove: true,
            ..World::default()
        };
        assert!(matches!(
            remove_modifiers(&mut definitions, &mut world),
            Err(Error::UnsettledTemplate)
        ));
        assert_eq!(world.events.len(), MAX_TEMPLATE_SETTLE_REMOVALS);
        assert!(world.events.iter().all(|e| e.starts_with("remove:7:")));
        // Deleting or nulling the definition inside the remove
        // callback keeps the old success: the modifier was already
        // removed and no other id replaces it.
        for (delete, null) in [(true, false), (false, true)] {
            let mut definitions = build();
            let mut world = World {
                present: true,
                delete_on_remove: delete,
                null_on_remove: null,
                ..World::default()
            };
            remove_modifiers(&mut definitions, &mut world).unwrap();
            assert_eq!(world.events, ["remove:7:minecraft:effect.strength"]);
        }
    }

    #[test]
    fn a_definition_deleted_mid_dispatch_is_skipped_not_fatal() {
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.strength", 3.0),
        );
        add_definition(
            &mut definitions,
            Some(Attr(8)),
            template("minecraft:effect.weakness", -4.0),
        );
        // Deleting Attr(7) inside remove_modifier: its modifier is
        // removed, nothing is added back, and Attr(8) still dispatches
        // instead of the whole call failing with MissingTemplate.
        let mut world = World {
            present: true,
            delete_on_remove: true,
            ..World::default()
        };
        add_modifiers(&mut definitions, &mut world, 0).unwrap();
        assert!(world.events.contains(&"remove:7:minecraft:effect.strength".to_owned()));
        assert!(!world.events.iter().any(|e| e.starts_with("add:7:")));
        assert!(world.events.contains(&"add:8:minecraft:effect.weakness:-4:AddValue".to_owned()));
        // Same for a deletion inside get_instance during remove_modifiers.
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.strength", 3.0),
        );
        world.delete_on_remove = false;
        world.delete_on_get = true;
        world.events.clear();
        remove_modifiers(&mut definitions, &mut world).unwrap();
        assert_eq!(world.events, ["remove:8:minecraft:effect.weakness"]);
    }

    #[test]
    fn a_definition_deleted_before_its_turn_never_reaches_get_instance() {
        // The cursor captures both keys up front; the first attribute's
        // remove callback deletes the second definition before its turn.
        // Dispatch must skip it outright instead of calling get_instance
        // (creating an instance, or aborting on its error) for a
        // definition that no longer exists.
        let build = || {
            let mut definitions = Definitions::<Attr>::default();
            add_definition(
                &mut definitions,
                Some(Attr(7)),
                template("minecraft:effect.strength", 3.0),
            );
            add_definition(
                &mut definitions,
                Some(Attr(8)),
                template("minecraft:effect.weakness", -4.0),
            );
            definitions
        };
        let mut definitions = build();
        let mut world = World {
            present: true,
            delete_other_on_remove: true,
            ..World::default()
        };
        add_modifiers(&mut definitions, &mut world, 0).unwrap();
        assert_eq!(world.events.len(), 3, "{:?}", world.events);
        let first = world.events[0].clone();
        assert!(first == "get:7" || first == "get:8", "{:?}", world.events);
        assert_eq!(
            world.events.iter().filter(|e| e.starts_with("get:")).count(),
            1
        );
        assert_eq!(
            world.events.iter().filter(|e| e.starts_with("add:")).count(),
            1
        );
        // Same for remove_modifiers: one lookup, one removal, no lookup
        // for the definition deleted before its turn.
        let mut definitions = build();
        world.events.clear();
        remove_modifiers(&mut definitions, &mut world).unwrap();
        assert_eq!(world.events.len(), 2, "{:?}", world.events);
        assert_eq!(
            world.events.iter().filter(|e| e.starts_with("get:")).count(),
            1
        );
    }

    #[test]
    fn a_none_valued_definition_errors_instead_of_silently_leaking() {
        // `put(key, None)` leaves a present definition with no template.
        // Add/remove used to conflate that with a mid-dispatch deletion
        // and skip it, leaving any applied modifier in place, while
        // `create_modifiers` failed it with MissingTemplate.
        let mut definitions = Definitions::<Attr>::default();
        definitions.put(Some(Attr(7)), None);
        let mut world = World {
            present: true,
            ..World::default()
        };
        assert!(matches!(
            add_modifiers(&mut definitions, &mut world, 0),
            Err(Error::MissingTemplate)
        ));
        assert!(matches!(
            remove_modifiers(&mut definitions, &mut world),
            Err(Error::MissingTemplate)
        ));
        assert!(matches!(
            create_modifiers(&mut definitions, 0, |_, _, _| Ok::<(), Infallible>(())),
            Err(Error::MissingTemplate)
        ));
        assert!(world.events.is_empty());
        // Present-but-null is not absent: dispatch still looks the
        // instance up first (vanilla order) and only then fails on the
        // missing template, rather than skipping it like a deletion.
        world.delete_other_on_remove = true; // records get_instance calls
        assert!(matches!(
            remove_modifiers(&mut definitions, &mut world),
            Err(Error::MissingTemplate)
        ));
        assert_eq!(world.events, ["get:7"]);
        world.delete_other_on_remove = false;
        world.events.clear();
        // Same when a remove callback nulls the value mid-settle: the
        // old modifier is removed, then dispatch fails, adding nothing.
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.strength", 3.0),
        );
        world.null_on_remove = true;
        assert!(matches!(
            add_modifiers(&mut definitions, &mut world, 0),
            Err(Error::MissingTemplate)
        ));
        assert_eq!(world.events, ["remove:7:minecraft:effect.strength"]);
    }

    #[test]
    fn world_errors_propagate_and_stop_the_dispatch() {
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.strength", 3.0),
        );
        let mut world = World {
            present: true,
            fail_add: true,
            ..World::default()
        };
        assert!(matches!(
            add_modifiers(&mut definitions, &mut world, 0),
            Err(Error::World(()))
        ));
        assert_eq!(world.events, ["remove:7:minecraft:effect.strength"]);
        world.fail_add = false;
        world.fail_remove = true;
        world.events.clear();
        assert!(matches!(
            remove_modifiers(&mut definitions, &mut world),
            Err(Error::World(()))
        ));
        assert!(world.events.is_empty());
    }

    #[test]
    fn a_null_attribute_definition_dispatches_nothing() {
        // The live/stored worlds return no instance for a null attribute,
        // so a null-keyed definition is inert rather than an error.
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            None,
            template("minecraft:effect.strength", 3.0),
        );
        assert_eq!(definitions.len(), 1);
        let mut world = World {
            present: true,
            ..World::default()
        };
        add_modifiers(&mut definitions, &mut world, 0).unwrap();
        remove_modifiers(&mut definitions, &mut world).unwrap();
        assert!(world.events.is_empty());
    }

    #[test]
    fn remove_modifiers_skips_attributes_without_an_instance() {
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.strength", 3.0),
        );
        let mut world = World::default();
        remove_modifiers(&mut definitions, &mut world).unwrap();
        assert!(world.events.is_empty());
        world.present = true;
        remove_modifiers(&mut definitions, &mut world).unwrap();
        assert_eq!(world.events, ["remove:7:minecraft:effect.strength"]);
    }

    #[test]
    fn create_modifiers_hands_each_scaled_modifier_to_the_consumer() {
        let mut definitions = Definitions::<Attr>::default();
        add_definition(
            &mut definitions,
            Some(Attr(7)),
            template("minecraft:effect.weakness", -4.0),
        );
        let mut seen = Vec::new();
        create_modifiers(&mut definitions, 1, |_, attribute, modifier| {
            seen.push((
                attribute.map(|a| a.0),
                modifier.id().to_owned(),
                modifier.amount(),
            ));
            Ok::<(), Infallible>(())
        })
        .unwrap();
        assert_eq!(
            seen,
            [(Some(7), "minecraft:effect.weakness".to_owned(), -8.0)]
        );
        assert!(matches!(
            create_modifiers(&mut definitions, 0, |_, _, _| Err("boom")),
            Err(Error::World("boom"))
        ));
    }

    #[test]
    fn create_modifiers_skips_a_definition_deleted_before_its_turn() {
        // The consumer deletes the other definition on its first call.
        // The old `for_each` walk read that definition from the map's
        // traversal snapshot and still created its modifier, while a
        // replacement was honoured live; delete and replace must agree
        // with the add/remove dispatch: deleted is skipped, replaced is
        // created from the replacement.
        let build = || {
            let mut definitions = Definitions::<Attr>::default();
            add_definition(
                &mut definitions,
                Some(Attr(7)),
                template("minecraft:effect.strength", 3.0),
            );
            add_definition(
                &mut definitions,
                Some(Attr(8)),
                template("minecraft:effect.weakness", -4.0),
            );
            definitions
        };
        let mut definitions = build();
        let mut seen = Vec::new();
        create_modifiers(&mut definitions, 0, |definitions, attribute, modifier| {
            let attribute = attribute.unwrap();
            seen.push((attribute.0, modifier.id().to_owned(), modifier.amount()));
            let other = if attribute == Attr(7) { Attr(8) } else { Attr(7) };
            let _ = definitions.remove(Some(&other));
            Ok::<(), Infallible>(())
        })
        .unwrap();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(definitions.len(), 1);
        // Replacing the other definition instead: its modifier is
        // created from the replacement template, scaled as usual.
        let mut definitions = build();
        let mut seen = Vec::new();
        create_modifiers(&mut definitions, 1, |definitions, attribute, modifier| {
            let attribute = attribute.unwrap();
            seen.push((attribute.0, modifier.id().to_owned(), modifier.amount()));
            if seen.len() == 1 {
                let other = if attribute == Attr(7) { Attr(8) } else { Attr(7) };
                add_definition(
                    definitions,
                    Some(other),
                    template("minecraft:effect.replaced", 10.0),
                );
            }
            Ok::<(), Infallible>(())
        })
        .unwrap();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(seen[1].1, "minecraft:effect.replaced");
        assert_eq!(seen[1].2, 20.0);
    }
}
