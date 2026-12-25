//! Public host API integration: no optional core-tests feature required.
use pocketrust::plugins::{event_counts, PluginManager};
use serde_json::json;
use std::{fs, path::Path, process::Command, thread, time::{Duration, SystemTime, UNIX_EPOCH}};

#[test]
fn spawn_api_validation_and_event_pipeline() {
    let root = std::env::temp_dir().join(format!("velors-spawn-api-{}-{}",
        std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    let folder = root.join("plugins/spawn_test");
    fs::create_dir_all(&folder).unwrap();
    let mut mgr = PluginManager::new(root.clone(), true);
    assert!(mgr.handle_host_call("test", "world.get_spawn", &json!({})).unwrap_err().starts_with("not_available:"));
    mgr.set_snapshot(json!([]), json!({"spawn_position":{"x":1.0,"y":64.0,"z":2.0}}));
    assert_eq!(mgr.handle_host_call("test", "world.get_spawn", &json!({})).unwrap()["position"], json!({"x":1.0,"y":64.0,"z":2.0}));
    for invalid in [json!({}), json!({"position":{"x":1,"y":400,"z":1}}), json!({"dimension":1,"position":{"x":1,"y":64,"z":1}})] {
        assert!(mgr.handle_host_call("test", "world.set_spawn", &invalid).unwrap_err().starts_with("invalid_argument:"));
    }
    assert!(mgr.drain_actions().is_empty());
    assert_eq!(event_counts(), (223,102,5,116));
    // Python used as a real subprocess to verify event callbacks through the SDK protocol.
    let python = if Command::new("python3").arg("--version").output().is_ok() {"python3"} else {"python"};
    if Command::new(python).arg("--version").output().is_err() {
        eprintln!("Python unavailable: callback part skipped");
        let _ = fs::remove_dir_all(&root); return;
    }
    fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("sdk/python/velors.py"), folder.join("velors.py")).unwrap();
    fs::write(folder.join("velors-plugin.toml"), r#"
id="spawn_test"
name="Spawn Test"
version="1.0.0"
api="0.1"
[runtime]
kind="subprocess"
entry="main.py"
[capabilities]
world_read=true
world_write=true
kv=true
"#).unwrap();
    fs::write(folder.join("main.py"), r#"
from velors import Plugin, on
class SpawnTest(Plugin):
    @on("world.spawn_change")
    def before(self, event):
        if event.spawn_position["x"] < 0:
            event.cancel()
        elif event.spawn_position["x"] == 5:
            event.spawn_position = {"x": 9, "y": 70, "z": 9}
        else:
            event.spawn_position = {"x":0, "y":999, "z":0}
    @on("world.spawn_change", phase="after")
    def after(self, event):
        self.kv_set("last", {"position":event.spawn_position,"queued":event.queued})
if __name__ == "__main__":
    SpawnTest().run()
"#).unwrap();
    mgr.load_all();
    assert!(mgr.has_listeners("world.spawn_change", "before"));
    let call = |mgr: &mut PluginManager, x:i32| mgr.handle_host_call("spawn_test","world.set_spawn",&json!({"position":{"x":x,"y":64,"z":1}})).unwrap();
    assert_eq!(call(&mut mgr,-1)["cancelled"],true);
    assert!(mgr.drain_actions().is_empty());
    assert_eq!(call(&mut mgr,5)["queued"],true);
    assert_eq!(call(&mut mgr,6)["queued"],true);
    let actions=mgr.drain_actions();
    assert_eq!(actions.len(),2);
    assert_eq!(actions[0]["position"],json!({"x":9.0,"y":70.0,"z":9.0}));
    assert_eq!(actions[1]["position"],json!({"x":6.0,"y":64.0,"z":1.0}));
    for _ in 0..50 {
        mgr.poll();
        if mgr.handle_host_call("spawn_test", "kv.get", &json!({"key":"last"})).unwrap()["value"]["position"]["x"] == 6.0 {break;}
        thread::sleep(Duration::from_millis(20));
    }
    let last=mgr.handle_host_call("spawn_test","kv.get",&json!({"key":"last"})).unwrap();
    assert_eq!(last["value"]["position"]["x"],6.0);
    assert_eq!(last["value"]["queued"],true);
    mgr.disable("spawn_test").unwrap();
    let _=fs::remove_dir_all(root);
}
