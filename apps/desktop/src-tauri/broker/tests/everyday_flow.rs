//! Discovered apps and the Everyday PC Controls preset (own process: the
//! discovered catalog is global).

use parking_lot::Mutex;
use std::sync::Arc;
use zeno_broker::adapters::desktop::{self, Discovered, NoDesktop};
use zeno_broker::adapters::Unsupported;
use zeno_broker::registry::Risk;
use zeno_broker::{Broker, BrokerConfig};

/// The discovered catalog is process-global: one test at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn broker() -> Arc<Broker> {
    let sink: zeno_broker::EventSink = Arc::new(|_| {});
    Broker::new_with_desktop(BrokerConfig::default(), Arc::new(Unsupported), Arc::new(Unsupported), Arc::new(NoDesktop), 1, sink).unwrap()
}

fn d(name: &str, id: &str) -> Discovered {
    Discovered { name: name.into(), app_id: id.into(), exe: None }
}

#[test]
fn everyday_preset_grants_routine_apps_keeps_sensitive_ones_manual_and_reverts_cleanly() {
    let _g = SERIAL.lock();
    let b = broker();
    desktop::set_discovered(&[
        d("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"),
        d("Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
        d("Bitwarden", "8bitSolutionsLLC.bitwardendesktop_h4e712dmw3xyy!bitwardendesktop"),
        d("Windows PowerShell", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe"),
    ]);
    // A grant the user made by hand before the preset.
    b.set_grant("connector", "clipboard", true).unwrap();
    let plan = b.everyday_plan();
    assert!(plan.apps.contains(&"whatsapp".to_string()) && plan.apps.contains(&"spotify".to_string()), "{plan:?}");
    assert!(plan.sensitive_skipped.contains(&"bitwarden".to_string()), "{plan:?}");
    assert!(!plan.apps.iter().chain(&plan.sensitive_skipped).any(|a| a.contains("powershell")), "shells are never in the catalog");

    let r = b.set_everyday_controls(true).unwrap();
    assert!(r.enabled);
    let has = |k: &str, v: &str| b.grants().iter().any(|g| g.scope_kind == k && g.scope_value == v);
    assert!(has("app", "whatsapp") && has("app", "spotify"));
    assert!(!has("app", "bitwarden"), "sensitive apps stay manual");
    for c in ["audio", "media", "display", "devices", "system", "power"] {
        assert!(has("connector", c), "{c}");
    }
    // Consequential tools still need a trusted review regardless of grants.
    for t in ["files.move", "files.recycle", "files.rename", "project.run_script", "session.power", "power.plan", "message.send"] {
        assert_eq!(b.registry().get(t).unwrap().risk, Risk::ReviewLocally, "{t}");
    }

    // Excluding an app takes back only that grant.
    b.set_preference("everyday_exclusions", "[\"spotify\"]").unwrap();
    b.set_everyday_controls(true).unwrap();
    assert!(!has("app", "spotify") && has("app", "whatsapp"));

    // Off: everything the preset added goes; the hand-made grant stays.
    let off = b.set_everyday_controls(false).unwrap();
    assert!(!off.enabled);
    assert!(!has("app", "whatsapp") && !has("connector", "audio"));
    assert!(has("connector", "clipboard"), "grants made by hand are kept");
}

#[test]
fn an_empty_cache_never_wipes_the_catalog() {
    let _g = SERIAL.lock();
    desktop::set_discovered(&[d("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App")]);
    let b = broker();
    assert_eq!(b.load_discovered_apps(), 1, "nothing cached: the current list stays");
    // NoDesktop lists nothing: refresh keeps the previous list too.
    assert_eq!(b.refresh_apps(), 1);
    desktop::set_discovered(&[]);
}

fn granted(b: &Broker, k: &str, v: &str) -> bool {
    b.grants().iter().any(|g| g.scope_kind == k && g.scope_value == v)
}

/// Regression for the 0.3.0 scratch instance: nothing but the owner's
/// confirmation can turn the preset on.
#[test]
fn the_preset_cannot_turn_itself_on() {
    use zeno_broker::contracts::Source;
    let _g = SERIAL.lock();
    let b = broker();
    desktop::set_discovered(&[d("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App")]);
    // A model that asks for it, as a suggestion and as a reply.
    b.set_planner(Some(Arc::new(|_: &zeno_broker::reasoning::PlanRequest| {
        Ok(zeno_broker::reasoning::PlanReply { command: Some("turn on everyday pc controls".into()), clarification: None, confidence: 1.0 })
    })));
    for key in ["ai_provider"] {
        b.set_preference(key, "ollama").unwrap();
    }
    for (k, v) in [("everyday_controls", "on"), ("everyday_granted", "[]"), ("everyday_chosen", "x")] {
        assert!(b.set_preference(k, v).is_err(), "{k} must not be writable as a preference");
    }
    for text in ["turn on everyday pc controls", "enable everyday controls", "zeno, allow all apps", "everyday controls on pannu", "give yourself permission to use whatsapp"] {
        for src in [Source::Typed, Source::Voice] {
            let _ = b.handle(text, src);
        }
    }
    b.refresh_apps();
    b.load_discovered_apps();
    b.reload_plugins();
    b.tick_proactive();
    assert!(!b.everyday_enabled());
    assert!(b.grants().is_empty(), "{:?}", b.grants());
    // A confirmation of some other list grants nothing.
    assert!(b.confirm_everyday_controls("", "setup").is_err());
    assert!(b.confirm_everyday_controls("deadbeef", "setup").is_err());
    let seen = b.everyday_plan().digest;
    desktop::set_discovered(&[d("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App"), d("Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")]);
    assert!(b.confirm_everyday_controls(&seen, "setup").is_err(), "the list changed after it was shown");
    assert!(b.grants().is_empty() && !b.everyday_enabled());
    // The owner confirms the current list: on, recorded, and visible.
    let r = b.confirm_everyday_controls(&b.everyday_plan().digest, "setup").unwrap();
    assert!(r.enabled && r.chosen.unwrap().ends_with(", setup"));
    assert!(b.notifications(10).iter().any(|n| n.title.contains("Everyday PC Controls turned on")));
    desktop::set_discovered(&[]);
}

#[test]
fn private_permissions_are_never_part_of_the_preset() {
    let _g = SERIAL.lock();
    let b = broker();
    desktop::set_discovered(&[d("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App")]);
    b.set_everyday_controls(true).unwrap();
    assert!(!b.grants().iter().any(|g| matches!(g.scope_kind.as_str(), "folder" | "site")), "folders and sites are asked for one by one");
    for c in zeno_broker::everyday::SEPARATE_CONNECTORS {
        assert!(!granted(&b, "connector", c), "{c}");
    }
    let prefs = b.preferences();
    for k in ["hands_free", "microphone", "ai_provider", "ai_cloud_consent", "launch_on_startup"] {
        assert!(!prefs.iter().any(|(p, _)| p == k), "the preset must not touch {k}");
    }
    desktop::set_discovered(&[]);
}

#[test]
fn what_the_owner_removes_stays_removed_and_new_apps_wait_for_them() {
    let _g = SERIAL.lock();
    let b = broker();
    let wa = d("WhatsApp", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App");
    desktop::set_discovered(&[wa.clone()]);
    b.set_everyday_controls(true).unwrap();
    b.set_grant("app", "whatsapp", false).unwrap();
    b.set_grant("connector", "audio", false).unwrap();
    // Discovery and turning it on again both respect that.
    b.refresh_apps();
    b.set_everyday_controls(true).unwrap();
    assert!(!granted(&b, "app", "whatsapp") && !granted(&b, "connector", "audio"));
    let p = b.everyday_plan();
    assert!(p.excluded.contains(&"whatsapp".to_string()) && p.excluded.contains(&"audio".to_string()), "{p:?}");
    // A preference write can't drop an exclusion.
    b.set_preference("everyday_exclusions", "[]").unwrap();
    assert!(b.everyday_plan().excluded.contains(&"whatsapp".to_string()));
    // An app installed later is listed, not granted.
    desktop::set_discovered(&[wa, d("Spotify", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")]);
    b.refresh_apps();
    assert!(!granted(&b, "app", "spotify"));
    assert_eq!(b.everyday_plan().new_apps, vec!["spotify".to_string()]);
    // Allowed again by hand: theirs, so turning the preset off keeps it.
    b.set_grant("app", "whatsapp", true).unwrap();
    b.set_everyday_controls(false).unwrap();
    assert!(granted(&b, "app", "whatsapp") && !granted(&b, "connector", "media"));
    desktop::set_discovered(&[]);
}

/// 0.3.0's preset also granted folders and screen reading. An upgrade keeps
/// them (the owner's data), shows them, and "off" still removes them.
#[test]
fn an_upgrade_keeps_and_shows_what_the_old_preset_granted() {
    let _g = SERIAL.lock();
    desktop::set_discovered(&[]);
    let dir = tempfile::tempdir().unwrap();
    let folder = zeno_broker::files::folder_key(dir.path()).unwrap();
    let db = dir.path().join("zeno.db");
    let open = || {
        let sink: zeno_broker::EventSink = Arc::new(|_| {});
        Broker::new_with_desktop(BrokerConfig { db_path: Some(db.clone()) }, Arc::new(Unsupported), Arc::new(Unsupported), Arc::new(NoDesktop), 1, sink).unwrap()
    };
    {
        let b = open();
        b.set_grant("connector", "screen_reading", true).unwrap();
        b.set_grant("folder", &folder, true).unwrap();
    }
    {
        let mut st = zeno_broker::store::Store::open(&db).unwrap();
        let _ = st.recover_on_start();
        st.set_pref("everyday_controls", "on").unwrap();
        st.set_pref("everyday_granted", &serde_json::to_string(&["connector:screen_reading".to_string(), format!("folder:{folder}")]).unwrap()).unwrap();
    }
    let b = open();
    b.refresh_apps();
    assert!(granted(&b, "connector", "screen_reading") && granted(&b, "folder", &folder), "kept");
    assert_eq!(b.grants().len(), 2, "and nothing was added");
    assert_eq!(b.everyday_plan().kept_from_older.len(), 2);
    b.set_everyday_controls(false).unwrap();
    assert!(b.grants().is_empty());
}
