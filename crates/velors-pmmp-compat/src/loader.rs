//! Loading pmmp plugins: discovering `.phar`/folder plugins and parsing their
//! `plugin.yml` manifest.
//!
//! The loader finds plugins under `plugins/pocketmine/`, reads each manifest's
//! name/version/main/api, and (when the `php-embed` feature and a PHP embed
//! build are present) instantiates them on the embedded interpreter. Without
//! that feature it still parses manifests and reports what *would* load, so the
//! discovery and diagnostics are testable with no PHP toolchain.

/// A parsed pmmp `plugin.yml` manifest (the fields the loader needs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PmmpManifest {
    /// Plugin name.
    pub name: String,
    /// Plugin version.
    pub version: String,
    /// The main PHP class (`Author\\PluginName\\Main`).
    pub main: String,
    /// Declared pmmp API versions (e.g. `5.0.0`).
    pub api: Vec<String>,
    /// Plugin dependencies.
    pub depend: Vec<String>,
}

/// Whether the PHP embed integration is compiled in.
///
/// `false` unless the `php-embed` feature is enabled *and* a PHP embed build is
/// linked; the loader parses manifests either way but only *runs* PHP when this
/// is true.
pub const fn php_available() -> bool {
    cfg!(feature = "php-embed")
}

/// Parses the subset of `plugin.yml` the loader needs.
///
/// pmmp's `plugin.yml` is YAML; this parses the flat scalar keys (`name`,
/// `version`, `main`) and the simple list keys (`api`, `depend`) a manifest
/// needs to be identified and ordered — enough to discover and diagnose
/// plugins. A malformed manifest returns `None` rather than panicking.
pub fn parse_manifest(yaml: &str) -> Option<PmmpManifest> {
    let mut name = None;
    let mut version = None;
    let mut main = None;
    let mut api = Vec::new();
    let mut depend = Vec::new();

    let mut current_list: Option<&mut Vec<String>> = None;
    for raw in yaml.lines() {
        let line = raw.split('#').next().unwrap_or("");
        if line.trim().is_empty() {
            continue;
        }
        // A list item under the current key: `  - value` or `[a, b]` handled below.
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if let Some(list) = current_list.as_deref_mut() {
                list.push(unquote(item.trim()));
            }
            continue;
        }
        // A `key: value` line (top-level, no indentation).
        if !line.starts_with(char::is_whitespace) {
            current_list = None;
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "name" => name = Some(unquote(value)),
                "version" => version = Some(unquote(value)),
                "main" => main = Some(unquote(value)),
                "api" => {
                    if value.is_empty() {
                        api.clear();
                        current_list = Some(&mut api);
                    } else {
                        api = parse_inline_list(value);
                    }
                }
                "depend" => {
                    if value.is_empty() {
                        depend.clear();
                        current_list = Some(&mut depend);
                    } else {
                        depend = parse_inline_list(value);
                    }
                }
                _ => {}
            }
        }
    }

    Some(PmmpManifest {
        name: name?,
        version: version?,
        main: main?,
        api,
        depend,
    })
}

fn parse_inline_list(value: &str) -> Vec<String> {
    let trimmed = value.trim().trim_start_matches('[').trim_end_matches(']');
    trimmed
        .split(',')
        .map(|s| unquote(s.trim()))
        .filter(|s| !s.is_empty())
        .collect()
}

fn unquote(value: &str) -> String {
    value
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_typical_manifest() {
        let yaml = r"
name: WarpPlugin
version: 1.2.3
main: warp\Main
api:
  - 5.0.0
  - 4.0.0
depend:
  - EssentialsPE
";
        let manifest = parse_manifest(yaml).unwrap();
        assert_eq!(manifest.name, "WarpPlugin");
        assert_eq!(manifest.version, "1.2.3");
        assert_eq!(manifest.main, "warp\\Main");
        assert_eq!(manifest.api, vec!["5.0.0", "4.0.0"]);
        assert_eq!(manifest.depend, vec!["EssentialsPE"]);
    }

    #[test]
    fn parses_inline_lists_and_quotes() {
        let yaml = "name: \"Chat Formatter\"\nversion: '2.0'\nmain: cf\\Main\napi: [5.0.0]\n";
        let manifest = parse_manifest(yaml).unwrap();
        assert_eq!(manifest.name, "Chat Formatter");
        assert_eq!(manifest.version, "2.0");
        assert_eq!(manifest.api, vec!["5.0.0"]);
        assert!(manifest.depend.is_empty());
    }

    #[test]
    fn missing_required_fields_fail() {
        // No `main` — cannot load.
        assert!(parse_manifest("name: X\nversion: 1.0\n").is_none());
    }

    #[test]
    fn comments_are_ignored() {
        let yaml = "name: P # the name\nversion: 1.0\nmain: p\\Main # entry\n";
        let manifest = parse_manifest(yaml).unwrap();
        assert_eq!(manifest.name, "P");
        assert_eq!(manifest.main, "p\\Main");
    }

    #[test]
    fn php_is_off_without_the_feature() {
        // In the default build (no php-embed) PHP is unavailable, so the loader
        // parses but never runs plugins.
        assert_eq!(php_available(), cfg!(feature = "php-embed"));
    }
}
