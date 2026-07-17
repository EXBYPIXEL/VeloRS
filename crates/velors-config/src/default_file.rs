//! Generates the commented default `velors.toml`.
//!
//! Every key carries its one-line description and hot-reload class from the
//! schema; defaults come from the typed model. Because both inputs are the same
//! sources of truth the docs use, the generated file can never drift from the
//! code — a round-trip test parses it back and compares against the defaults.

use std::fmt::Write as _;

use toml::{Table, Value};

use crate::layers::to_table;
use crate::model::VelorsConfig;
use crate::schema::{KeyMeta, SCHEMA, SECTION_DOCS};

/// Renders the full commented default config file.
pub fn render() -> String {
    render_for(&VelorsConfig::default())
}

/// Renders a commented config file for arbitrary values (used by `--print-config`
/// tooling and tests; keys are ordered and documented per the schema).
pub(crate) fn render_for(config: &VelorsConfig) -> String {
    let values = to_table(config).expect("config serializes to a table");
    let mut out = String::from(
        "# Velors server configuration.\n\
         # Layering: this file < conf.d/*.toml < VELORS__* env vars < --set flags.\n\
         # Every key notes when a change takes effect:\n\
         #   [hot]     applies live via file-watch or /velors reload\n\
         #   [soft]    applies to new sessions/worlds\n\
         #   [restart] needs a server restart\n\n",
    );

    let mut current_section = String::new();
    for meta in SCHEMA {
        let section = parent_of(meta.path);
        if section != current_section {
            write_section_header(&mut out, section);
            current_section = section.to_string();
        }
        write_key(&mut out, meta, &values);
    }
    out
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(parent, _)| parent)
}

fn leaf_of(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(_, leaf)| leaf)
}

fn write_section_header(out: &mut String, section: &str) {
    out.push('\n');
    if section.is_empty() {
        return;
    }
    if let Some((_, doc)) = SECTION_DOCS.iter().find(|(name, _)| *name == section) {
        let _ = writeln!(out, "# {doc}");
    }
    let _ = writeln!(out, "[{section}]");
}

fn write_key(out: &mut String, meta: &KeyMeta, values: &Table) {
    let value = lookup(values, meta.path)
        .unwrap_or_else(|| panic!("schema key `{}` missing from model defaults", meta.path));
    let _ = writeln!(out, "# {} [{}]", meta.doc, meta.reload);
    let _ = writeln!(out, "{} = {}", leaf_of(meta.path), format_value(value));
}

fn lookup<'a>(table: &'a Table, dotted: &str) -> Option<&'a Value> {
    let mut current = table;
    let mut segments = dotted.split('.').peekable();
    loop {
        let segment = segments.next()?;
        if segments.peek().is_none() {
            return current.get(segment);
        }
        current = current.get(segment)?.as_table()?;
    }
}

fn format_value(value: &Value) -> String {
    // `Value`'s Display emits valid TOML for scalars, arrays, and inline tables.
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_file_parses_back_to_the_defaults() {
        let rendered = render();
        let table: Table = toml::from_str(&rendered).expect("generated file must be valid TOML");
        let config = crate::layers::deserialize(table).expect("generated file must deserialize");
        assert_eq!(config, VelorsConfig::default());
    }

    #[test]
    fn every_key_is_documented() {
        for meta in SCHEMA {
            assert!(
                !meta.doc.trim().is_empty(),
                "`{}` has no doc line",
                meta.path
            );
            assert!(
                meta.doc.len() <= 120,
                "`{}` doc exceeds one line",
                meta.path
            );
        }
    }

    /// TOML forbids re-opening a table header, so each section's keys must be
    /// contiguous in the schema (and scalar keys must precede sub-tables).
    #[test]
    fn schema_sections_are_contiguous() {
        let mut seen: Vec<&str> = Vec::new();
        for meta in SCHEMA {
            let section = parent_of(meta.path);
            match seen.last() {
                Some(last) if *last == section => {}
                _ => {
                    assert!(
                        !seen.contains(&section),
                        "section `[{section}]` re-opened at `{}`; keep its keys contiguous",
                        meta.path
                    );
                    seen.push(section);
                }
            }
        }
    }

    #[test]
    fn every_section_has_a_description() {
        let mut sections: Vec<&str> = SCHEMA
            .iter()
            .map(|m| parent_of(m.path))
            .filter(|s| !s.is_empty())
            .collect();
        sections.dedup();
        for section in sections {
            assert!(
                SECTION_DOCS.iter().any(|(name, _)| *name == section),
                "section `[{section}]` has no description in SECTION_DOCS"
            );
        }
    }
}
