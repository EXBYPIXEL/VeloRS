//! Plugin lifecycle and the manager that loads, enables, and disables plugins.
//!
//! Model follows PocketMine/Bukkit: a plugin declares metadata and receives
//! lifecycle callbacks (`on_load`/`on_enable`/`on_disable`) with a
//! [`PluginContext`] that exposes the event bus and scheduler for registering
//! handlers and tasks. Native plugins implement [`Plugin`] directly; the
//! dynamic-library ABI loader is a thin wrapper over this trait (a later slice).

use crate::bus::EventBus;
use crate::scheduler::Scheduler;

/// A plugin's static metadata.
#[derive(Debug, Clone)]
pub struct PluginMeta {
    /// Unique plugin name.
    pub name: String,
    /// Version string.
    pub version: String,
    /// Plugin authors.
    pub authors: Vec<String>,
    /// Names of plugins that must load first.
    pub depends: Vec<String>,
}

impl PluginMeta {
    /// Metadata with just a name and version.
    pub fn new(name: &str, version: &str) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            authors: Vec::new(),
            depends: Vec::new(),
        }
    }
}

/// The handles a plugin uses during its lifecycle: the event bus (register
/// handlers) and scheduler (register tasks). Extended over time with world/
/// player/command registration handles as those APIs stabilize.
pub struct PluginContext<'a> {
    /// The server event bus.
    pub events: &'a mut EventBus,
    /// The tick scheduler.
    pub scheduler: &'a mut Scheduler,
}

/// A Velors plugin.
pub trait Plugin: Send {
    /// The plugin's metadata.
    fn meta(&self) -> PluginMeta;
    /// Called once when the plugin is loaded (before any are enabled).
    fn on_load(&mut self, _ctx: &mut PluginContext) {}
    /// Called when the plugin is enabled: register events, tasks, commands here.
    fn on_enable(&mut self, ctx: &mut PluginContext);
    /// Called when the plugin is disabled (server stop or reload).
    fn on_disable(&mut self, _ctx: &mut PluginContext) {}
}

/// Loads and manages the plugin set and owns the shared event bus + scheduler.
///
/// Thread affinity: owned by the main/tick thread; plugins run synchronously
/// within event dispatch and scheduler ticks.
pub struct PluginManager {
    plugins: Vec<Box<dyn Plugin>>,
    enabled: Vec<String>,
    /// The shared event bus plugins register handlers on.
    pub events: EventBus,
    /// The shared scheduler plugins register tasks on.
    pub scheduler: Scheduler,
}

impl PluginManager {
    /// A new manager with an empty bus and scheduler.
    pub fn new() -> Self {
        Self {
            plugins: Vec::new(),
            enabled: Vec::new(),
            events: EventBus::new(),
            scheduler: Scheduler::new(),
        }
    }

    /// Registers a plugin instance and runs its `on_load`.
    pub fn load(&mut self, mut plugin: Box<dyn Plugin>) {
        let mut ctx = PluginContext {
            events: &mut self.events,
            scheduler: &mut self.scheduler,
        };
        plugin.on_load(&mut ctx);
        self.plugins.push(plugin);
    }

    /// Enables all loaded plugins in dependency order (dependencies first).
    /// Returns the order plugins were enabled in.
    pub fn enable_all(&mut self) -> Vec<String> {
        let order = self.dependency_order();
        let mut plugins = std::mem::take(&mut self.plugins);
        for name in &order {
            if let Some(plugin) = plugins.iter_mut().find(|p| &p.meta().name == name) {
                let mut ctx = PluginContext {
                    events: &mut self.events,
                    scheduler: &mut self.scheduler,
                };
                plugin.on_enable(&mut ctx);
                self.enabled.push(name.clone());
            }
        }
        self.plugins = plugins;
        order
    }

    /// Disables all enabled plugins in reverse enable order.
    pub fn disable_all(&mut self) {
        let mut plugins = std::mem::take(&mut self.plugins);
        for name in self.enabled.clone().into_iter().rev() {
            if let Some(plugin) = plugins.iter_mut().find(|p| p.meta().name == name) {
                let mut ctx = PluginContext {
                    events: &mut self.events,
                    scheduler: &mut self.scheduler,
                };
                plugin.on_disable(&mut ctx);
            }
        }
        self.enabled.clear();
        self.plugins = plugins;
    }

    /// Number of loaded plugins.
    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    /// True when no plugins are loaded.
    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    /// The enabled plugin names, in enable order.
    pub fn enabled(&self) -> &[String] {
        &self.enabled
    }

    /// Topologically orders plugins so dependencies enable first. Plugins in a
    /// dependency cycle or with missing deps are appended after the resolvable
    /// ones (and still enabled, matching pmmp's lenient behavior).
    fn dependency_order(&self) -> Vec<String> {
        let names: Vec<String> = self.plugins.iter().map(|p| p.meta().name.clone()).collect();
        let deps_of = |name: &str| -> Vec<String> {
            self.plugins
                .iter()
                .find(|p| p.meta().name == name)
                .map(|p| p.meta().depends)
                .unwrap_or_default()
        };

        let mut ordered: Vec<String> = Vec::new();
        // Repeatedly append any plugin whose present dependencies are all
        // already ordered; stop when a full pass adds nothing (cycle/missing).
        loop {
            let mut added = false;
            for name in &names {
                if ordered.contains(name) {
                    continue;
                }
                let ready = deps_of(name)
                    .iter()
                    .all(|d| !names.contains(d) || ordered.contains(d));
                if ready {
                    ordered.push(name.clone());
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
        // Append any remaining (dependency cycles or missing deps) in declared
        // order — pmmp enables them anyway rather than refusing.
        for name in names {
            if !ordered.contains(&name) {
                ordered.push(name);
            }
        }
        ordered
    }
}

impl Default for PluginManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::EventPriority;
    use crate::events::ServerTickEvent;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Counter {
        name: String,
        depends: Vec<String>,
        enabled_flag: Arc<AtomicU32>,
        ticks: Arc<AtomicU32>,
    }
    impl Plugin for Counter {
        fn meta(&self) -> PluginMeta {
            PluginMeta {
                name: self.name.clone(),
                version: "1.0".into(),
                authors: vec![],
                depends: self.depends.clone(),
            }
        }
        fn on_enable(&mut self, ctx: &mut PluginContext) {
            self.enabled_flag.fetch_add(1, Ordering::Relaxed);
            let ticks = Arc::clone(&self.ticks);
            ctx.events
                .on::<ServerTickEvent, _>(EventPriority::Normal, move |_e| {
                    ticks.fetch_add(1, Ordering::Relaxed);
                });
        }
    }

    #[test]
    fn plugins_enable_and_register_handlers() {
        let enabled = Arc::new(AtomicU32::new(0));
        let ticks = Arc::new(AtomicU32::new(0));
        let mut mgr = PluginManager::new();
        mgr.load(Box::new(Counter {
            name: "Test".into(),
            depends: vec![],
            enabled_flag: Arc::clone(&enabled),
            ticks: Arc::clone(&ticks),
        }));
        mgr.enable_all();
        assert_eq!(enabled.load(Ordering::Relaxed), 1);

        let mut event = ServerTickEvent { tick: 1 };
        mgr.events.dispatch(&mut event);
        assert_eq!(ticks.load(Ordering::Relaxed), 1, "handler fired");
        assert_eq!(mgr.enabled(), &["Test".to_string()]);
    }

    #[test]
    fn dependencies_enable_before_dependents() {
        let enabled = Arc::new(AtomicU32::new(0));
        let ticks = Arc::new(AtomicU32::new(0));
        let mut mgr = PluginManager::new();
        // Load B (depends on A) before A; enable order must still be A then B.
        mgr.load(Box::new(Counter {
            name: "B".into(),
            depends: vec!["A".into()],
            enabled_flag: Arc::clone(&enabled),
            ticks: Arc::clone(&ticks),
        }));
        mgr.load(Box::new(Counter {
            name: "A".into(),
            depends: vec![],
            enabled_flag: Arc::clone(&enabled),
            ticks: Arc::clone(&ticks),
        }));
        let order = mgr.enable_all();
        assert_eq!(order, vec!["A".to_string(), "B".to_string()]);
    }

    #[test]
    fn disable_runs_in_reverse() {
        let mut mgr = PluginManager::new();
        let flag = Arc::new(AtomicU32::new(0));
        let ticks = Arc::new(AtomicU32::new(0));
        mgr.load(Box::new(Counter {
            name: "X".into(),
            depends: vec![],
            enabled_flag: Arc::clone(&flag),
            ticks,
        }));
        mgr.enable_all();
        mgr.disable_all();
        assert!(mgr.enabled().is_empty());
    }
}
