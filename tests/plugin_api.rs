//! Plugin API expansion integration tests: plugin mob AI
//! (donor/composed/none), host-call queueing, and the real
//! showcase Python plugin end-to-end through the subprocess
//! transport. These run without the `core-tests` feature
//! (whose in-crate test build is currently broken upstream in
//! unrelated modules).

use std::borrow::Cow;
use std::sync::Arc;

use pocketrust::entities::{
    tick_mobs, AiOwner, BlockAccess, EntityEvent, Mob,
    PlayerView, PluginAiProfile, PluginGoalKind, TickContext,
};
use pocketrust::plugins::PluginManager;
use serde_json::json;

struct FlatWorld;
impl BlockAccess for FlatWorld {
    fn block_name(&self, _x: i32, y: i32, _z: i32, _dim: i32)
        -> Cow<'_, str>
    {
        if y < 63 {
            Cow::Borrowed("minecraft:dirt")
        } else if y == 63 {
            Cow::Borrowed("minecraft:grass_block")
        } else {
            Cow::Borrowed("minecraft:air")
        }
    }
    fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
        63
    }
}

fn run(mobs: &mut [Mob], players: &[PlayerView], ticks: u64)
    -> Vec<EntityEvent>
{
    let world = FlatWorld;
    let mut all = Vec::new();
    for t in 0..ticks {
        let ctx = TickContext {
            tick: 100 + t,
            difficulty: 2,
            ..TickContext::default()
        };
        all.extend(tick_mobs(mobs, &world, players, &ctx, 0.05));
    }
    all
}

#[test]
fn donor_ai_pig_chases_and_bites() {
    let mut pig = Mob::new(20, "minecraft:pig", [0.5, 64.0, 0.5], 0);
    let profile = PluginAiProfile::donor("zombie").unwrap();
    assert!(profile.goals.iter()
        .any(|g| g.kind == PluginGoalKind::MeleeAttack));
    pig.set_plugin_ai(AiOwner::Plugin, Some(Arc::new(profile)));
    let player = PlayerView::new(99, [6.5, 64.0, 0.5]);
    let mut mobs = vec![pig];
    let events = run(&mut mobs, &[player], 200);
    assert!(mobs[0].position[0] > 3.0,
            "pig chased: {:?}", mobs[0].position);
    assert!(events.iter().any(|e| matches!(e,
        EntityEvent::PlayerDamage { player_id: 99, amount, .. }
        if *amount > 0.0)), "pig bit with donor damage");
}

#[test]
fn no_ai_zombie_is_a_statue_with_physics() {
    let mut zombie = Mob::new(
        21, "minecraft:zombie", [0.5, 70.0, 0.5], 0);
    zombie.set_plugin_ai(AiOwner::None, None);
    let player = PlayerView::new(99, [2.5, 64.0, 0.5]);
    let mut mobs = vec![zombie];
    let events = run(&mut mobs, &[player], 100);
    assert!(mobs[0].position[1] < 65.0, "gravity applies");
    assert!((mobs[0].position[0] - 0.5).abs() < 0.5,
            "no chase: {:?}", mobs[0].position);
    assert!(!events.iter().any(|e| matches!(e,
        EntityEvent::PlayerDamage { .. })));
}

#[test]
fn composed_profile_and_validation() {
    let composed = PluginAiProfile::donor("zombie").unwrap()
        .compose(
            &[json!({"type": "guard", "priority": 1})],
            &["wander".to_string()])
        .unwrap();
    assert_eq!(composed.goals[0].kind, PluginGoalKind::Guard);
    assert!(!composed.goals.iter()
        .any(|g| g.kind == PluginGoalKind::Wander));
    assert!(PluginAiProfile::from_json(
        "x", &json!(["fly_to_moon"])).is_err());
    assert!(PluginAiProfile::donor("not_a_mob").is_none());
}

#[test]
fn host_calls_register_spawn_and_ui_queue() {
    let dir = std::env::temp_dir().join(format!(
        "velors-plugin-api-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    let mut mgr = PluginManager::new(dir.clone(), true);
    mgr.handle_host_call("test", "ai.register",
        &json!({"name": "guard", "base": "zombie",
                "add": [{"type": "guard", "priority": 1}],
                "remove": ["wander"]})).unwrap();
    assert!(mgr.ai_profile("test", "guard").is_some());
    for ai in [json!("guard"), json!("vanilla:skeleton"),
               json!("none"), json!(["wander"])] {
        mgr.handle_host_call("test", "entity.spawn",
            &json!({"type": "pig", "ai": ai,
                    "position": {"x": 0, "y": 64, "z": 0}}))
            .unwrap();
    }
    assert!(mgr.handle_host_call("test", "entity.spawn",
        &json!({"type": "pig", "ai": "nope"})).is_err());
    mgr.handle_host_call("test", "ui.sidebar",
        &json!({"player": "Zuri", "title": "Stats",
                "lines": ["Coins: 5"]})).unwrap();
    mgr.handle_host_call("test", "ui.custom",
        &json!({"player": "Zuri", "screen": "shop",
                "data": {"coins": 5}})).unwrap();
    mgr.handle_host_call("test", "player.send_toast",
        &json!({"player": "Zuri", "title": "Hi",
                "message": "there"})).unwrap();
    let actions = mgr.drain_actions();
    let kinds: Vec<&str> = actions.iter()
        .filter_map(|a| a["action"].as_str()).collect();
    assert_eq!(kinds.iter()
        .filter(|k| **k == "entity.spawn").count(), 4);
    for want in ["ui.sidebar", "ui.custom", "player.send_toast"] {
        assert!(kinds.contains(&want), "{want} queued");
    }
    for a in actions.iter()
        .filter(|a| a["action"] == "entity.spawn")
    {
        assert!(a["ai_resolved"]["mode"].is_string());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn wait_actions(mgr: &mut PluginManager, want: &str)
    -> Vec<serde_json::Value>
{
    // After-events are rpc_notify: the subprocess answers
    // asynchronously and host calls land via poll in tick().
    let mut all = Vec::new();
    for tick in 0..100u64 {
        mgr.tick(1000 + tick);
        all.extend(mgr.drain_actions());
        if all.iter().any(|a| a["action"] == want) {
            return all;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    all
}

#[test]
fn showcase_python_plugin_end_to_end() {
    // Real subprocess plugin: manifest + SDK + showcase main.py
    // copied into a temp plugins/ dir, loaded by the real
    // PluginManager, driven through its command + join event.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = root.join("examples/plugins/showcase-python");
    let dir = std::env::temp_dir().join(format!(
        "velors-showcase-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let dst = dir.join("plugins/showcase-python");
    std::fs::create_dir_all(&dst).unwrap();
    for f in ["main.py", "velors.py", "velors-plugin.toml"] {
        std::fs::copy(src.join(f), dst.join(f)).unwrap();
    }
    let mut mgr = PluginManager::new(dir.clone(), true);
    mgr.load_all();
    // on_enable registered both AI profiles.
    assert!(mgr.ai_profile("showcase-python", "guard").is_some(),
            "guard profile registered by showcase on_enable");
    assert!(mgr.ai_profile("showcase-python", "pet").is_some());
    let sender = json!({
        "id": 99, "name": "Zuri", "op": true, "console": false,
        "gamemode": 0, "dimension": 0,
        "position": {"x": 0.5, "y": 64.0, "z": 0.5},
        "health": 20,
    });
    // Join -> sidebar + toast queued.
    mgr.fire_after("player.join", json!({"player": sender.clone()}));
    let actions = wait_actions(&mut mgr, "player.send_toast");
    let kinds: Vec<&str> = actions.iter()
        .filter_map(|a| a["action"].as_str()).collect();
    assert!(kinds.contains(&"ui.sidebar"), "join sidebar: {kinds:?}");
    assert!(kinds.contains(&"player.send_toast"),
            "join toast: {kinds:?}");
    // /showcase ai -> four spawns with resolved AI.
    let out = mgr.execute_plugin_command(
        "showcase-python", "showcase", sender.clone(),
        vec!["ai".to_string()]).unwrap();
    assert!(out.contains("spawned"), "{out}");
    let actions = mgr.drain_actions();
    let spawns: Vec<_> = actions.iter()
        .filter(|a| a["action"] == "entity.spawn").collect();
    assert_eq!(spawns.len(), 4, "spawns: {actions:?}");
    let modes: Vec<&str> = spawns.iter()
        .filter_map(|a| a["ai_resolved"]["mode"].as_str())
        .collect();
    assert_eq!(modes.iter().filter(|m| **m == "plugin").count(), 3);
    assert_eq!(modes.iter().filter(|m| **m == "none").count(), 1);
    // /showcase (menu) -> form + bossbar queued; answer the
    // form (button 2 = clear UI) through handle_form_response.
    mgr.execute_plugin_command(
        "showcase-python", "showcase", sender.clone(), vec![])
        .unwrap();
    let actions = mgr.drain_actions();
    let form = actions.iter()
        .find(|a| a["action"] == "player.send_form")
        .expect("menu form queued");
    let form_id = form["form_id"].as_u64().unwrap();
    assert!(actions.iter()
        .any(|a| a["action"] == "bossbar.show"));
    assert!(mgr.handle_form_response(
        sender.clone(), form_id, json!(2)));
    let actions = wait_actions(&mut mgr, "bossbar.hide");
    let kinds: Vec<&str> = actions.iter()
        .filter_map(|a| a["action"].as_str()).collect();
    assert!(kinds.contains(&"ui.clear_sidebar"),
            "form callback ran: {kinds:?}");
    assert!(kinds.contains(&"bossbar.hide"),
            "form callback ran: {kinds:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// cargo test --release --test plugin_api bench_plugin_ai \
///   -- --ignored --nocapture
#[test]
#[ignore]
fn bench_plugin_ai() {
    let player = PlayerView::new(99, [8.5, 64.0, 0.5]);
    let make = |mode: &str| -> Vec<Mob> {
        (0..100).map(|i| {
            let mut m = Mob::new(
                1000 + i, "minecraft:pig",
                [(i % 10) as f64, 64.0, (i / 10) as f64], 0);
            match mode {
                "plugin" => m.set_plugin_ai(
                    AiOwner::Plugin,
                    Some(Arc::new(PluginAiProfile::donor(
                        "zombie").unwrap()))),
                "none" => m.set_plugin_ai(AiOwner::None, None),
                _ => {}
            }
            m
        }).collect()
    };
    for mode in ["vanilla", "plugin", "none"] {
        let mut mobs = make(mode);
        run(&mut mobs, &[player.clone()], 20);
        let t = std::time::Instant::now();
        run(&mut mobs, &[player.clone()], 200);
        println!("BENCH {mode} pig: {:.0} ns/mob/tick",
                 t.elapsed().as_nanos() as f64 / (200.0 * 100.0));
    }
}

/// cargo test --release --test plugin_api bench_host_calls \
///   -- --ignored --nocapture
#[test]
#[ignore]
fn bench_host_calls() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/plugin-api-bench");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    let mut mgr = PluginManager::new(dir, true);
    mgr.handle_host_call("bench", "ai.register",
        &json!({"name": "guard", "base": "zombie",
                "add": [{"type": "guard", "priority": 1}],
                "remove": ["wander"]})).unwrap();
    let n = 20_000u32;
    for (name, call, args) in [
        ("entity.spawn+ai-resolve", "entity.spawn",
         json!({"type": "pig", "ai": "guard",
                "position": {"x": 0, "y": 64, "z": 0}})),
        ("ui.sidebar queue", "ui.sidebar",
         json!({"player": "Zuri", "title": "Stats",
                "lines": ["a", "b", "c"]})),
        ("player.send_toast queue", "player.send_toast",
         json!({"player": "Zuri", "title": "T",
                "message": "M"})),
    ] {
        let t = std::time::Instant::now();
        for i in 0..n {
            mgr.handle_host_call("bench", call, &args).unwrap();
            if i % 32 == 31 {
                // Pending-form cap is 64; drain like a tick.
                mgr.drain_actions();
            }
        }
        println!("BENCH {name}: {:.0} ns/op",
                 t.elapsed().as_nanos() as f64 / n as f64);
        mgr.drain_actions();
    }
}
