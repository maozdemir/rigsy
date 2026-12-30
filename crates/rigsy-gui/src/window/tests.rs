use super::*;
use rigsy_core::apps::{App as AppRule, Scope};

#[test]
fn errors_show_the_reason_on_every_page_in_both_scopes() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let dir = std::env::temp_dir().join(format!("rigsy-error-test-{}", std::process::id()));
    let mut app = App::new(
        true,
        app_scope::AppScope::new(true),
        dir.clone(),
        Arc::default(),
        &ctx,
        #[cfg(windows)]
        None,
    );
    app.list[app.current].app_settings.push(AppRule::new("Game", ["game.exe"]));
    for scope in [Scope::Everywhere, Scope::App("Game".into())] {
        app.select_scope(scope);
        app.problem = Some("Keep one left click.".into());
        app.save_errors.insert(app.list[app.current].name.clone(), "Disk is full.".into());
        for view in [View::Home, View::Device, View::Profiles, View::Settings] {
            app.view = view;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.page(ui, None, &[]));
            output.textures_delta.clear();
            let nodes = output.platform_output.accesskit_update.unwrap().nodes;
            for label in ["Not applied. Keep one left click.", "Not saved. Disk is full."] {
                assert!(
                    nodes.iter().any(|(_, node)| node.role() == egui::Role::Alert
                        && node.label() == Some(label)),
                    "missing {label} on {view:?}",
                );
            }
        }
    }
    app.push();
    assert!(app.save_profile_at(app.current));
    assert!(app.problem.is_none() && app.save_errors.is_empty());
    app.store.delete(&app.list[app.current].name).unwrap();
    std::fs::remove_dir(dir.join("profiles")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
