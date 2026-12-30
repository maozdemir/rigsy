use super::*;
use crate::home::tests::{click, context, frame};
use egui::{accesskit, Event, FullOutput, Key, Modifiers};
use rigsy_core::{
    apps::{self, Scope},
    protocol::dart::{Buttons, Macro, Step},
};

fn demo(ctx: &egui::Context, label: &str) -> App {
    let dir = std::env::temp_dir().join(format!("rigsy-review-{}-{label}", std::process::id()));
    let mut app = App::new(
        true,
        app_scope::AppScope::new(true),
        dir,
        Arc::default(),
        ctx,
        #[cfg(windows)]
        None,
    );
    app.manager.settle();
    let mut base = Profile::new("Default");
    apps::add(&mut base, "Game", ["game.exe"]).unwrap();
    app.list[app.current] = base;
    app
}

fn nodes(output: FullOutput) -> Vec<(accesskit::NodeId, accesskit::Node)> {
    output.platform_output.accesskit_update.unwrap().nodes
}

fn shows_text(output: &FullOutput, prefix: &str) -> bool {
    output.shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text().starts_with(prefix))
    })
}

#[test]
fn set_app_dpi_shows_the_everywhere_question() {
    let ctx = context();
    let mut app = demo(&ctx, "dpi-question");
    let d = app
        .manager
        .devices()
        .into_iter()
        .find(|d| d.model.has_pointer_settings())
        .unwrap();
    app.select_scope(Scope::App("Game".into()));
    app.tab = Tab::Sensitivity;
    let mut draw = |events| frame(&ctx, events, |ui| app.device_page(ui, &d));
    let first = draw(vec![]);
    draw(click(first, "Set DPI"));
    let next = draw(vec![]);
    let question = format!("What should {} be in other apps?", Setting::Dpi.label());
    assert!(shows_text(&next, &question));
}

#[test]
fn app_row_undo_restores_inheritance_for_the_first_live_dpi_edit() {
    let ctx = context();
    let mut app = demo(&ctx, "dpi-undo");
    let d = app
        .manager
        .devices()
        .into_iter()
        .find(|d| d.model.has_live_pointer())
        .unwrap();
    let game = Scope::App("Game".into());
    app.select_scope(game.clone());
    let draw = |app: &mut App, events| {
        frame(&ctx, events, |ui| {
            app.home(ui, std::slice::from_ref(&d));
        })
    };
    let first = draw(&mut app, vec![]);
    draw(&mut app, click(first, "DPI"));
    let choices = draw(&mut app, vec![]);
    draw(&mut app, click(choices, "1400 DPI"));
    assert!(apps::is_own(
        &app.list[app.current],
        &game,
        &d.id,
        Setting::LiveDpi
    ));
    let edited = draw(&mut app, vec![]);
    draw(&mut app, click(edited, "Undo"));
    let base = &mut app.list[app.current];
    assert!(!apps::is_own(base, &game, &d.id, Setting::LiveDpi));
    base.devices.entry(d.id.clone()).or_default().live_pointer =
        Some(rigsy_core::profile::LivePointer {
            dpi: Some(1800),
            ..Default::default()
        });
    assert_eq!(
        app.selected_profile().devices[&d.id]
            .live_pointer
            .unwrap()
            .dpi,
        Some(1800)
    );
}

#[test]
fn app_sound_engine_undo_restores_both_settings_it_changed() {
    let ctx = context();
    let mut app = demo(&ctx, "sound-undo");
    let d = app
        .manager
        .devices()
        .into_iter()
        .find(|d| sound::supports(d))
        .unwrap();
    app.list[app.current]
        .devices
        .entry(d.id.clone())
        .or_default()
        .sound = Some(rigsy_core::profile::SoundPrefs {
        paused: true,
        ..Default::default()
    });
    let game = Scope::App("Game".into());
    app.select_scope(game.clone());
    let draw = |app: &mut App, events| {
        frame(&ctx, events, |ui| app.home(ui, std::slice::from_ref(&d)))
    };
    let first = draw(&mut app, vec![]);
    draw(&mut app, click(first, "Sound engine"));
    let settings = [Setting::SoundEngine, Setting::Surround];
    for setting in settings {
        assert!(apps::is_own(&app.list[app.current], &game, &d.id, setting));
    }
    let edited = draw(&mut app, vec![]);
    draw(&mut app, click(edited, "Undo"));
    for setting in settings {
        assert!(
            !apps::is_own(&app.list[app.current], &game, &d.id, setting),
            "{setting:?}"
        );
    }
}

#[test]
fn rename_everywhere_updates_app_overrides_and_one_undo_restores_them() {
    let ctx = context();
    let mut app = demo(&ctx, "macro-rename");
    let d = app
        .manager
        .devices()
        .into_iter()
        .find(|d| d.model.has_pointer_settings())
        .unwrap();
    app.tab = Tab::Macros;
    let base = &mut app.list[app.current];
    let own = apps::add(base, "Own", ["own.exe"]).unwrap();
    let game = Scope::App("Game".into());
    let item = Macro {
        name: "Old".into(),
        repeat: Default::default(),
        steps: vec![Step::Scroll {
            notches: 1,
            wait_ms: 0,
        }],
    };
    base.macros.push(item.clone());
    base.devices.entry(d.id.clone()).or_default().buttons = Some(Buttons {
        forward: Binding::Macro("Old".into()),
        ..Buttons::default()
    });
    for scope in [&game, &own] {
        let mut edited = apps::effective(base, scope).unwrap();
        edited
            .devices
            .get_mut(&d.id)
            .unwrap()
            .buttons
            .as_mut()
            .unwrap()
            .back = Binding::Macro("Old".into());
        if scope == &own {
            edited.macros[0].steps = vec![Step::Scroll {
                notches: 2,
                wait_ms: 0,
            }];
        }
        apps::set_for(base, scope, &edited).unwrap();
    }
    base.app_settings[0]
        .devices
        .get_mut(&d.id)
        .unwrap()
        .get_mut(Setting::Buttons.key())
        .unwrap()
        .as_table_mut()
        .unwrap()
        .insert("future-button".into(), true.into());
    let before = base.clone();
    app.commit();
    let draw = |app: &mut App, events| frame(&ctx, events, |ui| app.device_page(ui, &d));
    let (target_node, _) = nodes(draw(&mut app, vec![]))
        .into_iter()
        .find(|(_, node)| {
            node.label() == Some("Macro name") && node.role() == egui::Role::TextInput
        })
        .unwrap();
    draw(
        &mut app,
        vec![Event::AccessKitActionRequest(accesskit::ActionRequest {
            action: accesskit::Action::Focus,
            target_tree: accesskit::TreeId::ROOT,
            target_node,
            data: None,
        })],
    );
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    draw(
        &mut app,
        vec![key(Key::A, Modifiers::COMMAND), Event::Text("New".into())],
    );
    draw(&mut app, vec![key(Key::Tab, Modifiers::NONE)]);
    let base = &app.list[app.current];
    assert_eq!(base.macros[0].name, "New");
    assert_eq!(
        base.devices[&d.id].buttons.as_ref().unwrap().forward,
        Binding::Macro("New".into())
    );
    let back = |scope| {
        apps::effective(base, scope).unwrap().devices[&d.id]
            .buttons
            .as_ref()
            .unwrap()
            .back
            .clone()
    };
    assert_eq!(back(&game), Binding::Macro("New".into()));
    assert_eq!(back(&own), Binding::Macro("Old".into()));
    assert_eq!(
        base.app_settings[0].devices[&d.id][Setting::Buttons.key()]["future-button"].as_bool(),
        Some(true),
    );
    app.step_history(true);
    assert_eq!(app.list[app.current], before);
}

#[test]
fn every_setting_has_a_real_marker_and_reset_row() {
    let mut missing = Vec::new();
    let ctx = context();
    let mut app = demo(&ctx, "setting-rows");
    let devices = app.manager.devices();
    app.select_scope(Scope::App("Game".into()));
    for setting in Setting::DEVICE_SETTINGS
        .iter()
        .copied()
        .chain([Setting::Macros])
    {
        let rule = &mut app.list[app.current].app_settings[0];
        rule.macros = (setting == Setting::Macros).then(Vec::new);
        rule.devices.clear();
        for device in &devices {
            // Ownership is the only value consumed by the marker. Render with
            // independent, valid device configurations below.
            rule.devices
                .entry(device.id.clone())
                .or_default()
                .insert(setting.key().into(), true.into());
        }
        let mut found = false;
        for device in &devices {
            let st = device.status();
            let mut config = DeviceConfig {
                pointer: device.model.has_pointer_settings().then(Default::default),
                lighting: device.model.has_lights().then(|| {
                    Lighting::single(rigsy_core::effects::Effect::Solid { color: Rgb::WHITE })
                }),
                ..Default::default()
            };
            for (tab, _) in Tab::of(device)
                .into_iter()
                .filter(|(tab, _)| *tab != Tab::Memory)
            {
                app.tab = tab;
                let mut draw = |events| {
                    let mut action = None;
                    let mut output = ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                vec2(900.0, 1600.0),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ui| {
                            ui.push_id((&device.id, tab as u8, setting.key()), |ui| {
                                action = app
                                    .scope_rows(ui, &device.id, |app, ui| {
                                        app.device_section(
                                            ui,
                                            device,
                                            &st,
                                            &mut config,
                                            &mut Vec::new(),
                                        );
                                    })
                                    .1;
                            });
                        },
                    );
                    output.textures_delta.clear();
                    (output, action)
                };
                let (mut output, _) = draw(vec![]);
                if tab == Tab::Audio
                    && sound::supports(device)
                    && matches!(
                        setting,
                        Setting::Room
                            | Setting::Distance
                            | Setting::FrontWidth
                            | Setting::RearWidth
                    )
                {
                    draw(click(output, "Surround settings"));
                    output = draw(vec![]).0;
                }
                if shows_text(&output, "Everywhere:") {
                    found = nodes(output).into_iter().any(|(target_node, node)| {
                        if node.label() != Some("Reset")
                            || !node.supports_action(accesskit::Action::Click)
                        {
                            return false;
                        }
                        let (_, action) = draw(vec![Event::AccessKitActionRequest(
                            accesskit::ActionRequest {
                                action: accesskit::Action::Click,
                                target_tree: accesskit::TreeId::ROOT,
                                target_node,
                                data: None,
                            },
                        )]);
                        matches!(action, Some(ScopeEdit::Reset(reset)) if reset == setting)
                    });
                }
                if found {
                    break;
                }
            }
            if found {
                break;
            }
        }
        if !found {
            missing.push(setting);
        }
    }
    let device = devices
        .iter()
        .find(|d| d.model.has_pointer_settings())
        .unwrap();
    let rule = &mut app.list[app.current].app_settings[0];
    rule.devices
        .entry(device.id.clone())
        .or_default()
        .insert(Setting::Brightness.key().into(), true.into());
    let output = frame(&ctx, vec![], |ui| {
        app.scope_rows(ui, &device.id, |_, ui| {
            pointer::onboard(
                ui,
                &mut DeviceConfig::default(),
                &device.status(),
                false,
                true,
            );
        });
    });
    let stored_marker = shows_text(&output, "Everywhere:");
    assert!(
        missing.is_empty() && !stored_marker,
        "missing rows: {missing:?}; stored brightness marker: {stored_marker}"
    );
}

#[test]
fn a_rename_never_points_an_app_at_its_own_macro() {
    let mut profile = Profile::new("Everywhere");
    let mut app = apps::App::new("Game", ["game.exe"]);
    app.macros = Some(vec![rigsy_core::protocol::dart::Macro {
        name: "Cure".into(),
        repeat: Default::default(),
        steps: Vec::new(),
    }]);
    app.hidden_macros.insert("Heal".into());
    profile.app_settings.push(app);

    assert_eq!(app_with_own_macro(&profile, "Cure"), Some("Game"));
    assert_eq!(app_with_own_macro(&profile, "Mend"), None);
    rename_app_bindings(&mut profile, "Heal", "Mend");
    let hidden = &profile.app_settings[0].hidden_macros;
    assert!(hidden.contains("Mend") && !hidden.contains("Heal"));
}
