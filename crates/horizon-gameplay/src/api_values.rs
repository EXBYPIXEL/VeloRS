//! The conversion boundary between mod API records and engine values: the traits and the
//! conversions that need no running game. horizon-client keeps the ones that name `Game` or its types.
//!
//! Bedrock status: live through the recipe-record boundary in the
//! Bedrock server (`src/crafting.rs`). `horizon_stack` converts each
//! Bedrock recipe output stack into the `mod_api::ItemStack` stored in
//! the production `mod_api::Recipe` records via this module's
//! `TryIntoApi` impl for the engine stack, and `record_output` reads
//! those records back through `stack_value` on the grid/cooking and
//! stonecutting output paths, and `template_stack` does the same for
//! the smithing rule's result template — so the conversions decide
//! the item and count a craft actually yields. The manual item-key/count
//! conversions that duplicated this boundary in `src/crafting.rs` are
//! deleted; this module is the single owner of engine-stack <->
//! API-stack conversion. The remaining conversion impls (merchant,
//! anvil, boss-bar, ...) compile in production as part of the same
//! boundary but have no Bedrock caller yet; only the stack conversion
//! above is claimed live, and nothing here is phone-proven. Every
//! other surface here is private (every submodule, `TryIntoEngine`,
//! `with_mod_held`, `block_metadata_table`, `into_write_error`),
//! since grep of `crates/`+`src/` found no caller for any of them
//! outside this module tree; the submodules' own `pub` items are
//! therefore unreachable outside it too. The only `pub` surface is
//! `TryIntoApi`, `stack_value`, and `template_stack`, each called
//! from `src/crafting.rs`, plus `StackReadError`, which no caller
//! names directly but which must stay `pub` as the associated
//! `Error` of the `pub` `TryIntoApi` impl for the engine stack.
//! Blockers, stated plainly: `with_mod_held` has no caller anywhere
//! yet, so `MOD_HELD` is never set and the provenance `flagged` bit
//! in the engine-stack conversion is always false in production
//! today; the `damage`/`loot_values` test-support counters are
//! likewise unreachable outside this module tree while those
//! submodules stay private, despite the `test-support` feature
//! comment in `crates/horizon-gameplay/Cargo.toml` saying
//! horizon-client's tests read them (no such caller exists in
//! `crates/`+`src/` today). Wiring either needs a caller outside
//! this file, which this module cannot supply on its own.
use horizon_client::fast_hash::FxHashSet;
use horizon_core::nbt::{Compound, JavaString, Tag};
use horizon_core::provenance::StackId;
use horizon_items::items::{ItemStack as EngineStack, Items};
use mod_api::item::item_stack::{ItemStack as ApiStack, StackWriteError};
use std::{cell::RefCell, sync::Arc};

thread_local! {
    static MOD_HELD: RefCell<Option<Arc<FxHashSet<u64>>>> = const { RefCell::new(None) };
}

/// Supply the active server's standing set while converting a native host response.
// No caller yet (see module header): wiring needs a call site in a
// shared caller file owned by the integrator, so this stays private
// and explicitly allowed dead instead of warning or going `pub`
// without a consumer. Until then `MOD_HELD` is never set.
#[allow(dead_code)]
fn with_mod_held<R>(held: Option<Arc<FxHashSet<u64>>>, convert: impl FnOnce() -> R) -> R {
    struct Restore(Option<Arc<FxHashSet<u64>>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            MOD_HELD.set(self.0.take());
        }
    }
    let _restore = Restore(MOD_HELD.replace(held));
    convert()
}

mod block_edit;
mod block_entity_writeback;
mod block_state;
mod content_declarations;
mod damage;
mod game_rule_values;
mod gui_draw;
#[path = "api_values/ingredient.rs"]
mod ingredient_values;
mod inside_write;
mod item_model_context;
mod landing_write;
mod loot_values;
mod package_snapshot;
mod particle_values;
mod phase_values;
mod recipe_inputs;
mod small_values;
mod stack_cache;
mod stack_count;
mod text_boundary;

/// Convert an engine value into an owned API value after resolving registry identities.
pub trait TryIntoApi {
    type Api;
    type Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error>;
}

/// Validate a mod value against the game's registry before admitting it to engine state.
trait TryIntoEngine<Context: ?Sized = Items> {
    type Engine;
    type Error;
    fn try_into_engine(&self, context: &Context) -> Result<Self::Engine, Self::Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackReadError {
    UnknownItem,
    Empty,
    InvalidComponents(mod_api::StackError),
}

impl StackReadError {
    fn into_write_error(self) -> StackWriteError {
        match self {
            Self::UnknownItem => StackWriteError::UnknownItem,
            Self::Empty => StackWriteError::EmptyEngineStack,
            Self::InvalidComponents(reason) => StackWriteError::InvalidComponents { reason },
        }
    }
}

macro_rules! scalar_values {
    ($($ty:ty),* $(,)?) => { $(
        impl TryIntoApi for $ty {
            type Api = Self;
            type Error = StackReadError;
            fn try_into_api(&self) -> Result<Self, Self::Error> { Ok(*self) }
        }
        // Generic over the context like `String` below: a scalar needs
        // no registry, so restricting it to `Items` made e.g.
        // `Vec<u32>` fail under the `()` context other registry-free
        // conversions use, while the API direction accepted it.
        impl<C: ?Sized> TryIntoEngine<C> for $ty {
            type Engine = Self;
            type Error = StackWriteError;
            fn try_into_engine(&self, _: &C) -> Result<Self, Self::Error> { Ok(*self) }
        }
    )* };
}
scalar_values!(
    u8, i8, u16, i16, u32, i32, u64, i64, u128, i128, usize, isize, f32, f64,
    bool, char, (), mod_api::EntityRef
);

impl TryIntoApi for String {
    type Api = Self;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
// Mirror of the `TryIntoApi` impl above: without it, engine-direction
// conversions of `String` (and, through the generic impls below,
// `Vec<String>` / `Option<String>` / `[String; N]`) did not compile
// even though the API direction did.
impl<C: ?Sized> TryIntoEngine<C> for String {
    type Engine = Self;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}

impl<T: TryIntoApi + ?Sized> TryIntoApi for &T {
    type Api = T::Api;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        (*self).try_into_api()
    }
}
impl<C: ?Sized, T: TryIntoEngine<C> + ?Sized> TryIntoEngine<C> for &T {
    type Engine = T::Engine;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        (*self).try_into_engine(context)
    }
}

impl<T: TryIntoApi> TryIntoApi for Option<T> {
    type Api = Option<T::Api>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        self.as_ref().map(TryIntoApi::try_into_api).transpose()
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>> TryIntoEngine<C> for Option<T> {
    type Engine = Option<T::Engine>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        self.as_ref()
            .map(|value| value.try_into_engine(context))
            .transpose()
    }
}
impl<T: TryIntoApi, E: Clone> TryIntoApi for Result<T, E> {
    type Api = Result<T::Api, E>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        match self {
            Ok(value) => value.try_into_api().map(Ok),
            Err(error) => Ok(Err(error.clone())),
        }
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>, E: Clone> TryIntoEngine<C> for Result<T, E> {
    type Engine = Result<T::Engine, E>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        match self {
            Ok(value) => value.try_into_engine(context).map(Ok),
            Err(error) => Ok(Err(error.clone())),
        }
    }
}

impl<T: TryIntoApi, const N: usize> TryIntoApi for [T; N] {
    type Api = [T::Api; N];
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        let mut output: [Option<T::Api>; N] = std::array::from_fn(|_| None);
        for (target, source) in output.iter_mut().zip(self) {
            *target = Some(source.try_into_api()?);
        }
        Ok(output.map(|value| value.expect("every array element converted")))
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>, const N: usize> TryIntoEngine<C> for [T; N] {
    type Engine = [T::Engine; N];
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        let mut output: [Option<T::Engine>; N] = std::array::from_fn(|_| None);
        for (target, source) in output.iter_mut().zip(self) {
            *target = Some(source.try_into_engine(context)?);
        }
        Ok(output.map(|value| value.expect("every array element converted")))
    }
}
impl<T: TryIntoApi> TryIntoApi for [T] {
    type Api = Vec<T::Api>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // Pre-size: collecting a `Result` iterator extends the
        // container one element at a time without the source
        // length, so a long record list reallocates as it grows.
        let mut output = Vec::with_capacity(self.len());
        for value in self {
            output.push(value.try_into_api()?);
        }
        Ok(output)
    }
}
impl<T: TryIntoApi> TryIntoApi for std::sync::Arc<[T]> {
    type Api = std::sync::Arc<[T::Api]>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(self.as_ref().try_into_api()?.into())
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>> TryIntoEngine<C> for std::sync::Arc<[T]> {
    type Engine = std::sync::Arc<[T::Engine]>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        Ok(self.as_ref().try_into_engine(context)?.into())
    }
}
// Boxed values convert like the other containers above: without
// these, a record field held in a `Box` (a boxed text, a boxed
// ingredient rule) could not cross the boundary in either direction
// even though its contents convert.
impl<T: TryIntoApi> TryIntoApi for Box<T> {
    type Api = Box<T::Api>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(Box::new((**self).try_into_api()?))
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>> TryIntoEngine<C> for Box<T> {
    type Engine = Box<T::Engine>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        Ok(Box::new((**self).try_into_engine(context)?))
    }
}
// The unsized boxed forms convert like their shared counterparts
// below: `Box<T>` above is `Sized`-only, so a boxed slice or a
// boxed name could not cross in either direction even though
// `Arc<[T]>` / `Arc<str>` could and the contents convert. The
// slice goes through the `[T]` impls above, exactly as `Arc<[T]>`
// does, so element errors and their order are unchanged.
impl<T: TryIntoApi> TryIntoApi for Box<[T]> {
    type Api = Box<[T::Api]>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(self.as_ref().try_into_api()?.into_boxed_slice())
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>> TryIntoEngine<C> for Box<[T]> {
    type Engine = Box<[T::Engine]>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        Ok(self.as_ref().try_into_engine(context)?.into_boxed_slice())
    }
}
impl TryIntoApi for Box<str> {
    type Api = Self;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
impl<C: ?Sized> TryIntoEngine<C> for Box<str> {
    type Engine = Self;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
// Shared values convert like the boxed ones above: `Arc<[T]>` crossed
// the boundary but a single shared record (`Arc<Text>`, an
// `Arc<Recipe>`-style field) or a shared name (`Arc<str>`, the engine
// stack's own item identity) could not, in either direction, even
// though the value inside converts. The converted value is a fresh
// `Arc`; the source sharing is not carried across the boundary.
impl<T: TryIntoApi> TryIntoApi for std::sync::Arc<T> {
    type Api = std::sync::Arc<T::Api>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(std::sync::Arc::new((**self).try_into_api()?))
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>> TryIntoEngine<C> for std::sync::Arc<T> {
    type Engine = std::sync::Arc<T::Engine>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        Ok(std::sync::Arc::new((**self).try_into_engine(context)?))
    }
}
impl TryIntoApi for std::sync::Arc<str> {
    type Api = Self;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
impl<C: ?Sized> TryIntoEngine<C> for std::sync::Arc<str> {
    type Engine = Self;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
// Borrowed-or-owned names convert like the other string forms above:
// `GuiDraw` sprite/texture fields are `Cow<'static, str>` on both
// sides of the boundary, but without these a `Cow` name (and, through
// the generic impls, `Vec<Cow<str>>` / `Option<Cow<str>>`) could not
// cross in either direction even though `String` and `Arc<str>` could.
// The clone keeps a borrowed name borrowed; nothing is forced owned.
impl TryIntoApi for std::borrow::Cow<'static, str> {
    type Api = Self;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
impl<C: ?Sized> TryIntoEngine<C> for std::borrow::Cow<'static, str> {
    type Engine = Self;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
// NBT values are shared vocabulary: the same `Tag`/`JavaString`
// types sit on both sides of the boundary (a block entity's `nbt`,
// an ingredient's custom predicate, a recipe template's component
// patch), but without identity conversions they could not cross
// through the generic containers the way `String`/`Arc<str>` do, so
// every record holding a compound cloned it by hand. `Compound` is
// `BTreeMap<JavaString, Tag>`, so it converts through the map impls
// below once its key and value convert; the clone is exact, as the
// manual clones were.
impl TryIntoApi for Tag {
    type Api = Self;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
impl<C: ?Sized> TryIntoEngine<C> for Tag {
    type Engine = Self;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
impl TryIntoApi for JavaString {
    type Api = Self;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
impl<C: ?Sized> TryIntoEngine<C> for JavaString {
    type Engine = Self;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self, Self::Error> {
        Ok(self.clone())
    }
}
impl<T: TryIntoApi> TryIntoApi for Vec<T> {
    type Api = Vec<T::Api>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // Delegate to the `[T]` impl above, exactly as the
        // engine-direction `Vec<T>` impl delegates to `[T]`.
        self.as_slice().try_into_api()
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>> TryIntoEngine<C> for Vec<T> {
    type Engine = Vec<T::Engine>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        self.as_slice().try_into_engine(context)
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>> TryIntoEngine<C> for [T] {
    type Engine = Vec<T::Engine>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        // Pre-sized, as in the API direction above.
        let mut output = Vec::with_capacity(self.len());
        for value in self {
            output.push(value.try_into_engine(context)?);
        }
        Ok(output)
    }
}
// Keyed records convert like the sequence containers above: without
// these, a record field held in a map (a property table, a shape
// table) could not cross the boundary in either direction even
// though its keys and values convert. Keys and values share one
// error type, exactly as the tuple conversion below requires.
impl<K: TryIntoApi, V: TryIntoApi<Error = K::Error>> TryIntoApi
    for std::collections::BTreeMap<K, V>
where
    K::Api: Ord,
{
    type Api = std::collections::BTreeMap<K::Api, V::Api>;
    type Error = K::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        self.iter()
            .map(|(key, value)| Ok((key.try_into_api()?, value.try_into_api()?)))
            .collect()
    }
}
impl<C: ?Sized, K: TryIntoEngine<C>, V: TryIntoEngine<C, Error = K::Error>> TryIntoEngine<C>
    for std::collections::BTreeMap<K, V>
where
    K::Engine: Ord,
{
    type Engine = std::collections::BTreeMap<K::Engine, V::Engine>;
    type Error = K::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        self.iter()
            .map(|(key, value)| {
                Ok((
                    key.try_into_engine(context)?,
                    value.try_into_engine(context)?,
                ))
            })
            .collect()
    }
}
// The source hasher is not part of the record: engine tables are
// `FxHashMap`/`FxHashSet`, and restricting these impls to the default
// hasher left exactly those fields unable to cross, while the same
// field in a std-hashed map could. The converted map/set keeps the
// default hasher, as before.
impl<K: TryIntoApi, V: TryIntoApi<Error = K::Error>, S> TryIntoApi
    for std::collections::HashMap<K, V, S>
where
    K::Api: Eq + std::hash::Hash,
{
    type Api = std::collections::HashMap<K::Api, V::Api>;
    type Error = K::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // Pre-size: collecting a `Result` iterator extends the map
        // one entry at a time without the source length, rehashing
        // at every growth step of a large table.
        let mut output = std::collections::HashMap::with_capacity(self.len());
        for (key, value) in self {
            output.insert(key.try_into_api()?, value.try_into_api()?);
        }
        Ok(output)
    }
}
impl<C: ?Sized, K: TryIntoEngine<C>, V: TryIntoEngine<C, Error = K::Error>, S> TryIntoEngine<C>
    for std::collections::HashMap<K, V, S>
where
    K::Engine: Eq + std::hash::Hash,
{
    type Engine = std::collections::HashMap<K::Engine, V::Engine>;
    type Error = K::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        // Pre-sized, as in the API direction above.
        let mut output = std::collections::HashMap::with_capacity(self.len());
        for (key, value) in self {
            output.insert(
                key.try_into_engine(context)?,
                value.try_into_engine(context)?,
            );
        }
        Ok(output)
    }
}
// Set records convert like the map containers above: without these, a
// record field held in a set (an ingredient's accepted-item set) could
// not cross the boundary in either direction even though its elements
// convert, while the sequence and map forms of the same field could.
impl<T: TryIntoApi> TryIntoApi for std::collections::BTreeSet<T>
where
    T::Api: Ord,
{
    type Api = std::collections::BTreeSet<T::Api>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        self.iter().map(TryIntoApi::try_into_api).collect()
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>> TryIntoEngine<C> for std::collections::BTreeSet<T>
where
    T::Engine: Ord,
{
    type Engine = std::collections::BTreeSet<T::Engine>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        self.iter()
            .map(|value| value.try_into_engine(context))
            .collect()
    }
}
impl<T: TryIntoApi, S> TryIntoApi for std::collections::HashSet<T, S>
where
    T::Api: Eq + std::hash::Hash,
{
    type Api = std::collections::HashSet<T::Api>;
    type Error = T::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // Pre-sized, as the map conversion above: a `Result`
        // collect rehashes at every growth step.
        let mut output = std::collections::HashSet::with_capacity(self.len());
        for value in self {
            output.insert(value.try_into_api()?);
        }
        Ok(output)
    }
}
impl<C: ?Sized, T: TryIntoEngine<C>, S> TryIntoEngine<C> for std::collections::HashSet<T, S>
where
    T::Engine: Eq + std::hash::Hash,
{
    type Engine = std::collections::HashSet<T::Engine>;
    type Error = T::Error;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        // Pre-sized, as in the API direction above.
        let mut output = std::collections::HashSet::with_capacity(self.len());
        for value in self {
            output.insert(value.try_into_engine(context)?);
        }
        Ok(output)
    }
}
impl TryIntoApi for (horizon_client::text::Text, u32) {
    type Api = (mod_api::Text, u32);
    type Error = mod_api::text::TextFormError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok((self.0.try_into_api()?, self.1))
    }
}
impl<C: ?Sized> TryIntoEngine<C> for (mod_api::Text, u32) {
    type Engine = (horizon_client::text::Text, u32);
    type Error = mod_api::text::TextFormError;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        Ok((self.0.try_into_engine(context)?, self.1))
    }
}

impl<A: TryIntoApi, B: TryIntoApi<Error = A::Error>> TryIntoApi for (A, B) {
    type Api = (A::Api, B::Api);
    type Error = A::Error;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok((self.0.try_into_api()?, self.1.try_into_api()?))
    }
}
impl<C: ?Sized> TryIntoEngine<C> for mod_api::ItemDisplayContext {
    type Engine = horizon_assets::item_model::DisplayContext;
    type Error = ();
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        use horizon_assets::item_model::DisplayContext as Engine;
        use mod_api::ItemDisplayContext as Api;
        Ok(match self {
            Api::None => Engine::None,
            Api::ThirdPersonLeftHand => Engine::ThirdPersonLeftHand,
            Api::ThirdPersonRightHand => Engine::ThirdPersonRightHand,
            Api::FirstPersonLeftHand => Engine::FirstPersonLeftHand,
            Api::FirstPersonRightHand => Engine::FirstPersonRightHand,
            Api::Head => Engine::Head,
            Api::Gui => Engine::Gui,
            Api::Ground => Engine::Ground,
            Api::Fixed => Engine::Fixed,
            Api::OnShelf => Engine::OnShelf,
            _ => return Err(()),
        })
    }
}
impl TryIntoApi for horizon_client::merchant::ItemCost {
    type Api = mod_api::ItemCost;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::ItemCost::new(self.stack.try_into_api()?))
    }
}
impl TryIntoEngine for mod_api::ItemCost {
    type Engine = horizon_client::merchant::ItemCost;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        Ok(Self::Engine {
            stack: self.stack.try_into_engine(items)?,
        })
    }
}
impl TryIntoApi for horizon_client::merchant::MerchantOffer {
    type Api = mod_api::MerchantOffer;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        let mut offer = mod_api::MerchantOffer::new(
            self.base_cost_a.try_into_api()?,
            self.cost_b.try_into_api()?,
            self.result.try_into_api()?,
            self.max_uses,
            self.xp,
            self.price_multiplier,
        );
        offer.uses = self.uses;
        offer.reward_exp = self.reward_exp;
        offer.special_price_diff = self.special_price_diff;
        offer.demand = self.demand;
        Ok(offer)
    }
}
impl TryIntoEngine for mod_api::MerchantOffer {
    type Engine = horizon_client::merchant::MerchantOffer;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        Ok(Self::Engine {
            base_cost_a: self.base_cost_a.try_into_engine(items)?,
            cost_b: self.cost_b.try_into_engine(items)?,
            result: self.result.try_into_engine(items)?,
            uses: self.uses,
            max_uses: self.max_uses,
            reward_exp: self.reward_exp,
            special_price_diff: self.special_price_diff,
            demand: self.demand,
            price_multiplier: self.price_multiplier,
            xp: self.xp,
        })
    }
}

impl TryIntoApi for EngineStack {
    type Api = ApiStack;
    type Error = StackReadError;

    fn try_into_api(&self) -> Result<ApiStack, Self::Error> {
        // An empty item id is no item: the shim interns "", so without
        // this guard a nameless engine stack became an API record that
        // `stack_value` then refuses to read back as `UnknownItem`.
        if self.item.is_empty() {
            return Err(StackReadError::UnknownItem);
        }
        // The cache keys on content only; the provenance fields are per stack, so they go on after it.
        let mut result = stack_cache::convert(self)?;
        let mut nested = Vec::new();
        let mut first = true;
        // Tracked-ness is known while visiting: rescanning `nested`
        // afterwards walked every nested id a second time on each
        // conversion of a stack with contents. The list itself is
        // only handed over when some nested id is tracked, and an
        // untracked id is exactly `StackId::NONE`, so the ids ahead
        // of the first tracked one need only counting, not storing:
        // collecting them all allocated a vec on every conversion
        // of a stack with contents (a bundle, a container, a
        // charged crossbow) only to discard it whenever none of
        // them was tracked. The counted `NONE`s are rebuilt ahead
        // of the first tracked id, so the handed-over list is
        // position-for-position the one collected before.
        let mut any_tracked = false;
        let mut untracked_before = 0usize;
        let flagged = MOD_HELD.with_borrow(|held| {
            let mut flagged = false;
            self.visit_provenance(&mut |id| {
                if first {
                    first = false;
                } else if any_tracked {
                    nested.push(id);
                } else if id.is_tracked() {
                    any_tracked = true;
                    nested.reserve(untracked_before + 1);
                    nested.resize(untracked_before, StackId::NONE);
                    nested.push(id);
                } else {
                    untracked_before += 1;
                }
                flagged |= held.as_ref().is_some_and(|held| held.contains(&id.raw()));
            });
            flagged
        });
        result.set_bundle_selected(self.data().map_or(-1, |d| d.bundle_selected.0));
        mod_api::__private::set_item_stack_origin(&mut result, self.stack_id);
        // `nested` never allocated when no nested id was tracked,
        // so it is handed over as the empty list it already is.
        debug_assert!(any_tracked || nested.is_empty());
        mod_api::__private::set_item_stack_provenance(&mut result, nested, flagged);
        Ok(result)
    }
}

impl TryIntoApi for horizon_assets::item_model::StackView {
    type Api = ApiStack;
    type Error = StackReadError;

    fn try_into_api(&self) -> Result<ApiStack, StackReadError> {
        // Same empty-id guard as the engine-stack conversion above:
        // the shim interns "", so a nameless view would otherwise
        // become an API stack `stack_value` refuses to read back.
        if self.item.is_empty() {
            return Err(StackReadError::UnknownItem);
        }
        let count = u32::try_from(self.count)
            .ok()
            .filter(|&count| count > 0)
            .ok_or(StackReadError::Empty)?;
        // Resolve the item before building the patch compound below:
        // the lookup can refuse the view, and building the patch
        // first allocated a key and converted every JSON value only
        // to discard them on that refusal. Error order is unchanged
        // (empty id, then count, then unknown item).
        let key = mod_api::__private::item_key(&self.item).ok_or(StackReadError::UnknownItem)?;
        // Build the patch compound directly: routing it through `Tag`
        // only to destructure it back out needed an `unreachable!` panic
        // path on this conversion boundary.
        let patch: Compound = self
            .patch
            .iter()
            .map(|(name, value)| match value {
                Some(value) => (
                    horizon_core::nbt::JavaString::from(name.as_str()),
                    horizon_client_core::scoreboard::json_to_tag(value),
                ),
                None => (
                    horizon_core::nbt::JavaString::from(format!("!{name}").as_str()),
                    Tag::Compound(Compound::new()),
                ),
            })
            .collect();
        let mut stack = ApiStack::new(key, count).ok_or(StackReadError::Empty)?;
        // An empty patch is a no-op on the fresh stack above (no
        // damage to extract, no components to store), but
        // `set_components` still allocated its damage/removal
        // lookup keys and searched the empty compound for them on
        // every plain stack view converted.
        if !patch.is_empty() {
            stack
                .set_components(patch)
                .map_err(StackReadError::InvalidComponents)?;
        }
        stack.set_bundle_selected(self.bundle_selected);
        Ok(stack)
    }
}

impl TryIntoEngine for mod_api::ItemResource {
    type Engine = EngineStack;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        self.as_stack().try_into_engine(items)
    }
}

/// Encode an API value for a read-only predicate or drawing, without imposing resident maxima.
/// Unknown keys and unrepresentable/invalid effect payloads still refuse conversion.
/// An empty item id is unknown too: the shim interns any id, and the
/// placement conversion in this file already reads "" as no item, so
/// admitting it here would yield a nameless engine stack.
/// The write conversion below adds authoritative registry-dependent validation.
pub fn stack_value(value: &ApiStack) -> Result<EngineStack, StackWriteError> {
    let id = mod_api::__private::item_key_id(value.item())
        .filter(|id| !id.is_empty())
        .ok_or(StackWriteError::UnknownItem)?;
    encode_stack(value, item_arc(id))
}

thread_local! {
    // The kept names plus the slot the next new name replaces
    // (round-robin eviction; hits do not move a name). Each name is
    // kept with the address and length of the `&'static str` it was
    // handed out for, so a repeat read of the same interned id is
    // recognised by identity instead of comparing the name against
    // every kept one.
    static LAST_ITEMS: RefCell<([Option<(usize, usize, Arc<str>)>; 4], usize)> =
        const { RefCell::new(([None, None, None, None], 0)) };
}

/// The engine stack's shared item name for `id`. `item_key_id` hands
/// back a `&'static str`, so `Arc::from(id)` allocated and copied the
/// name on every read — and this read is the craft-output path, where
/// the same recipe result is read back craft after craft. The write
/// direction already shares the registry's own `Arc` (see
/// `stack_count`); here the last few names handed out are kept and
/// cloned (a reference count, no allocation) while one still
/// matches. Keeping only the single last name thrashed whenever
/// reads alternated between results — two players crafting
/// different recipes, or one recipe's several results read in a
/// loop — so every read allocated again despite the same handful of
/// names repeating. Only four names are retained, and an
/// `Arc<str>` is immutable, so sharing it between engine stacks
/// changes nothing they can observe beyond the allocation that no
/// longer happens. A repeat of the same interned id — the craft
/// path reads the same record's id back every time — is matched by
/// the id's address and length alone, with no string comparison
/// against the kept names; the signature takes `&'static str` so
/// that address can never be freed and reused by a different name.
/// A distinct static holding the same name still matches by
/// content, exactly as before. The identity scan runs first, over
/// all kept names, before any content comparison: a single
/// combined scan compared the name as a string against every kept
/// entry ahead of the identity hit, so alternating reads (the
/// case the four slots exist for) paid up to three string
/// comparisons — all sharing the `minecraft:` prefix — on every
/// craft-output read before reaching the address match. A content
/// hit adopts the caller's identity into the kept entry, so repeats
/// through that same distinct static take the address match instead
/// of paying the string comparisons on every read; the name itself
/// is unchanged, so the original static still matches by content.
fn item_arc(id: &'static str) -> Arc<str> {
    LAST_ITEMS.with_borrow_mut(|(kept, next)| {
        let identity = kept.iter().position(|entry| {
            matches!(entry, Some((addr, len, _))
                if *addr == id.as_ptr() as usize && *len == id.len())
        });
        let index = identity.or_else(|| {
            kept.iter()
                .position(|entry| matches!(entry, Some((_, _, arc)) if &**arc == id))
        });
        if let Some(index) = index {
            if let Some((addr, len, arc)) = &mut kept[index] {
                if identity.is_none() {
                    *addr = id.as_ptr() as usize;
                    *len = id.len();
                }
                return arc.clone();
            }
        }
        let arc: Arc<str> = id.into();
        kept[*next] = Some((id.as_ptr() as usize, id.len(), arc.clone()));
        *next = (*next + 1) % kept.len();
        arc
    })
}

/// The fixed output stack of a recipe result template (smithing
/// transform and friends): the replacement item at the template
/// count, with its component patch applied. A template with no
/// replacement item keeps the rule's input item, so it has no fixed
/// output of its own and is refused as `Unavailable` rather than
/// inventing an item; a zero count is `EmptyEngineStack`, exactly
/// as an API stack refuses it. Routing templates through here keeps
/// this module the single owner of template -> engine-stack
/// conversion, instead of callers reading item/count fields by hand
/// and dropping the component patch.
pub fn template_stack(
    template: &mod_api::RecipeTemplate,
) -> Result<EngineStack, StackWriteError> {
    let item = template.item.as_deref().ok_or(StackWriteError::Unavailable)?;
    let key = mod_api::__private::item_key(item).ok_or(StackWriteError::UnknownItem)?;
    let mut stack =
        ApiStack::new(key, template.count).ok_or(StackWriteError::EmptyEngineStack)?;
    if let Some(patch) = &template.components {
        let Tag::Compound(patch) = patch else {
            // A component patch is a compound by construction; any
            // other tag shape cannot be applied to a stack.
            return Err(StackWriteError::Unavailable);
        };
        // An empty compound patch is a no-op on the fresh stack
        // above, exactly as in the stack-view conversion; applying
        // it only allocated `set_components`' lookup keys.
        if !patch.is_empty() {
            stack
                .set_components(patch.clone())
                .map_err(|reason| StackWriteError::InvalidComponents { reason })?;
        }
    }
    stack_value(&stack)
}

fn encode_stack(
    value: &ApiStack,
    item: std::sync::Arc<str>,
) -> Result<EngineStack, StackWriteError> {
    let mut patch = value.components().map(|patch| patch.as_nbt().clone());
    // Let the existing component codec preserve explicit zero versus prototype inheritance.
    if value.damage_component() == Some(0) {
        patch
            .get_or_insert_with(Default::default)
            .insert(JavaString::from("minecraft:damage"), Tag::Int(0));
    }
    let patch = patch.map(Tag::Compound);
    let (_, extra) = horizon_items::item_data::decode_components(patch.as_ref());
    let mut stack = EngineStack {
        item,
        count: value.count(),
        damage: value.damage(),
        extra,
        stack_id: mod_api::__private::item_stack_origin(value),
    };
    if value.bundle_selected() != -1 {
        stack.data_mut().bundle_selected =
            horizon_items::item_data::BundleSelected(value.bundle_selected());
    }
    let nested = mod_api::__private::item_stack_nested(value);
    if !nested.is_empty() {
        let mut size = 0;
        stack.visit_provenance(&mut |_| size += 1);
        // A mod-supplied component can decode lossily (for example, an
        // invalid slot can be clamped). Only attach positional IDs when
        // the child components survived decoding intact. The size
        // check runs first, before the re-encode it gates: on a count
        // mismatch (a child dropped or clamped away in decode, a
        // stale nested list) the full `encode_extra_components`
        // rebuild of every component tag was built only to be
        // discarded by the `&&` below it.
        // Every component whose stacks `visit_provenance` walks, in
        // its order: container, bundle contents, charged projectiles
        // and pot decorations. Checking only the first two let a
        // lossy charged/pot decode (a charged count outside 1..=99
        // re-read as 1, say) keep the same child count and still
        // receive the positional ids of the stacks it replaced.
        let children_unchanged = size == nested.len() + 1 && {
            let decoded = horizon_items::item_data::encode_extra_components(&stack);
            [
                "minecraft:container",
                "minecraft:bundle_contents",
                "minecraft:charged_projectiles",
                "minecraft:pot_decorations",
            ]
            .iter()
            .all(|key| {
                patch.as_ref().and_then(|tag| tag.get(key))
                    == decoded.as_ref().and_then(|tag| tag.get(key))
            })
        };
        if children_unchanged {
            let mut ids = std::iter::once(stack.stack_id).chain(nested.iter().copied());
            stack.edit_provenance(&mut |id| *id = ids.next().unwrap_or(StackId::NONE));
        }
    }
    content_declarations::validate_decoded_effects(patch.as_ref(), &stack)?;
    Ok(stack)
}

impl TryIntoApi for horizon_client::crafting::RecipeRule {
    type Api = mod_api::RecipeRule;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(match self {
            Self::Stonecutting { input, result } => mod_api::RecipeRule::Stonecutting {
                input: input.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::SmithingTransform {
                template,
                base,
                addition,
                result,
            } => mod_api::RecipeRule::SmithingTransform {
                template: template.try_into_api()?,
                base: base.try_into_api()?,
                addition: addition.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::SmithingTrim {
                template,
                base,
                addition,
                pattern,
            } => mod_api::RecipeRule::SmithingTrim {
                template: template.try_into_api()?,
                base: base.try_into_api()?,
                addition: addition.try_into_api()?,
                pattern: pattern.try_into_api()?,
            },
            Self::BannerDuplicate { banner, result } => mod_api::RecipeRule::BannerDuplicate {
                banner: banner.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::ShieldDecoration {
                banner,
                target,
                result,
            } => mod_api::RecipeRule::ShieldDecoration {
                banner: banner.try_into_api()?,
                target: target.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::Transmute {
                input,
                material,
                min,
                max,
                add_count,
                result,
            } => mod_api::RecipeRule::Transmute {
                input: input.try_into_api()?,
                material: material.try_into_api()?,
                min: *min,
                max: *max,
                add_count: *add_count,
                result: result.try_into_api()?,
            },
            Self::Dye {
                target,
                dye,
                result,
            } => mod_api::RecipeRule::Dye {
                target: target.try_into_api()?,
                dye: dye.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::Imbue {
                source,
                material,
                result,
            } => mod_api::RecipeRule::Imbue {
                source: source.try_into_api()?,
                material: material.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::BookCloning {
                source,
                material,
                min,
                max,
                result,
            } => mod_api::RecipeRule::BookCloning {
                source: source.try_into_api()?,
                material: material.try_into_api()?,
                min: *min,
                max: *max,
                result: result.try_into_api()?,
            },
            Self::FireworkRocket {
                shell,
                fuel,
                star,
                result,
            } => mod_api::RecipeRule::FireworkRocket {
                shell: shell.try_into_api()?,
                fuel: fuel.try_into_api()?,
                star: star.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::FireworkStar {
                dye,
                fuel,
                trail,
                twinkle,
                shapes,
                result,
            } => mod_api::RecipeRule::FireworkStar {
                dye: dye.try_into_api()?,
                fuel: fuel.try_into_api()?,
                trail: trail.try_into_api()?,
                twinkle: twinkle.try_into_api()?,
                shapes: shapes.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::FireworkStarFade {
                dye,
                target,
                result,
            } => mod_api::RecipeRule::FireworkStarFade {
                dye: dye.try_into_api()?,
                target: target.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::MapExtending {
                map,
                material,
                result,
            } => mod_api::RecipeRule::MapExtending {
                map: map.try_into_api()?,
                material: material.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::DecoratedPot {
                back,
                left,
                right,
                front,
                result,
            } => mod_api::RecipeRule::DecoratedPot {
                back: back.try_into_api()?,
                left: left.try_into_api()?,
                right: right.try_into_api()?,
                front: front.try_into_api()?,
                result: result.try_into_api()?,
            },
            Self::RepairItem => mod_api::RecipeRule::RepairItem,
        })
    }
}

impl TryIntoApi for horizon_client::crafting::RecipeTemplate {
    type Api = mod_api::RecipeTemplate;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::RecipeTemplate::new(
            self.item.clone(),
            self.count,
            self.components.clone(),
        ))
    }
}
impl TryIntoApi for horizon_client::crafting::RecipeTrimPattern {
    type Api = mod_api::RecipeTrimPattern;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(match self {
            Self::Reference(id) => mod_api::RecipeTrimPattern::Reference(id.clone()),
            Self::Inline {
                asset_id,
                description,
                decal,
            } => mod_api::RecipeTrimPattern::Inline {
                asset_id: asset_id.clone(),
                description: description.clone(),
                decal: *decal,
            },
        })
    }
}
impl TryIntoApi for horizon_client::crafting::FireworkShapeIngredient {
    type Api = mod_api::FireworkShapeIngredient;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // The shape conversion is `Infallible`; match it out instead of
        // `unwrap()` so no panic path sits on this boundary and a future
        // fallible shape conversion fails to compile here, not at runtime.
        let shape = match self.shape.try_into_api() {
            Ok(shape) => shape,
            Err(error) => match error {},
        };
        Ok(mod_api::FireworkShapeIngredient::new(
            shape,
            self.ingredient.try_into_api()?,
        ))
    }
}
impl TryIntoApi for horizon_client::crafting::RecipeSnapshot {
    type Api = mod_api::Recipe;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // Convert the fallible fields before cloning the infallible
        // ones: a refused ingredient/result/rule discarded the
        // id/kind/json/group clones (the json can be the whole
        // recipe text) built ahead of it. The fallible conversions
        // keep their relative order, so which error is reported
        // when several fields would fail is unchanged.
        let ingredients = self.ingredients.try_into_api()?;
        let results = self.results.try_into_api()?;
        let rule = self.rule.try_into_api()?;
        let mut result =
            mod_api::Recipe::new(self.id.clone(), self.kind.clone(), self.json.clone());
        result.group = self.group.clone();
        result.ingredients = ingredients;
        result.results = results;
        result.cooking_time = self.cooking_time;
        result.experience = self.experience;
        result.rule = rule;
        Ok(result)
    }
}

// Engine-direction mirrors of the recipe conversions above: a
// mod-supplied recipe record (or rule/template/pattern inside one)
// converts back to the engine record field for field, validating
// ingredients and result stacks against the item registry on the way
// in. Without these, recipes were the one record family in this
// boundary that could leave the engine but never re-enter it.
impl<C: ?Sized> TryIntoEngine<C> for mod_api::RecipeTemplate {
    type Engine = horizon_client::crafting::RecipeTemplate;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        Ok(horizon_client::crafting::RecipeTemplate::new(
            self.item.clone(),
            self.count,
            self.components.clone(),
        ))
    }
}
impl<C: ?Sized> TryIntoEngine<C> for mod_api::RecipeTrimPattern {
    type Engine = horizon_client::crafting::RecipeTrimPattern;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        Ok(match self {
            Self::Reference(id) => horizon_client::crafting::RecipeTrimPattern::Reference(id.clone()),
            Self::Inline {
                asset_id,
                description,
                decal,
            } => horizon_client::crafting::RecipeTrimPattern::Inline {
                asset_id: asset_id.clone(),
                description: description.clone(),
                decal: *decal,
            },
            // A pattern kind this game has no trim of.
            _ => return Err(StackWriteError::Unavailable),
        })
    }
}
impl TryIntoEngine for mod_api::FireworkShapeIngredient {
    type Engine = horizon_client::crafting::FireworkShapeIngredient;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        // The shape conversion is `Infallible`; match it out instead of
        // `unwrap()`, mirroring the API direction above.
        let shape = match self.shape.try_into_engine(&()) {
            Ok(shape) => shape,
            Err(error) => match error {},
        };
        Ok(horizon_client::crafting::FireworkShapeIngredient::new(
            shape,
            self.ingredient.try_into_engine(items)?,
        ))
    }
}
impl TryIntoEngine for mod_api::RecipeRule {
    type Engine = horizon_client::crafting::RecipeRule;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        use horizon_client::crafting::RecipeRule as Engine;
        Ok(match self {
            Self::Stonecutting { input, result } => Engine::Stonecutting {
                input: input.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::SmithingTransform {
                template,
                base,
                addition,
                result,
            } => Engine::SmithingTransform {
                template: template.try_into_engine(items)?,
                base: base.try_into_engine(items)?,
                addition: addition.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::SmithingTrim {
                template,
                base,
                addition,
                pattern,
            } => Engine::SmithingTrim {
                template: template.try_into_engine(items)?,
                base: base.try_into_engine(items)?,
                addition: addition.try_into_engine(items)?,
                pattern: pattern.try_into_engine(items)?,
            },
            Self::BannerDuplicate { banner, result } => Engine::BannerDuplicate {
                banner: banner.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::ShieldDecoration {
                banner,
                target,
                result,
            } => Engine::ShieldDecoration {
                banner: banner.try_into_engine(items)?,
                target: target.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::Transmute {
                input,
                material,
                min,
                max,
                add_count,
                result,
            } => Engine::Transmute {
                input: input.try_into_engine(items)?,
                material: material.try_into_engine(items)?,
                min: *min,
                max: *max,
                add_count: *add_count,
                result: result.try_into_engine(items)?,
            },
            Self::Dye {
                target,
                dye,
                result,
            } => Engine::Dye {
                target: target.try_into_engine(items)?,
                dye: dye.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::Imbue {
                source,
                material,
                result,
            } => Engine::Imbue {
                source: source.try_into_engine(items)?,
                material: material.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::BookCloning {
                source,
                material,
                min,
                max,
                result,
            } => Engine::BookCloning {
                source: source.try_into_engine(items)?,
                material: material.try_into_engine(items)?,
                min: *min,
                max: *max,
                result: result.try_into_engine(items)?,
            },
            Self::FireworkRocket {
                shell,
                fuel,
                star,
                result,
            } => Engine::FireworkRocket {
                shell: shell.try_into_engine(items)?,
                fuel: fuel.try_into_engine(items)?,
                star: star.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::FireworkStar {
                dye,
                fuel,
                trail,
                twinkle,
                shapes,
                result,
            } => Engine::FireworkStar {
                dye: dye.try_into_engine(items)?,
                fuel: fuel.try_into_engine(items)?,
                trail: trail.try_into_engine(items)?,
                twinkle: twinkle.try_into_engine(items)?,
                shapes: shapes.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::FireworkStarFade {
                dye,
                target,
                result,
            } => Engine::FireworkStarFade {
                dye: dye.try_into_engine(items)?,
                target: target.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::MapExtending {
                map,
                material,
                result,
            } => Engine::MapExtending {
                map: map.try_into_engine(items)?,
                material: material.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::DecoratedPot {
                back,
                left,
                right,
                front,
                result,
            } => Engine::DecoratedPot {
                back: back.try_into_engine(items)?,
                left: left.try_into_engine(items)?,
                right: right.try_into_engine(items)?,
                front: front.try_into_engine(items)?,
                result: result.try_into_engine(items)?,
            },
            Self::RepairItem => Engine::RepairItem,
            // A rule kind this game has no crafting of.
            _ => return Err(StackWriteError::Unavailable),
        })
    }
}
impl TryIntoEngine for mod_api::Recipe {
    type Engine = horizon_client::crafting::RecipeSnapshot;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        Ok(horizon_client::crafting::RecipeSnapshot {
            id: self.id.clone(),
            kind: self.kind.clone(),
            json: self.json.clone(),
            group: self.group.clone(),
            ingredients: self.ingredients.try_into_engine(items)?,
            results: self.results.try_into_engine(items)?,
            cooking_time: self.cooking_time,
            experience: self.experience,
            rule: self.rule.try_into_engine(items)?,
        })
    }
}

impl TryIntoApi for horizon_client::stations::AnvilResult {
    type Api = mod_api::item::stations::AnvilResult;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::item::stations::AnvilResult {
            result: self.result.try_into_api()?,
            cost: self.cost,
            repair_item_count_cost: self.repair_item_count_cost,
            only_renaming: self.only_renaming,
        })
    }
}
impl TryIntoEngine for mod_api::item::stations::AnvilResult {
    type Engine = horizon_client::stations::AnvilResult;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        Ok(horizon_client::stations::AnvilResult {
            result: self.result.try_into_engine(items)?,
            cost: self.cost,
            repair_item_count_cost: self.repair_item_count_cost,
            only_renaming: self.only_renaming,
        })
    }
}
impl TryIntoApi for horizon_client::menu::AnvilCraft {
    type Api = mod_api::item::menu::AnvilCraft;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::item::menu::AnvilCraft {
            left: self.left.try_into_api()?,
            right: self.right.try_into_api()?,
            output: self.output.try_into_api()?,
            xp_cost: self.xp_cost,
        })
    }
}
impl TryIntoEngine for mod_api::item::menu::AnvilCraft {
    type Engine = horizon_client::menu::AnvilCraft;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        Ok(horizon_client::menu::AnvilCraft {
            left: self.left.try_into_engine(items)?,
            right: self.right.try_into_engine(items)?,
            output: self.output.try_into_engine(items)?,
            xp_cost: self.xp_cost,
        })
    }
}
impl TryIntoApi for horizon_client::menu::GrindstonePlace {
    type Api = mod_api::item::menu::GrindstonePlace;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::item::menu::GrindstonePlace {
            top: self.top.try_into_api()?,
            bottom: self.bottom.try_into_api()?,
            vanilla_output: self.vanilla_output.try_into_api()?,
            output: self.output.try_into_api()?,
            xp: self.xp,
        })
    }
}
impl TryIntoEngine for mod_api::item::menu::GrindstonePlace {
    type Engine = horizon_client::menu::GrindstonePlace;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        Ok(horizon_client::menu::GrindstonePlace {
            top: self.top.try_into_engine(items)?,
            bottom: self.bottom.try_into_engine(items)?,
            vanilla_output: self.vanilla_output.try_into_engine(items)?,
            output: self.output.try_into_engine(items)?,
            xp: self.xp,
        })
    }
}
impl TryIntoApi for horizon_client::menu::GrindstoneTake {
    type Api = mod_api::item::menu::GrindstoneTake;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::item::menu::GrindstoneTake {
            top: self.top.try_into_api()?,
            bottom: self.bottom.try_into_api()?,
            xp: self.xp,
            new_top: self.new_top.try_into_api()?,
            new_bottom: self.new_bottom.try_into_api()?,
        })
    }
}
impl TryIntoEngine for mod_api::item::menu::GrindstoneTake {
    type Engine = horizon_client::menu::GrindstoneTake;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        Ok(horizon_client::menu::GrindstoneTake {
            top: self.top.try_into_engine(items)?,
            bottom: self.bottom.try_into_engine(items)?,
            xp: self.xp,
            new_top: self.new_top.try_into_engine(items)?,
            new_bottom: self.new_bottom.try_into_engine(items)?,
        })
    }
}

impl TryIntoApi for horizon_client::menu::AnvilUpdate {
    type Api = mod_api::item::menu::AnvilUpdate;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // `AnvilUpdate::new` clones the vanilla result into both
        // `vanilla.output` and the starting `output`, but the output
        // is overwritten just below with the engine's own and the
        // converted original is dropped with the temporary
        // `AnvilResult`, so both clones (nested provenance included)
        // were built only to be discarded. Hand `new` no result and
        // move the converted vanilla output in afterwards instead.
        let vanilla_output = self.vanilla.output.try_into_api()?;
        let vanilla = mod_api::item::stations::AnvilResult {
            result: None,
            cost: self.vanilla.xp_cost,
            repair_item_count_cost: self.vanilla.material_cost.max(0) as u32,
            only_renaming: false,
        };
        let mut result = mod_api::item::menu::AnvilUpdate::new(
            self.left.try_into_api()?,
            self.right.try_into_api()?,
            self.name.clone(),
            &vanilla,
        );
        result.vanilla.output = vanilla_output;
        result.output = self.output.try_into_api()?;
        result.xp_cost = self.xp_cost;
        result.material_cost = self.material_cost;
        // `AnvilUpdate::new` above rebuilds the vanilla record from an
        // `AnvilResult`, whose `repair_item_count_cost` is `u32`: the
        // `.max(0)` clamp feeding it silently turned a negative engine
        // vanilla material cost into 0, while the engine-direction
        // conversion (and the top-level `material_cost` just above)
        // preserves the signed value. Restore it field-for-field.
        result.vanilla.material_cost = self.vanilla.material_cost;
        Ok(result)
    }
}

impl TryIntoEngine for mod_api::item::menu::AnvilUpdate {
    type Engine = horizon_client::menu::AnvilUpdate;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        Ok(horizon_client::menu::AnvilUpdate {
            left: self.left.try_into_engine(items)?,
            right: self.right.try_into_engine(items)?,
            name: self.name.clone(),
            vanilla: horizon_client::menu::AnvilVanilla {
                output: self.vanilla.output.try_into_engine(items)?,
                xp_cost: self.vanilla.xp_cost,
                material_cost: self.vanilla.material_cost,
            },
            output: self.output.try_into_engine(items)?,
            xp_cost: self.xp_cost,
            material_cost: self.material_cost,
        })
    }
}
// Both directions convert the fallible items before cloning the
// infallible nbt/data: struct-literal fields evaluate in written
// order, so a refused item discarded the nbt clone (a whole block
// entity compound) built ahead of it.
impl TryIntoApi for horizon_client::containers::ModBlockEntityFields {
    type Api = mod_api::item::containers::ModBlockEntityFields;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        let items = self.items.try_into_api()?;
        Ok(mod_api::item::containers::ModBlockEntityFields {
            nbt: self.nbt.clone(),
            items,
            data: self.data.clone(),
        })
    }
}
impl TryIntoEngine for mod_api::item::containers::ModBlockEntityFields {
    type Engine = horizon_client::containers::ModBlockEntityFields;
    type Error = StackWriteError;
    fn try_into_engine(&self, items: &Items) -> Result<Self::Engine, Self::Error> {
        let converted_items = self.items.try_into_engine(items)?;
        Ok(horizon_client::containers::ModBlockEntityFields {
            nbt: self.nbt.clone(),
            items: converted_items,
            data: self.data.clone(),
        })
    }
}
impl TryIntoApi for horizon_client::containers::ModBlockEntity {
    type Api = mod_api::ModBlockEntity;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        // Fields first, as above: arguments evaluate in written
        // order, so a refused field discarded the id clone.
        let fields = (**self).try_into_api()?;
        Ok(mod_api::ModBlockEntity::from_snapshot(
            self.id().to_owned(),
            fields,
            mod_api::item::containers::ModRevision::from_snapshot(
                self.revision().identity(),
                self.revision().changes(),
            ),
        ))
    }
}

impl TryIntoApi for horizon_client_core::suggestion::Suggestion {
    type Api = mod_api::Suggestion;
    type Error = std::convert::Infallible;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        let mut value = mod_api::Suggestion::new(self.range, self.text.clone());
        value.tooltip.clone_from(&self.tooltip);
        value.int_value = self.int_value;
        Ok(value)
    }
}
impl<C: ?Sized> TryIntoEngine<C> for mod_api::Suggestion {
    type Engine = horizon_client_core::suggestion::Suggestion;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        Ok(Self::Engine {
            range: self.range,
            text: self.text.clone(),
            tooltip: self.tooltip.clone(),
            int_value: self.int_value,
        })
    }
}
// Registration declarations do not need a live item registry.
// Mirror of the engine-direction impl below: a registered block-entity
// type reads back as the declaration that registered it, field for
// field, so declaration listings do not rebuild it by hand.
impl TryIntoApi for horizon_mod_package::content::BlockEntityType {
    type Api = mod_api::BlockEntityTypeDecl;
    type Error = std::convert::Infallible;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::BlockEntityTypeDecl::new(
            self.id.clone(),
            self.blocks.clone(),
        ))
    }
}
impl<C: ?Sized> TryIntoEngine<C> for mod_api::BlockEntityTypeDecl {
    type Engine = horizon_mod_package::content::BlockEntityType;
    type Error = std::convert::Infallible;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        Ok(Self::Engine {
            id: self.id.clone(),
            blocks: self.blocks.clone(),
        })
    }
}
impl TryIntoApi for horizon_world::level::PlacementContext {
    type Api = mod_api::PlacementContext;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        let item = if self.item.is_empty() {
            None
        } else {
            Some(mod_api::__private::item_key(&self.item).ok_or(StackReadError::UnknownItem)?)
        };
        let mut snapshot = mod_api::PlacementContext::new(self.pos, self.face, item);
        snapshot.hit_pos = self.hit_pos;
        snapshot.hit = [self.hit.x, self.hit.y, self.hit.z];
        snapshot.inside = self.inside;
        snapshot.yaw = self.yaw;
        snapshot.pitch = self.pitch;
        snapshot.sneaking = self.sneaking;
        snapshot.replace_clicked = self.replace_clicked;
        Ok(snapshot)
    }
}

// Mirror of the API-direction impl above: a mod-supplied placement
// snapshot converts back to the engine context field for field, so a
// placement a mod adjusts re-enters `getStateForPlacement` instead of
// being rebuilt by hand at the caller. The held item is the one
// registry identity: `None` is the engine's empty hand (empty name,
// exactly what the API direction reads back as `None`), and a key
// with no interned id is refused rather than placed as a nameless
// item. An empty id is refused too, exactly as `stack_value` above
// refuses it: the shim interns any id, so `Some("")` would otherwise
// re-enter as the engine's empty-hand name and read back as `None`,
// silently turning a held item into no item. No item registry is
// needed beyond that identity check.
impl<C: ?Sized> TryIntoEngine<C> for mod_api::PlacementContext {
    type Engine = horizon_world::level::PlacementContext;
    type Error = StackWriteError;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        let item = match self.item {
            None => String::new(),
            Some(key) => mod_api::__private::item_key_id(key)
                .filter(|id| !id.is_empty())
                .ok_or(StackWriteError::UnknownItem)?
                .to_owned(),
        };
        Ok(horizon_world::level::PlacementContext {
            pos: self.pos,
            hit_pos: self.hit_pos,
            face: self.face,
            hit: horizon_core::geometry::Vec3 {
                x: self.hit[0],
                y: self.hit[1],
                z: self.hit[2],
            },
            inside: self.inside,
            yaw: self.yaw,
            pitch: self.pitch,
            sneaking: self.sneaking,
            item,
            replace_clicked: self.replace_clicked,
        })
    }
}

impl TryIntoApi for horizon_client_core::gamerules::Value {
    type Api = mod_api::GameRuleValue;
    type Error = StackReadError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(match *self {
            Self::Bool(value) => mod_api::GameRuleValue::Bool(value),
            Self::Int(value) => mod_api::GameRuleValue::Int(value),
        })
    }
}

impl<C: ?Sized> TryIntoEngine<C> for mod_api::GameRuleValue {
    type Engine = horizon_client_core::gamerules::Value;
    type Error = ();
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        match *self {
            Self::Bool(value) => Ok(Self::Engine::Bool(value)),
            Self::Int(value) => Ok(Self::Engine::Int(value)),
            // A kind this game has no rule of.
            _ => Err(()),
        }
    }
}

impl TryIntoApi for horizon_client::boss_overlay::ModBar {
    type Api = mod_api::ClientBossBar;
    type Error = mod_api::text::TextFormError;

    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        Ok(mod_api::ClientBossBar {
            uuid: self.uuid,
            name: self.name.try_into_api()?,
            // Vanilla `BossEvent.setProgress` clamps the fill to
            // 0..=1 (as `ModBar::new`/`set_progress` do); both records
            // document that range, so a raw struct literal on either
            // side must not carry an out-of-range fill across.
            // `max`/`min`, not `clamp`: `clamp` propagates NaN, so a
            // NaN fill crossed the boundary still outside 0..=1,
            // while `max` ignores NaN and lands it on the empty bar.
            progress: self.progress.max(0.0).min(1.0),
            color: self.color,
            overlay: self.overlay,
            darken_screen: self.darken_screen,
            play_boss_music: self.play_boss_music,
            create_world_fog: self.create_world_fog,
        })
    }
}

// Mirror of the API-direction impl above: a mod-supplied boss bar
// converts back to the engine record field for field; only the title
// text conversion can fail, and no item registry is needed.
impl<C: ?Sized> TryIntoEngine<C> for mod_api::ClientBossBar {
    type Engine = horizon_client::boss_overlay::ModBar;
    type Error = mod_api::text::TextFormError;
    fn try_into_engine(&self, context: &C) -> Result<Self::Engine, Self::Error> {
        Ok(Self::Engine {
            uuid: self.uuid,
            name: self.name.try_into_engine(context)?,
            // Vanilla `BossEvent.setProgress` clamps the fill to
            // 0..=1 (as `ModBar::new`/`set_progress` do); both records
            // document that range, so a raw struct literal on either
            // side must not carry an out-of-range fill across.
            // `max`/`min`, not `clamp`, exactly as in the API
            // direction above: a NaN fill lands on the empty bar
            // instead of crossing still outside 0..=1.
            progress: self.progress.max(0.0).min(1.0),
            color: self.color,
            overlay: self.overlay,
            darken_screen: self.darken_screen,
            play_boss_music: self.play_boss_music,
            create_world_fog: self.create_world_fog,
        })
    }
}

impl TryIntoApi for horizon_world::chunk::BlockState {
    type Api = mod_api::BlockState;
    type Error = mod_api::BlockStateError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        let block = mod_api::__private::block_key(&self.name)
            .ok_or(mod_api::BlockStateError::UnknownBlock)?;
        // Table before properties, keeping UnknownBlock ahead of
        // Unavailable: with no definitions installed, cloning every
        // property name/value into the vec was discarded work.
        let table = block_metadata_table()?;
        let properties: Vec<_> = self
            .properties
            .iter()
            .map(|(name, value)| mod_api::StateConstraint::new(name.clone(), value.clone()))
            .collect();
        mod_api::BlockState::of(table, block, &properties)
    }
}

// Mirror of the API-direction impl above: a mod-supplied block state
// converts back to the chunk state field for field, so a state a
// mod picks re-enters the world instead of being rebuilt by hand at
// the caller. The block name is the key's interned id (an empty id
// is no block, exactly as `stack_value` refuses an empty item id),
// and the properties are read through the same metadata table the
// API direction validates against, in name order. This is a named
// function, not a `TryIntoEngine` impl: that trait's single impl for
// `mod_api::BlockState` lives in `block_state.rs` and yields the
// numeric `BlockStateId` the sibling conversions bound on, and Rust
// allows only one impl per type (E0119).
#[allow(dead_code)] // awaiting a chunk-state caller; see above
fn block_state_into_chunk(
    state: &mod_api::BlockState,
) -> Result<horizon_world::chunk::BlockState, mod_api::BlockStateError> {
    let name = state
        .block()
        .id()
        .filter(|id| !id.is_empty())
        .ok_or(mod_api::BlockStateError::UnknownBlock)?
        .to_owned();
    let mut properties = horizon_world::chunk::BlockProperties::new();
    state.visit_properties(block_metadata_table()?, |property, value| {
        let _ = properties.insert(property.to_owned(), value.to_owned());
    })?;
    Ok(horizon_world::chunk::BlockState { name, properties })
}

fn block_metadata_table()
-> Result<&'static horizon_mod_runtime::block_definitions::Blocks, mod_api::BlockStateError> {
    mod_api::__private::block_definitions().ok_or(mod_api::BlockStateError::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The engine-direction mirrors added for `String`, `Result<T, E>`,
    // and `Arc<[T]>`: each must round-trip the same values the API
    // direction already accepted, including through the generic
    // `Vec`/`Option` impls that compose on top of them.
    #[test]
    fn string_and_containers_convert_into_engine() {
        let name = String::from("minecraft:stone");
        assert_eq!(name.try_into_engine(&()).unwrap(), name);
        let names = vec![String::from("a"), String::from("b")];
        assert_eq!(names.try_into_engine(&()).unwrap(), names);
        let maybe: Option<String> = Some(String::from("x"));
        assert_eq!(maybe.try_into_engine(&()).unwrap(), maybe);
    }

    // Scalars need no registry: they convert into the engine under
    // the `()` context too, including through the generic containers.
    #[test]
    fn scalars_convert_into_engine_without_registry() {
        assert_eq!(7u32.try_into_engine(&()).unwrap(), 7);
        assert_eq!((-3i32).try_into_engine(&()).unwrap(), -3);
        assert_eq!(1.5f32.try_into_engine(&()).unwrap(), 1.5);
        assert!(true.try_into_engine(&()).unwrap());
        assert_eq!(().try_into_engine(&()).unwrap(), ());
        let counts = vec![1u32, 2, 3];
        assert_eq!(counts.try_into_engine(&()).unwrap(), counts);
        let maybe: Option<i32> = Some(-1);
        assert_eq!(maybe.try_into_engine(&()).unwrap(), maybe);
        assert_eq!(7u8.try_into_engine(&()).unwrap(), 7);
        assert_eq!((-3i64).try_into_engine(&()).unwrap(), -3);
        assert_eq!(9u64.try_into_api().unwrap(), 9);
        assert_eq!(2.5f64.try_into_engine(&()).unwrap(), 2.5);
        let offsets = vec![1usize, 2, 3];
        assert_eq!(offsets.try_into_engine(&()).unwrap(), offsets);
    }

    // Registry-free records convert into the engine under the `()`
    // context (and through the generic containers) instead of
    // demanding a live `Items` they never read: display context,
    // suggestion, block-entity type declaration, game-rule value.
    #[test]
    fn registry_free_records_convert_into_engine_without_items() {
        use horizon_assets::item_model::DisplayContext;
        assert_eq!(
            mod_api::ItemDisplayContext::Gui
                .try_into_engine(&())
                .unwrap(),
            DisplayContext::Gui
        );
        let suggestion = mod_api::Suggestion::new((1, 4), "stone");
        let engine = suggestion.try_into_engine(&()).unwrap();
        assert_eq!(engine.range, (1, 4));
        assert_eq!(engine.text, "stone");
        let decl = mod_api::BlockEntityTypeDecl::new(
            "mymod:machine".to_owned(),
            vec!["mymod:machine".to_owned()],
        );
        let engine = decl.try_into_engine(&()).unwrap();
        assert_eq!(engine.id, decl.id);
        assert_eq!(engine.blocks, decl.blocks);
        let back = engine.try_into_api().unwrap();
        assert_eq!(back.id, decl.id);
        assert_eq!(back.blocks, decl.blocks);
        assert!(matches!(
            mod_api::GameRuleValue::Int(3).try_into_engine(&()).unwrap(),
            horizon_client_core::gamerules::Value::Int(3)
        ));
        let values = vec![
            mod_api::GameRuleValue::Bool(true),
            mod_api::GameRuleValue::Int(3),
        ];
        assert_eq!(values.try_into_engine(&()).unwrap().len(), 2);
    }

    // Boxed values and the wide scalars (`u128` uuids, `char`)
    // convert in both directions, composing with `Option`/`Vec`
    // like every other container here.
    #[test]
    fn boxed_and_wide_scalars_convert_both_ways() {
        let boxed = Box::new(String::from("minecraft:stone"));
        assert_eq!(boxed.try_into_api().unwrap(), boxed);
        assert_eq!(boxed.try_into_engine(&()).unwrap(), boxed);
        let maybe: Option<Box<u32>> = Some(Box::new(7));
        assert_eq!(maybe.try_into_engine(&()).unwrap(), maybe);
        let uuid: u128 = 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef;
        assert_eq!(uuid.try_into_api().unwrap(), uuid);
        assert_eq!(uuid.try_into_engine(&()).unwrap(), uuid);
        assert_eq!((-5i128).try_into_engine(&()).unwrap(), -5);
        assert_eq!('x'.try_into_api().unwrap(), 'x');
        assert_eq!(vec![uuid].try_into_engine(&()).unwrap(), vec![uuid]);
    }

    // The unsized boxed forms convert in both directions like
    // `Arc<[T]>` / `Arc<str>`: `Box<T>` is `Sized`-only, so a boxed
    // slice or name was the one boxed shape that could not cross.
    // An element error still refuses the whole slice.
    #[test]
    fn boxed_unsized_values_convert_both_ways() {
        let boxed: Box<[String]> =
            vec![String::from("minecraft:stone"), String::from("minecraft:dirt")]
                .into_boxed_slice();
        assert_eq!(boxed.try_into_api().unwrap(), boxed);
        assert_eq!(boxed.try_into_engine(&()).unwrap(), boxed);
        let empty: Box<[u32]> = Vec::new().into_boxed_slice();
        assert!(empty.try_into_api().unwrap().is_empty());
        assert!(empty.try_into_engine(&()).unwrap().is_empty());
        let name: Box<str> = "minecraft:stone".into();
        assert_eq!(name.try_into_api().unwrap(), name);
        assert_eq!(name.try_into_engine(&()).unwrap(), name);
        let names: Vec<Box<str>> = vec!["a".into(), "b".into()];
        assert_eq!(names.try_into_engine(&()).unwrap(), names);
        let nameless: Box<[EngineStack]> = vec![EngineStack {
            item: "".into(),
            count: 1,
            damage: 0,
            extra: None,
            stack_id: StackId::NONE,
        }]
        .into_boxed_slice();
        assert!(matches!(
            nameless.try_into_api(),
            Err(StackReadError::UnknownItem)
        ));
    }

    // Shared single values and shared names convert in both
    // directions, composing with `Option`/`Vec` like `Box` above;
    // only `Arc<[T]>` crossed before.
    #[test]
    fn shared_values_convert_both_ways() {
        let shared = Arc::new(String::from("minecraft:stone"));
        assert_eq!(shared.try_into_api().unwrap(), shared);
        assert_eq!(shared.try_into_engine(&()).unwrap(), shared);
        let maybe: Option<Arc<u32>> = Some(Arc::new(7));
        assert_eq!(maybe.try_into_engine(&()).unwrap(), maybe);
        let name: Arc<str> = "minecraft:stone".into();
        assert_eq!(name.try_into_api().unwrap(), name);
        assert_eq!(name.try_into_engine(&()).unwrap(), name);
        let names: Vec<Arc<str>> = vec!["a".into(), "b".into()];
        assert_eq!(names.try_into_engine(&()).unwrap(), names);
    }

    // Borrowed-or-owned names (`GuiDraw` sprite/texture fields on
    // both sides) convert in both directions like `String`/`Arc<str>`;
    // a borrowed name stays borrowed instead of being forced owned.
    #[test]
    fn cow_names_convert_both_ways() {
        use std::borrow::Cow;
        let borrowed: Cow<'static, str> = Cow::Borrowed("gui/sprites/hud/heart/full");
        assert_eq!(borrowed.try_into_api().unwrap(), borrowed);
        assert!(matches!(
            borrowed.try_into_engine(&()).unwrap(),
            Cow::Borrowed(_)
        ));
        let owned: Cow<'static, str> = Cow::Owned(String::from("minecraft:stone"));
        assert_eq!(owned.try_into_api().unwrap(), owned);
        assert_eq!(owned.try_into_engine(&()).unwrap(), owned);
        let names = vec![borrowed, owned];
        assert_eq!(names.try_into_api().unwrap(), names);
        assert_eq!(names.try_into_engine(&()).unwrap(), names);
    }

    // Keyed records convert in both directions, composing with
    // `Option` like every other container here; only sequences
    // crossed before.
    #[test]
    fn maps_convert_both_ways() {
        let table: std::collections::BTreeMap<String, u32> =
            [("stone".to_owned(), 1), ("dirt".to_owned(), 2)]
                .into_iter()
                .collect();
        assert_eq!(table.try_into_api().unwrap(), table);
        assert_eq!(table.try_into_engine(&()).unwrap(), table);
        let maybe: Option<std::collections::BTreeMap<String, u32>> = Some(table);
        assert_eq!(maybe.try_into_engine(&()).unwrap(), maybe);
        let lookup: std::collections::HashMap<String, i32> =
            [("stone".to_owned(), -1)].into_iter().collect();
        assert_eq!(lookup.try_into_api().unwrap(), lookup);
        assert_eq!(lookup.try_into_engine(&()).unwrap(), lookup);
    }

    // Set records convert in both directions, composing with
    // `Option` like every other container here; only sequences and
    // maps crossed before, so an ingredient's accepted-item set
    // could not.
    #[test]
    fn sets_convert_both_ways() {
        let accepted: std::collections::HashSet<String> =
            [
                "minecraft:oak_planks".to_owned(),
                "minecraft:birch_planks".to_owned(),
            ]
            .into_iter()
                .collect();
        assert_eq!(accepted.try_into_api().unwrap(), accepted);
        assert_eq!(accepted.try_into_engine(&()).unwrap(), accepted);
        let ordered: std::collections::BTreeSet<String> =
            accepted.iter().cloned().collect();
        assert_eq!(ordered.try_into_api().unwrap(), ordered);
        assert_eq!(ordered.try_into_engine(&()).unwrap(), ordered);
        let maybe: Option<std::collections::BTreeSet<u32>> =
            Some([1, 2, 3].into_iter().collect());
        assert_eq!(maybe.try_into_engine(&()).unwrap(), maybe);
    }

    // NBT is shared vocabulary, so tags, Java strings and whole
    // compounds (through the generic `BTreeMap` impl) convert in
    // both directions, composing with `Option` like a template's
    // component patch; only hand-clones crossed before.
    #[test]
    fn nbt_values_convert_both_ways() {
        let compound: Compound = [
            (JavaString::from("minecraft:damage"), Tag::Int(3)),
            (
                JavaString::from("name"),
                Tag::String(JavaString::from("x")),
            ),
        ]
        .into_iter()
        .collect();
        assert_eq!(compound.try_into_api().unwrap(), compound);
        assert_eq!(compound.try_into_engine(&()).unwrap(), compound);
        let patch: Option<Tag> = Some(Tag::Compound(compound));
        assert_eq!(patch.try_into_api().unwrap(), patch);
        assert_eq!(patch.try_into_engine(&()).unwrap(), patch);
        let key = JavaString::from("minecraft:stone");
        assert_eq!(key.try_into_api().unwrap(), key);
        assert_eq!(key.try_into_engine(&()).unwrap(), key);
    }

    // Engine tables are `FxHashMap`/`FxHashSet`: the source hasher
    // must not decide whether a keyed/set field can cross, in either
    // direction.
    #[test]
    fn fx_hashed_containers_convert_both_ways() {
        use horizon_client::fast_hash::{FxHashMap, FxHashSet};
        let table: FxHashMap<String, u32> =
            [("stone".to_owned(), 1)].into_iter().collect();
        assert_eq!(table.try_into_api().unwrap().get("stone"), Some(&1));
        assert_eq!(table.try_into_engine(&()).unwrap().get("stone"), Some(&1));
        let accepted: FxHashSet<String> =
            ["minecraft:stone".to_owned()].into_iter().collect();
        assert!(accepted
            .try_into_api()
            .unwrap()
            .contains("minecraft:stone"));
        assert!(accepted
            .try_into_engine(&())
            .unwrap()
            .contains("minecraft:stone"));
    }

    #[test]
    fn result_and_arc_slice_convert_into_engine() {
        let ok: Result<String, u32> = Ok(String::from("y"));
        assert_eq!(ok.try_into_engine(&()).unwrap(), ok);
        let err: Result<String, u32> = Err(7);
        assert_eq!(err.try_into_engine(&()).unwrap(), err);
        let shared: Arc<[String]> = vec![String::from("p"), String::from("q")].into();
        assert_eq!(shared.try_into_engine(&()).unwrap(), shared);
    }

    // The display-context mirror: every engine context converts to the
    // API variant of the same name, in `ALL` order, so no variant is
    // silently remapped; the return direction needs no registry either.
    #[test]
    fn display_context_converts_to_same_named_api_variant() {
        use horizon_assets::item_model::DisplayContext;
        use mod_api::ItemDisplayContext as Api;
        let converted: Vec<Api> = DisplayContext::ALL
            .iter()
            .map(|context| context.try_into_api().unwrap())
            .collect();
        assert_eq!(
            converted,
            [
                Api::None,
                Api::ThirdPersonLeftHand,
                Api::ThirdPersonRightHand,
                Api::FirstPersonLeftHand,
                Api::FirstPersonRightHand,
                Api::Head,
                Api::Gui,
                Api::Ground,
                Api::Fixed,
                Api::OnShelf,
            ]
        );
    }

    // Every read error maps to its write-error counterpart, including
    // the component reason carried through unchanged.
    #[test]
    fn stack_read_error_maps_to_write_error() {
        assert!(matches!(
            StackReadError::UnknownItem.into_write_error(),
            StackWriteError::UnknownItem
        ));
        assert!(matches!(
            StackReadError::Empty.into_write_error(),
            StackWriteError::EmptyEngineStack
        ));
        assert!(matches!(
            StackReadError::InvalidComponents(mod_api::StackError::InvalidDamage)
                .into_write_error(),
            StackWriteError::InvalidComponents {
                reason: mod_api::StackError::InvalidDamage
            }
        ));
    }

    // The vanilla material cost is signed on both sides; routing it
    // through `AnvilResult`'s `u32` repair count must not clamp a
    // negative value to 0.
    #[test]
    fn anvil_update_preserves_negative_vanilla_material_cost() {
        let left = EngineStack {
            item: "minecraft:stone".into(),
            count: 1,
            damage: 0,
            extra: None,
            stack_id: StackId::NONE,
        };
        let update = horizon_client::menu::AnvilUpdate {
            left,
            right: None,
            name: None,
            vanilla: horizon_client::menu::AnvilVanilla {
                output: None,
                xp_cost: -1,
                material_cost: -2,
            },
            output: None,
            xp_cost: -1,
            material_cost: -2,
        };
        let api = update.try_into_api().unwrap();
        assert_eq!(api.vanilla.material_cost, -2);
        assert_eq!(api.vanilla.xp_cost, -1);
        assert_eq!(api.material_cost, -2);
    }

    // The vanilla output and the (possibly mod-adjusted) output are
    // different stacks: seeding `AnvilUpdate::new` without a result
    // to avoid its discarded clone must not drop or merge either.
    #[test]
    fn anvil_update_preserves_distinct_vanilla_and_output() {
        let stack = |item: &str, count: u32| EngineStack {
            item: item.into(),
            count,
            damage: 0,
            extra: None,
            stack_id: StackId::NONE,
        };
        let update = horizon_client::menu::AnvilUpdate {
            left: stack("minecraft:stone", 1),
            right: None,
            name: Some("renamed".to_owned()),
            vanilla: horizon_client::menu::AnvilVanilla {
                output: Some(stack("minecraft:dirt", 2)),
                xp_cost: 3,
                material_cost: 1,
            },
            output: Some(stack("minecraft:gravel", 1)),
            xp_cost: 5,
            material_cost: 2,
        };
        let api = update.try_into_api().unwrap();
        let vanilla = api.vanilla.output.as_ref().unwrap();
        assert_eq!(vanilla.count(), 2);
        assert_eq!(&*stack_value(vanilla).unwrap().item, "minecraft:dirt");
        let output = api.output.as_ref().unwrap();
        assert_eq!(output.count(), 1);
        assert_eq!(&*stack_value(output).unwrap().item, "minecraft:gravel");
        assert_eq!(api.vanilla.xp_cost, 3);
        assert_eq!(api.vanilla.material_cost, 1);
        assert_eq!(api.xp_cost, 5);
        assert_eq!(api.material_cost, 2);
        assert_eq!(api.name.as_deref(), Some("renamed"));
    }

    // The boss-bar mirror: scalar fields survive engine -> API -> engine.
    #[test]
    fn boss_bar_round_trips_scalar_fields() {
        let bar = horizon_client::boss_overlay::ModBar {
            uuid: 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef,
            name: horizon_client::text::Text::literal("Ender Dragon"),
            progress: 0.25,
            color: mod_api::BossBarColor::Purple,
            overlay: mod_api::BossBarOverlay::Notched10,
            darken_screen: true,
            play_boss_music: false,
            create_world_fog: true,
        };
        let back = bar
            .try_into_api()
            .unwrap()
            .try_into_engine(&())
            .unwrap();
        assert_eq!(back.uuid, bar.uuid);
        assert_eq!(back.progress, bar.progress);
        assert_eq!(back.color, bar.color);
        assert_eq!(back.overlay, bar.overlay);
        assert_eq!(back.darken_screen, bar.darken_screen);
        assert_eq!(back.play_boss_music, bar.play_boss_music);
        assert_eq!(back.create_world_fog, bar.create_world_fog);

        // An out-of-range fill is clamped at the boundary in both
        // directions, as vanilla `BossEvent.setProgress` clamps it;
        // the struct literals above bypass `ModBar::new`'s clamp.
        let mut over = bar.clone();
        over.progress = 1.5;
        let mut api = over.try_into_api().unwrap();
        assert_eq!(api.progress, 1.0);
        api.progress = -0.5;
        assert_eq!(api.try_into_engine(&()).unwrap().progress, 0.0);

        // A NaN fill is outside the documented 0..=1 too, but
        // `f32::clamp` propagates NaN, so it used to cross both
        // directions unchanged; it now lands on the empty bar,
        // and the infinities clamp to the ends like any
        // out-of-range fill.
        over.progress = f32::NAN;
        let mut api = over.try_into_api().unwrap();
        assert_eq!(api.progress, 0.0);
        api.progress = f32::NAN;
        assert_eq!(api.try_into_engine(&()).unwrap().progress, 0.0);
        over.progress = f32::INFINITY;
        assert_eq!(over.try_into_api().unwrap().progress, 1.0);
        api.progress = f32::NEG_INFINITY;
        assert_eq!(api.try_into_engine(&()).unwrap().progress, 0.0);
    }

    // The recipe mirrors: template and trim pattern round-trip
    // engine -> API -> engine field for field (neither needs a
    // registry, so both convert under the `()` context).
    #[test]
    fn recipe_template_and_trim_pattern_round_trip() {
        let template = horizon_client::crafting::RecipeTemplate::new(
            Some("minecraft:netherite_sword".to_owned()),
            1,
            None,
        );
        let back = template
            .try_into_api()
            .unwrap()
            .try_into_engine(&())
            .unwrap();
        assert_eq!(back.item, template.item);
        assert_eq!(back.count, template.count);
        assert_eq!(back.components, template.components);

        let pattern = horizon_client::crafting::RecipeTrimPattern::Reference(
            "minecraft:coast".to_owned(),
        );
        let back = pattern.try_into_api().unwrap().try_into_engine(&()).unwrap();
        assert!(matches!(
            back,
            horizon_client::crafting::RecipeTrimPattern::Reference(id)
                if id == "minecraft:coast"
        ));
    }

    // The placement mirror: every field survives engine -> API ->
    // engine, the held item by registry name; an empty hand is the
    // engine's empty name and reads back as `None`.
    #[test]
    fn placement_context_round_trips() {
        use horizon_core::geometry::{Direction, Vec3};
        use horizon_core::position::BlockPos;
        let engine = horizon_world::level::PlacementContext {
            pos: BlockPos::new(3, 64, -5),
            hit_pos: BlockPos::new(3, 63, -5),
            face: Direction::Up,
            hit: Vec3 {
                x: 3.25,
                y: 64.0,
                z: -4.5,
            },
            inside: true,
            yaw: 123.5,
            pitch: -30.25,
            sneaking: true,
            item: "minecraft:oak_stairs".to_owned(),
            replace_clicked: true,
        };
        let back = engine
            .try_into_api()
            .unwrap()
            .try_into_engine(&())
            .unwrap();
        assert_eq!(back.pos, engine.pos);
        assert_eq!(back.hit_pos, engine.hit_pos);
        assert_eq!(back.face, engine.face);
        assert_eq!(back.hit, engine.hit);
        assert_eq!(back.inside, engine.inside);
        assert_eq!(back.yaw, engine.yaw);
        assert_eq!(back.pitch, engine.pitch);
        assert_eq!(back.sneaking, engine.sneaking);
        assert_eq!(back.item, engine.item);
        assert_eq!(back.replace_clicked, engine.replace_clicked);

        let empty = horizon_world::level::PlacementContext {
            item: String::new(),
            ..engine
        };
        let api = empty.try_into_api().unwrap();
        assert_eq!(api.item, None);
        assert_eq!(api.try_into_engine(&()).unwrap().item, "");

        // A held item whose id is empty is not an empty hand: the
        // shim interns "", so without the guard it re-entered as
        // the empty-hand name and read back as `None`.
        let mut nameless = api;
        nameless.item = mod_api::__private::item_key("");
        assert!(matches!(
            nameless.try_into_engine(&()),
            Err(StackWriteError::UnknownItem)
        ));
    }

    // The live Bedrock slice: an engine stack converts to the API
    // record `src/crafting.rs` stores in `mod_api::Recipe` results,
    // and `stack_value` reads that record back to the engine stack a
    // craft yields — item, count and damage survive both directions.
    #[test]
    fn engine_stack_round_trips_through_api_record() {
        let engine = EngineStack {
            item: "minecraft:netherite_sword".into(),
            count: 3,
            damage: 7,
            extra: None,
            stack_id: StackId::NONE,
        };
        let record = engine.try_into_api().unwrap();
        assert_eq!(record.count(), 3);
        let back = stack_value(&record).unwrap();
        assert_eq!(&*back.item, "minecraft:netherite_sword");
        assert_eq!(back.count, 3);
        assert_eq!(back.damage, 7);
    }

    // The smithing result template: item, count and the component
    // patch (here damage) all reach the engine stack; a keep-input
    // template and a zero count are refused, not defaulted.
    #[test]
    fn template_stack_carries_item_count_and_patch() {
        let patch: Compound = [(
            JavaString::from("minecraft:damage"),
            Tag::Int(3),
        )]
        .into_iter()
        .collect();
        let template = mod_api::RecipeTemplate::new(
            Some("minecraft:netherite_sword".to_owned()),
            1,
            Some(Tag::Compound(patch)),
        );
        let stack = template_stack(&template).unwrap();
        assert_eq!(&*stack.item, "minecraft:netherite_sword");
        assert_eq!(stack.count, 1);
        assert_eq!(stack.damage, 3);

        let keep_input = mod_api::RecipeTemplate::new(None, 1, None);
        assert!(matches!(
            template_stack(&keep_input),
            Err(StackWriteError::Unavailable)
        ));
        let zero = mod_api::RecipeTemplate::new(
            Some("minecraft:netherite_sword".to_owned()),
            0,
            None,
        );
        assert!(matches!(
            template_stack(&zero),
            Err(StackWriteError::EmptyEngineStack)
        ));

        // An empty replacement id is not an item: the shim interns
        // it, so without the guard in `stack_value` this yielded a
        // nameless engine stack instead of refusing.
        let empty_item = mod_api::RecipeTemplate::new(Some(String::new()), 1, None);
        assert!(matches!(
            template_stack(&empty_item),
            Err(StackWriteError::UnknownItem)
        ));
    }

    // An empty item id is no item in the engine -> API direction
    // too: the shim interns "", so both stack conversions used to
    // mint a nameless API record that `stack_value` refuses.
    #[test]
    fn empty_item_id_refused_into_api() {
        let engine = EngineStack {
            item: "".into(),
            count: 1,
            damage: 0,
            extra: None,
            stack_id: StackId::NONE,
        };
        assert!(matches!(
            engine.try_into_api(),
            Err(StackReadError::UnknownItem)
        ));
        let view = horizon_assets::item_model::StackView::new("", 1);
        assert!(matches!(
            view.try_into_api(),
            Err(StackReadError::UnknownItem)
        ));
        let named = horizon_assets::item_model::StackView::new("minecraft:stone", 2);
        assert_eq!(named.try_into_api().unwrap().count(), 2);
    }

    // Resolving the item before building the patch compound must
    // not change which refusal a bad view gets: an empty id is
    // UnknownItem even at zero count, a named zero-count view is
    // Empty even carrying a patch, and a named view with a patch
    // still converts with the patch applied.
    #[test]
    fn stack_view_refusal_precedence_unchanged_by_patch() {
        let nameless = horizon_assets::item_model::StackView::new("", 0);
        assert!(matches!(
            nameless.try_into_api(),
            Err(StackReadError::UnknownItem)
        ));
        let mut empty = horizon_assets::item_model::StackView::new("minecraft:stone", 0);
        empty.patch.insert("minecraft:damage".to_owned(), None);
        assert!(matches!(
            empty.try_into_api(),
            Err(StackReadError::Empty)
        ));
        let mut patched = horizon_assets::item_model::StackView::new("minecraft:stone", 1);
        patched.patch.insert("minecraft:damage".to_owned(), None);
        let converted = patched.try_into_api().unwrap();
        assert_eq!(converted.count(), 1);
        assert!(
            converted
                .components()
                .unwrap()
                .as_nbt()
                .contains_key(&JavaString::from("!minecraft:damage"))
        );
    }

    // An empty component patch is skipped instead of applied: on
    // the fresh stack both conversions build, `set_components`
    // with an empty compound changed nothing but still allocated
    // its damage/removal lookup keys. A nonempty patch (here a
    // removal entry) still applies, and a non-compound template
    // patch is still refused rather than skipped as empty.
    #[test]
    fn empty_component_patch_is_skipped_not_applied() {
        let mut plain = horizon_assets::item_model::StackView::new("minecraft:stone", 2);
        plain.bundle_selected = 1;
        let converted = plain.try_into_api().unwrap();
        assert_eq!(converted.count(), 2);
        assert!(converted.components().is_none());
        assert_eq!(converted.bundle_selected(), 1);

        let mut removal = horizon_assets::item_model::StackView::new("minecraft:stone", 1);
        removal
            .patch
            .insert("minecraft:damage".to_owned(), None);
        let converted = removal.try_into_api().unwrap();
        let components = converted.components().unwrap();
        assert!(
            components
                .as_nbt()
                .contains_key(&JavaString::from("!minecraft:damage"))
        );

        let empty_patch = mod_api::RecipeTemplate::new(
            Some("minecraft:stone".to_owned()),
            3,
            Some(Tag::Compound(Compound::new())),
        );
        let stack = template_stack(&empty_patch).unwrap();
        assert_eq!(&*stack.item, "minecraft:stone");
        assert_eq!(stack.count, 3);
        assert_eq!(stack.damage, 0);

        let non_compound = mod_api::RecipeTemplate::new(
            Some("minecraft:stone".to_owned()),
            1,
            Some(Tag::Int(1)),
        );
        assert!(matches!(
            template_stack(&non_compound),
            Err(StackWriteError::Unavailable)
        ));
    }

    // Pairs convert back into the engine generically, as they already
    // converted into the API: a name/count pair, a sequence of pairs
    // and an optional pair all cross, and the `(Text, Text)` pair the
    // old hand-written impl covered still round-trips through the
    // generic impl (both elements fail with `TextFormError`).
    #[test]
    fn pairs_convert_into_engine_generically() {
        let pair = (String::from("minecraft:stone"), 3u32);
        assert_eq!(pair.try_into_engine(&()).unwrap(), pair);
        assert_eq!(pair.try_into_api().unwrap(), pair);
        let pairs = vec![(String::from("a"), -1i32), (String::from("b"), 2)];
        assert_eq!(pairs.try_into_engine(&()).unwrap(), pairs);
        let maybe: Option<(u32, u32)> = Some((1, 4));
        assert_eq!(maybe.try_into_engine(&()).unwrap(), maybe);
        let texts = (
            horizon_client::text::Text::literal("left"),
            horizon_client::text::Text::literal("right"),
        );
        let back = texts
            .try_into_api()
            .unwrap()
            .try_into_engine(&())
            .unwrap();
        assert_eq!(back, texts);
    }

    // Container conversions pre-size their output from the source
    // length instead of collecting a `Result` iterator, which
    // extends one element at a time and reallocates/rehashes as a
    // long record list or table grows.
    #[test]
    fn container_conversions_pre_size_output() {
        let values: Vec<u32> = (0..128).collect();
        let api = values.try_into_api().unwrap();
        assert_eq!(api, values);
        assert!(api.capacity() >= values.len());
        let engine = values.try_into_engine(&()).unwrap();
        assert_eq!(engine, values);
        assert!(engine.capacity() >= values.len());

        let table: std::collections::HashMap<u32, u32> =
            (0..128).map(|value| (value, value * 2)).collect();
        let api = table.try_into_api().unwrap();
        assert_eq!(api, table);
        assert!(api.capacity() >= table.len());
        let engine = table.try_into_engine(&()).unwrap();
        assert_eq!(engine, table);
        assert!(engine.capacity() >= table.len());

        let set: std::collections::HashSet<u32> = (0..128).collect();
        let api = set.try_into_api().unwrap();
        assert_eq!(api, set);
        assert!(api.capacity() >= set.len());
        let engine = set.try_into_engine(&()).unwrap();
        assert_eq!(engine, set);
        assert!(engine.capacity() >= set.len());
    }

    // Positional provenance ids attach only when the child stacks
    // survived decoding intact. A charged projectile whose count is
    // outside the template codec's 1..=99 re-reads as count 1: the
    // child count is unchanged, so the size check alone passed and
    // the replaced stack inherited the original's id, because the
    // unchanged-children check named only container/bundle contents
    // while `visit_provenance` also walks charged projectiles (and
    // pot decorations). An intact charged stack still gets its id.
    #[test]
    fn lossy_charged_projectile_does_not_inherit_provenance_id() {
        let crossbow = |charged_count: i32| {
            let key = mod_api::__private::item_key("minecraft:crossbow").unwrap();
            let mut stack = ApiStack::new(key, 1).unwrap();
            let charged: Compound = [
                (
                    JavaString::from("id"),
                    Tag::String(JavaString::from("minecraft:arrow")),
                ),
                (JavaString::from("count"), Tag::Int(charged_count)),
            ]
            .into_iter()
            .collect();
            let patch: Compound = [(
                JavaString::from("minecraft:charged_projectiles"),
                Tag::List(vec![Tag::Compound(charged)]),
            )]
            .into_iter()
            .collect();
            stack.set_components(patch).unwrap();
            mod_api::__private::set_item_stack_provenance(
                &mut stack,
                vec![StackId::from_raw(7)],
                false,
            );
            let engine = stack_value(&stack).unwrap();
            let mut ids = Vec::new();
            engine.visit_provenance(&mut |id| ids.push(id.raw()));
            ids
        };
        assert_eq!(crossbow(2), [0, 7]);
        assert_eq!(crossbow(100), [0, 0]);
    }

    // A nested list whose length does not match the decoded child
    // count attaches no ids, in either direction: more ids than
    // children (one charged arrow, two ids) and ids with no
    // children at all (a plain stack carrying a stale list). The
    // size check also gates the re-encode behind it, so neither
    // case rebuilds the component tags only to discard them.
    #[test]
    fn nested_count_mismatch_attaches_no_provenance_ids() {
        let ids_of = |stack: &ApiStack| {
            let engine = stack_value(stack).unwrap();
            let mut ids = Vec::new();
            engine.visit_provenance(&mut |id| ids.push(id.raw()));
            ids
        };
        let key = mod_api::__private::item_key("minecraft:crossbow").unwrap();
        let mut crossbow = ApiStack::new(key, 1).unwrap();
        let charged: Compound = [
            (
                JavaString::from("id"),
                Tag::String(JavaString::from("minecraft:arrow")),
            ),
            (JavaString::from("count"), Tag::Int(2)),
        ]
        .into_iter()
        .collect();
        let patch: Compound = [(
            JavaString::from("minecraft:charged_projectiles"),
            Tag::List(vec![Tag::Compound(charged)]),
        )]
        .into_iter()
        .collect();
        crossbow.set_components(patch).unwrap();
        mod_api::__private::set_item_stack_provenance(
            &mut crossbow,
            vec![StackId::from_raw(7), StackId::from_raw(9)],
            false,
        );
        assert_eq!(ids_of(&crossbow), [0, 0]);

        let key = mod_api::__private::item_key("minecraft:stone").unwrap();
        let mut plain = ApiStack::new(key, 1).unwrap();
        mod_api::__private::set_item_stack_provenance(
            &mut plain,
            vec![StackId::from_raw(7)],
            false,
        );
        assert_eq!(ids_of(&plain), [0]);
    }

    // The nested provenance list is handed over only when some
    // nested id is tracked, and the untracked ids ahead of the
    // first tracked one are counted, not collected (collecting
    // them allocated a vec discarded whenever none was tracked).
    // The rebuilt list must stay position-for-position: untracked
    // ids before, between and after tracked ones keep their
    // places, and an all-untracked nesting hands over no list.
    #[test]
    fn nested_provenance_rebuilds_untracked_positions() {
        let nested_raw = |arrows: usize, ids: Option<Vec<StackId>>| {
            let key = mod_api::__private::item_key("minecraft:crossbow").unwrap();
            let mut stack = ApiStack::new(key, 1).unwrap();
            let charged: Compound = [
                (
                    JavaString::from("id"),
                    Tag::String(JavaString::from("minecraft:arrow")),
                ),
                (JavaString::from("count"), Tag::Int(2)),
            ]
            .into_iter()
            .collect();
            let patch: Compound = [(
                JavaString::from("minecraft:charged_projectiles"),
                Tag::List(vec![Tag::Compound(charged); arrows]),
            )]
            .into_iter()
            .collect();
            stack.set_components(patch).unwrap();
            if let Some(ids) = ids {
                mod_api::__private::set_item_stack_provenance(&mut stack, ids, false);
            }
            let engine = stack_value(&stack).unwrap();
            let record = engine.try_into_api().unwrap();
            mod_api::__private::item_stack_nested(&record)
                .iter()
                .map(|id| id.raw())
                .collect::<Vec<_>>()
        };
        assert_eq!(nested_raw(6, None), Vec::<u64>::new());
        assert_eq!(
            nested_raw(
                4,
                Some(vec![
                    StackId::NONE,
                    StackId::from_raw(7),
                    StackId::NONE,
                    StackId::from_raw(9),
                ]),
            ),
            [0, 7, 0, 9]
        );
        assert_eq!(
            nested_raw(
                3,
                Some(vec![StackId::from_raw(5), StackId::NONE, StackId::NONE]),
            ),
            [5, 0, 0]
        );
    }

    // Reading a recipe output back allocated and copied the item
    // name into a fresh `Arc<str>` every craft, even though the same
    // result repeats: consecutive reads of one item now share the
    // kept name (pointer-equal, so no allocation), a different item
    // replaces it, and reading the first item again still yields its
    // own name rather than the replacement's.
    #[test]
    fn stack_value_shares_the_last_item_name() {
        let record = |item: &str| {
            let key = mod_api::__private::item_key(item).unwrap();
            ApiStack::new(key, 1).unwrap()
        };
        let stone = stack_value(&record("minecraft:stone")).unwrap();
        let again = stack_value(&record("minecraft:stone")).unwrap();
        assert!(Arc::ptr_eq(&stone.item, &again.item));
        let dirt = stack_value(&record("minecraft:dirt")).unwrap();
        assert_eq!(&*dirt.item, "minecraft:dirt");
        assert!(!Arc::ptr_eq(&stone.item, &dirt.item));
        let back = stack_value(&record("minecraft:stone")).unwrap();
        assert_eq!(&*back.item, "minecraft:stone");
        // A refused empty id must not poison the kept name: the next
        // read of the same item still shares it.
        let empty = record("");
        assert!(matches!(
            stack_value(&empty),
            Err(StackWriteError::UnknownItem)
        ));
        let after = stack_value(&record("minecraft:stone")).unwrap();
        assert!(Arc::ptr_eq(&back.item, &after.item));
    }

    // Alternating reads must not thrash the kept names: with only
    // the single last name kept, every read below allocated and
    // copied the name again even though the same four results
    // repeat (two players crafting different recipes, one recipe's
    // several results read in a loop). Each repeat is now
    // pointer-equal to its first read, and a fifth name still
    // reads back as itself.
    #[test]
    fn stack_value_shares_alternating_item_names() {
        let record = |item: &str| {
            let key = mod_api::__private::item_key(item).unwrap();
            ApiStack::new(key, 1).unwrap()
        };
        let items = [
            "minecraft:stone",
            "minecraft:dirt",
            "minecraft:gravel",
            "minecraft:sand",
        ];
        let first: Vec<_> = items
            .iter()
            .map(|item| stack_value(&record(item)).unwrap())
            .collect();
        for (item, stack) in items.iter().zip(&first) {
            let again = stack_value(&record(item)).unwrap();
            assert_eq!(&*again.item, *item);
            assert!(Arc::ptr_eq(&stack.item, &again.item));
        }
        let fifth = stack_value(&record("minecraft:oak_log")).unwrap();
        assert_eq!(&*fifth.item, "minecraft:oak_log");
    }

    // The kept names are recognised by the interned id's address
    // and length, so a distinct static holding the same name must
    // still share the kept `Arc` (content fallback), and a
    // different name of the same length must not be mistaken for
    // it by the identity check.
    #[test]
    fn item_arc_identity_match_keeps_content_fallback() {
        let first = item_arc("minecraft:stone");
        let same_name: &'static str =
            Box::leak("minecraft:stone".to_owned().into_boxed_str());
        assert_ne!(same_name.as_ptr(), "minecraft:stone".as_ptr());
        assert!(Arc::ptr_eq(&first, &item_arc(same_name)));
        let same_length = item_arc("minecraft:sandx");
        assert_eq!(&*same_length, "minecraft:sandx");
        assert!(!Arc::ptr_eq(&first, &same_length));
    }

    // The identity scan runs before any content comparison, so an
    // alternating read does not string-compare against the kept
    // names ahead of its address match. Seeding two same-name
    // entries — a content match first, the identity match second —
    // makes that scan order observable: the identity entry's `Arc`
    // must win, where the old combined scan returned the first
    // entry. With no identity entry kept, the content fallback
    // still returns the same-name entry.
    #[test]
    fn item_arc_identity_scan_precedes_content_match() {
        let id: &'static str = "minecraft:stone";
        let earlier: Arc<str> = "minecraft:stone".into();
        let identity: Arc<str> = "minecraft:stone".into();
        LAST_ITEMS.with_borrow_mut(|(kept, next)| {
            *kept = [
                Some((0, 0, earlier.clone())),
                Some((id.as_ptr() as usize, id.len(), identity.clone())),
                None,
                None,
            ];
            *next = 2;
        });
        assert!(Arc::ptr_eq(&item_arc(id), &identity));
        LAST_ITEMS.with_borrow_mut(|(kept, next)| {
            *kept = [Some((0, 0, earlier.clone())), None, None, None];
            *next = 1;
        });
        assert!(Arc::ptr_eq(&item_arc(id), &earlier));
    }

    // A content hit adopts the caller's identity, so a repeat read
    // through the same distinct static is recognised by address
    // instead of string-comparing against the kept names again.
    // The kept name itself does not change.
    #[test]
    fn item_arc_content_hit_adopts_identity() {
        let kept: Arc<str> = "minecraft:stone".into();
        LAST_ITEMS.with_borrow_mut(|(slots, next)| {
            *slots = [Some((0, 0, kept.clone())), None, None, None];
            *next = 1;
        });
        let id: &'static str = "minecraft:stone";
        assert!(Arc::ptr_eq(&item_arc(id), &kept));
        LAST_ITEMS.with_borrow(|(slots, _)| {
            let (addr, len, arc) = slots[0].as_ref().unwrap();
            assert_eq!(*addr, id.as_ptr() as usize);
            assert_eq!(*len, id.len());
            assert!(Arc::ptr_eq(arc, &kept));
        });
        // A different name of the same length is still not a hit.
        let other = item_arc("minecraft:sandx");
        assert_eq!(&*other, "minecraft:sandx");
        assert!(!Arc::ptr_eq(&other, &kept));
    }
}
