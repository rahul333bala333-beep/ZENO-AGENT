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
    for c in ["audio", "media", "display", "devices", "system", "screen_reading", "power"] {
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
