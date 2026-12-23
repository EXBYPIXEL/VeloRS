//! `ParticleArgument.readParticle` decodes the options through the particle
//! type's codec, so a value the codec refuses fails the argument with
//! `particle.invalidOptions` instead of reaching the command.
use super::args::{Registries, RegistryIds};
use super::vanilla;

/// Built once and shared by every case below: parsing only reads the
/// registries, so rebuilding them per line (43 builds across the two
/// tests) is pure allocation churn.
fn registries() -> &'static Registries {
    static REGISTRIES: std::sync::OnceLock<Registries> = std::sync::OnceLock::new();
    REGISTRIES.get_or_init(|| {
        let mut r = Registries {
            permission: 4,
            ..Registries::default()
        };
        r.by_registry.insert(
            "minecraft:item".into(),
            RegistryIds {
                ids: vec!["minecraft:stone".into()],
                tags: Vec::new(),
            },
        );
        r
    })
}

/// The line fails to parse with `particle.invalidOptions` carrying
/// `message` (the codec's own message) as its argument. The test process
/// has no language table, so the message is the component's argument.
/// Compared borrowed through `component_view`: `component()` would
/// deep-clone the whole JSON tree per case, and returning the pair would
/// clone the argument string on top of that.
fn assert_invalid_options(line: &str, message: &str) {
    let parse = vanilla::dispatcher().parse(line, registries());
    let error = match parse.executable() {
        Ok((_, id)) => panic!("{line}: parsed as {id}, expected particle.invalidOptions"),
        Err(error) => error,
    };
    let component = error.message.component_view();
    let Some(argument) = component["with"][0]["text"].as_str() else {
        panic!("{line}: no with[0].text argument in {component}");
    };
    assert_eq!(
        (error.key.as_str(), argument),
        ("particle.invalidOptions", message),
        "{line}"
    );
}

/// The line parses and reaches an executable command.
fn assert_parses(line: &str) {
    let parse = vanilla::dispatcher().parse(line, registries());
    if let Err(error) = parse.executable() {
        panic!("{line}: {} {}", error.key, error.message.component_view());
    }
}

#[test]
fn particle_options_the_codecs_refuse_fail_the_argument() {
    // The codec's own messages, with the fields' errors joined last to first
    // (`RecordCodecBuilder`).
    for (line, message) in [
        // ScalableParticleOptionsBase.SCALE: [0.01; 4.0].
        (
            "particle minecraft:dust{color:0,scale:10}",
            "Value must be within range [0.01;4.0]: 10.0",
        ),
        (
            "particle minecraft:dust{color:0,scale:0.009}",
            "Value must be within range [0.01;4.0]: 0.009",
        ),
        (
            "particle minecraft:dust{color:0,scale:\"x\"}",
            "Not a number",
        ),
        (
            "particle minecraft:dust_color_transition{from_color:0,to_color:0,scale:10}",
            "Value must be within range [0.01;4.0]: 10.0",
        ),
        // ExtraCodecs.RGB_COLOR_CODEC: an int or three floats.
        (
            "particle minecraft:dust{color:\"red\",scale:1}",
            "Failed to parse either. First: Not a number; Second: Not a list: \"red\"",
        ),
        (
            "particle minecraft:dust{color:[1,2,3,4],scale:1}",
            "Input is not a list of 3 elements",
        ),
        (
            "particle minecraft:dust{color:[1,\"a\",2],scale:1}",
            "Failed to parse either. First: Not a number; Second: Not a number; Input is not a list of 3 elements",
        ),
        // Every field's error, joined last to first.
        (
            "particle minecraft:dust{color:\"red\",scale:10}",
            "Value must be within range [0.01;4.0]: 10.0; Failed to parse either. First: Not a number; Second: Not a list: \"red\"",
        ),
        (
            "particle minecraft:dust{color:\"red\"}",
            "No key scale in MapLike[{color:\"red\"}]; Failed to parse either. First: Not a number; Second: Not a list: \"red\"",
        ),
        (
            "particle minecraft:dust_color_transition{from_color:\"red\",to_color:\"x\",scale:10}",
            "Value must be within range [0.01;4.0]: 10.0; Failed to parse either. First: Not a number; Second: Not a list: \"x\"; Failed to parse either. First: Not a number; Second: Not a list: \"red\"",
        ),
        // ItemStackTemplate.CODEC: the item must be in the registry.
        (
            "particle minecraft:item{item:\"minecraft:not_an_item\"}",
            "Failed to parse either. First: Not a map: \"minecraft:not_an_item\"; Second: Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: minecraft:not_an_item",
        ),
        (
            "particle minecraft:item{item:{}}",
            "Failed to parse either. First: No key id in MapLike[{}]; Second: Not a string",
        ),
        (
            "particle minecraft:item{item:{id:\"minecraft:not_an_item\"}}",
            "Failed to parse either. First: Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: minecraft:not_an_item; Second: Not a string",
        ),
        // A `count` error on its own keeps the record's partial value.
        (
            "particle minecraft:item{item:{id:\"minecraft:stone\",count:0}}",
            "Value must be within range [1;99]: 0",
        ),
        (
            "particle minecraft:item{item:{id:\"minecraft:stone\",count:\"x\"}}",
            "Not a number",
        ),
        (
            "particle minecraft:item{item:{id:\"minecraft:not_an_item\",count:0}}",
            "Failed to parse either. First: Value must be within range [1;99]: 0; Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: minecraft:not_an_item; Second: Not a string",
        ),
        // The same RGB colour codec on the other colour particles:
        // these used to pass any value unchecked while dust refused it.
        (
            "particle minecraft:entity_effect{color:\"red\"}",
            "Failed to parse either. First: Not a number; Second: Not a list: \"red\"",
        ),
        (
            "particle minecraft:flash{color:[1,2]}",
            "Failed to parse either. First: Not a number; Second: Input is not a list of 3 elements",
        ),
        // Plain Codec.INT/FLOAT scalar fields: a non-numeric value
        // used to pass unchecked on each of these.
        ("particle minecraft:shriek{delay:\"x\"}", "Not a number"),
        ("particle minecraft:sculk_charge{roll:\"x\"}", "Not a number"),
        (
            "particle minecraft:geyser{water_blocks:\"x\"}",
            "Not a number",
        ),
        (
            "particle minecraft:vibration{destination:{},arrival_in_ticks:\"x\"}",
            "Not a number",
        ),
        // Trail joins its fields last to first like dust: duration's
        // error before colour's, the unchecked target silent.
        (
            "particle minecraft:trail{target:{},color:\"red\",duration:\"x\"}",
            "Not a number; Failed to parse either. First: Not a number; Second: Not a list: \"red\"",
        ),
        // BlockState.CODEC: a bare id must at least be a valid
        // resource location, and the record form needs its `id`.
        (
            "particle minecraft:block{block_state:\"Bad Id!\"}",
            "Failed to parse either. First: Not a map: \"Bad Id!\"; Second: Not a valid resource location: Bad Id!",
        ),
        (
            "particle minecraft:block{block_state:{properties:{}}}",
            "Failed to parse either. First: No key id in MapLike[{properties:{}}]; Second: Not a string",
        ),
    ] {
        assert_invalid_options(line, message);
    }
}

#[test]
fn particle_options_the_codecs_accept_still_parse() {
    for line in [
        "particle minecraft:dust{color:0,scale:0.01}",
        "particle minecraft:dust{color:0,scale:4.0}",
        "particle minecraft:dust{color:[1.0,0.0,0.0],scale:2.0}",
        "particle minecraft:dust{color:[1,2,3],scale:1}",
        "particle minecraft:dust{color:1.5,scale:1}",
        "particle minecraft:dust_color_transition{from_color:0,to_color:[1,1,1],scale:1}",
        "particle minecraft:item{item:\"minecraft:stone\"}",
        "particle minecraft:item{item:\"stone\"}",
        "particle minecraft:item{item:{id:\"minecraft:stone\"}}",
        "particle minecraft:item{item:{id:\"minecraft:stone\",count:5}}",
        "particle minecraft:item{item:{id:\"minecraft:stone\",count:1.5}}",
        "particle minecraft:block{block_state:\"minecraft:stone\"}",
        // The record form of BlockState.CODEC, refused
        // unconditionally before its codec was ported.
        "particle minecraft:block{block_state:{id:\"minecraft:stone\"}}",
        "particle minecraft:block{block_state:{id:\"minecraft:stone\",properties:{facing:\"north\"}}}",
        "particle minecraft:entity_effect{color:[1,0,0]}",
        "particle minecraft:shriek{delay:20}",
        "particle minecraft:trail{target:{},color:0,duration:20}",
        "particle minecraft:vibration{destination:{},arrival_in_ticks:20}",
    ] {
        assert_parses(line);
    }
}
