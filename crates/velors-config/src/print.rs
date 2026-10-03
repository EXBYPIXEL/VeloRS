//! Renders the merged config with the source of every value (`--print-config`).

use std::fmt::Write as _;

use toml::{Table, Value};

use crate::layers::{LoadedConfig, Provenance, ValueSource};
use crate::schema::SCHEMA;

/// Renders every key with its effective value and the layer that supplied it.
pub fn render_with_sources(loaded: &LoadedConfig) -> String {
    render(&loaded.merged, &loaded.provenance)
}

fn render(values: &Table, provenance: &Provenance) -> String {
    let mut out = String::from("# Effective configuration (all layers merged)\n");
    let mut current_section = "";
    for meta in SCHEMA {
        let section = meta.path.rsplit_once('.').map_or("", |(parent, _)| parent);
        if section != current_section {
            out.push('\n');
            if !section.is_empty() {
                let _ = writeln!(out, "[{section}]");
            }
            current_section = section;
        }
        let Some(value) = lookup(values, meta.path) else {
            continue;
        };
        let leaf = meta
            .path
            .rsplit_once('.')
            .map_or(meta.path, |(_, leaf)| leaf);
        let assignment = format!("{leaf} = {value}");
        let source = provenance
            .get(meta.path)
            .map_or_else(|| ValueSource::Default.to_string(), ToString::to_string);
        let _ = writeln!(out, "{assignment:<44} # {source}");
    }
    out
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
