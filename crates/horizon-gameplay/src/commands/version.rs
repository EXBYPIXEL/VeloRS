//! `/version`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::host::{CommandHost, R};
use horizon_client::text::Text;
use horizon_core::version::{
    BUILD_TIME, DATA_VERSION, JAVA_DATA_PACK_FORMAT, JAVA_PROTOCOL_VERSION,
    JAVA_RESOURCE_PACK_FORMAT, SERIES_ID, STABLE, VANILLA_VERSION, VERSION_ID,
};

/// What `/version` needs from the game: whether its source is silent, and the chat.
pub trait VersionHost: CommandHost {
    /// Whether the command's source is silent (`CommandSourceStack.silent`).
    fn source_silent(&self) -> bool;
    /// A system message in the chat of the player.
    fn chat_system_message(&mut self, text: Text);
    /// `VersionCommand.dumpVersion`'s lines.
    fn version_lines(&self) -> Vec<Text>;
}

fn num(n: impl std::fmt::Display) -> Text {
    Text::literal(n.to_string())
}

/// `VersionCommand.dumpVersion`'s lines: Horizon reports the version it
/// implements, including its Java protocol version (not the Bedrock wire
/// protocol, which `src/config.rs` owns).
pub fn version_lines() -> Vec<Text> {
    let protocol = JAVA_PROTOCOL_VERSION;
    let mut lines: Vec<Text> = [
        ("commands.version.id", vec![Text::literal(VERSION_ID)]),
        (
            "commands.version.name",
            vec![Text::literal(VANILLA_VERSION)],
        ),
        ("commands.version.data", vec![num(DATA_VERSION)]),
        ("commands.version.series", vec![Text::literal(SERIES_ID)]),
        (
            "commands.version.protocol",
            vec![num(protocol), Text::literal(format!("0x{protocol:x}"))],
        ),
        (
            "commands.version.build_time",
            vec![Text::literal(BUILD_TIME)],
        ),
        // Vanilla's templates are "%s.%s": major and minor are separate
        // arguments, not one pre-joined "major.minor" string (which would
        // leave the second placeholder unfilled).
        (
            "commands.version.pack.resource",
            vec![
                num(JAVA_RESOURCE_PACK_FORMAT.0),
                num(JAVA_RESOURCE_PACK_FORMAT.1),
            ],
        ),
        (
            "commands.version.pack.data",
            vec![num(JAVA_DATA_PACK_FORMAT.0), num(JAVA_DATA_PACK_FORMAT.1)],
        ),
    ]
    .into_iter()
    .map(|(key, args)| Text::translate(key, &args))
    .collect();
    lines.push(Text::translate(
        if STABLE {
            "commands.version.stable.yes"
        } else {
            "commands.version.stable.no"
        },
        &[],
    ));
    lines
}

/// `VersionCommand`.
pub fn version(host: &mut dyn VersionHost) -> R<i32> {
    if !host.source_silent() {
        host.chat_system_message(Text::translate("commands.version.header", &[]));
        for line in host.version_lines() {
            host.chat_system_message(line);
        }
    }
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_lines_pass_major_and_minor_as_separate_args() {
        let lines = version_lines();
        // Lines 6 and 7 are the resource/data pack lines; their vanilla
        // templates take two placeholders ("%s.%s").
        for (line, format) in [
            (&lines[6], JAVA_RESOURCE_PACK_FORMAT),
            (&lines[7], JAVA_DATA_PACK_FORMAT),
        ] {
            let component = line.component();
            let args = component["with"]
                .as_array()
                .expect("pack line carries translation args");
            assert_eq!(args.len(), 2, "major and minor must be separate args");
            assert_eq!(args[0].as_i64(), Some(format.0));
            assert_eq!(args[1].as_i64(), Some(format.1));
        }
    }
}
