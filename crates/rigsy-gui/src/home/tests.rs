use super::*;
use egui::{accesskit, pos2, vec2, Context, Event, FullOutput, RawInput, Rect, Shape};
use rigsy_core::apps::{App as AppRule, Scope};

pub(crate) fn context() -> Context {
    let ctx = Context::default();
    ctx.enable_accesskit();
    crate::ui::install(&ctx);
    ctx
}

pub(crate) fn frame(ctx: &Context, events: Vec<Event>, body: impl FnMut(&mut Ui)) -> FullOutput {
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 700.0))),
            events,
            ..Default::default()
        },
        body,
    );
    output.textures_delta.clear();
    output
}

pub(crate) fn click(output: FullOutput, label: &str) -> Vec<Event> {
    let (target, _) = output.platform_output.accesskit_update.unwrap().nodes.into_iter()
        .find(|(_, node)| node.label() == Some(label) && node.supports_action(accesskit::Action::Click))
        .unwrap_or_else(|| panic!("missing clickable control: {label}"));
    vec![Event::AccessKitActionRequest(accesskit::ActionRequest {
        action: accesskit::Action::Click,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    })]
}

fn rail(output: FullOutput) -> egui::Pos2 {
    output.shapes.iter().find_map(|shape| match &shape.shape {
        Shape::Rect(rect) if rect.rect.width() == 180.0 && rect.rect.height() == 4.0 => {
            Some(pos2(rect.rect.right() - 28.0, rect.rect.center().y))
        }
        _ => None,
    }).expect("slider rail")
}

fn pointer(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    }
}

fn scopes() -> [Scope; 2] {
    [Scope::Everywhere, Scope::App("Game".into())]
}

fn demo_status() -> Status {
    let manager = Manager::start(Source::Demo);
    manager.settle();
    manager.devices().first().unwrap().status()
}

#[test]
fn home_dpi_edit_activates_the_shown_stage_and_undo_restores_its_dpi() {
    for scope in scopes() {
        let ctx = context();
        let mut edits = RowEdit::default();
        let old = Pointer::default();
        let stage = (old.active_stage + 1) % old.stages.len();
        let mut config = DeviceConfig {
            pointer: Some(old.clone()),
            ..Default::default()
        };
        config.pointer.as_mut().unwrap().stages[stage].enabled = false;
        let old = config.pointer.clone().unwrap();
        let mut status = demo_status();
        status.active_stage = Some(stage as u8);
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                ScopedRows::new(&Profile::default(), &scope, &Scope::Everywhere, "mouse", None)
                    .show(ui, |ui| QuickControls::show(ui, |rows| {
                        stage_dpi(rows, &mut edits, &mut config, &status);
                    }));
            })
        };
        let pos = rail(draw(vec![]));
        draw(vec![Event::PointerMoved(pos), pointer(pos, true)]);
        draw(vec![pointer(pos, false)]);
        let undo = draw(vec![]);
        let changed = config.pointer.as_ref().unwrap();
        assert_eq!(changed.active_stage, stage, "{scope:?}");
        assert!(changed.stages[stage].enabled);
        assert_ne!(changed.stages[stage].dpi, old.stages[stage].dpi);
        frame(&ctx, click(undo, "Undo"), |ui| {
            ScopedRows::new(&Profile::default(), &scope, &Scope::Everywhere, "mouse", None)
                .show(ui, |ui| QuickControls::show(ui, |rows| {
                    stage_dpi(rows, &mut edits, &mut config, &status);
                }));
        });
        // The mouse is still on the shown stage, so Undo must not move it.
        let mut expected = old;
        expected.active_stage = stage;
        expected.stages[stage].enabled = true;
        assert_eq!(config.pointer, Some(expected));
    }
}

#[test]
fn abandoned_slider_drag_is_discarded_when_the_row_returns() {
    let ctx = context();
    let mut writes = Vec::new();
    let mut draw = |events, shown| {
        frame(&ctx, events, |ui| {
            if shown {
                writes.extend(slider_value(ui, "DPI", 1200, 400..=3200));
            }
        })
    };
    let pos = rail(draw(vec![], true));
    draw(vec![Event::PointerMoved(pos), pointer(pos, true)], true);
    draw(vec![pointer(pos, false)], false);
    draw(vec![], true);
    assert!(writes.is_empty(), "{writes:?}");
}

#[test]
fn opening_home_preserves_off_step_dpi() {
    let status = demo_status();
    for scope in scopes() {
        let ctx = context();
        let mut edits = RowEdit::default();
        let mut pointer = Pointer::default();
        pointer.stages[pointer.active_stage].dpi = 1234;
        let mut config = DeviceConfig { pointer: Some(pointer), ..Default::default() };
        let old = config.clone();
        frame(&ctx, vec![], |ui| {
            ScopedRows::new(&Profile::default(), &scope, &Scope::Everywhere, "mouse", None)
                .show(ui, |ui| QuickControls::show(ui, |rows| {
                    stage_dpi(rows, &mut edits, &mut config, &status);
                }));
        });
        assert_eq!(config, old, "{scope:?}");
    }
}

#[test]
fn first_monitor_edit_undo_writes_the_reported_value() {
    let manager = Manager::start(Source::Demo);
    manager.settle();
    let devices = manager.devices();
    let device = devices.iter().find(|d| d.id == "cloud-iii-wireless").unwrap();
    for scope in scopes() {
        let ctx = context();
        let mut edits = RowEdit::default();
        let mut config = DeviceConfig::default();
        let mut st = device.status();
        st.sidetone = Some(true);
        let sound = engine::Engine::start(true).status();
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                ScopedRows::new(&Profile::default(), &scope, &Scope::Everywhere, &device.id, None)
                    .show(ui, |ui| QuickControls::show(ui, |rows| {
                        quick_audio(rows, &mut edits, &mut config, device, &st, &sound, 3);
                    }));
            })
        };
        let first = draw(vec![]);
        draw(click(first, "Mic monitoring"));
        let undo = draw(vec![]);
        draw(click(undo, "Undo"));
        assert_eq!(config.headset.and_then(|headset| headset.sidetone), Some(true), "{scope:?}");
    }
}

#[test]
fn first_live_dpi_edit_undo_writes_the_reported_value() {
    let manager = Manager::start(Source::Demo);
    manager.settle();
    let devices = manager.devices();
    let device = devices.iter().find(|d| d.model.has_live_pointer()).unwrap();
    let mut status = device.status();
    status.live_pointer.choices.as_mut().unwrap().values = vec![
        DpiValue::Single(status.live_pointer.dpi.unwrap()),
        DpiValue::Single(1400),
    ];
    let reported = status.live_pointer.dpi.unwrap();
    for scope in scopes() {
        let ctx = context();
        let mut config = DeviceConfig::default();
        let mut edits = RowEdit::default();
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                ScopedRows::new(&Profile::default(), &scope, &Scope::Everywhere, &device.id, None)
                    .show(ui, |ui| QuickControls::show(ui, |rows| {
                        live_dpi(rows, &mut edits, &mut config, &status);
                    }));
            })
        };
        let first = draw(vec![]);
        draw(click(first, "DPI"));
        let choices = draw(vec![]);
        draw(click(choices, "1400 DPI"));
        let undo = draw(vec![]);
        draw(click(undo, "Undo"));
        assert_eq!(config.live_pointer.and_then(|prefs| prefs.dpi), Some(reported), "{scope:?}");
    }
}

#[test]
fn first_polling_rate_edit_undo_writes_the_reported_value() {
    let manager = Manager::start(Source::Demo);
    manager.settle();
    let devices = manager.devices();
    let mut live = devices
        .iter()
        .find(|d| d.model.has_live_pointer())
        .unwrap()
        .status()
        .live_pointer;
    live.interval_ms = Some(2);
    for scope in scopes() {
        let ctx = context();
        let mut config = DeviceConfig::default();
        let mut edits = RowEdit::default();
        let mut draw = |events| {
            frame(&ctx, events, |ui| {
                ScopedRows::new(
                    &Profile::default(),
                    &scope,
                    &Scope::Everywhere,
                    "mouse",
                    None,
                )
                .show(ui, |ui| {
                    QuickControls::show(ui, |rows| {
                        crate::live_pointer::quick_rate(rows, &mut edits, &mut config, &live);
                    })
                });
            })
        };
        let first = draw(vec![]);
        draw(click(first, "Polling rate"));
        let options = draw(vec![]);
        draw(click(options, "250 Hz (4 ms)"));
        let edited = draw(vec![]);
        draw(click(edited, "Undo"));
        assert_eq!(
            config.live_pointer.unwrap().interval_ms,
            Some(2),
            "{scope:?}"
        );
    }
}

#[test]
fn home_lighting_switch_enables_all_disabled_layers() {
    let ctx = context();
    let mut lights = default_lights();
    lights.layers.push(lights.layers[0].clone());
    for layer in &mut lights.layers {
        layer.enabled = false;
    }
    let mut lights = Some(lights);
    assert_eq!(light_label(&lights), "Off");
    let first = frame(&ctx, vec![], |ui| toggle_lights(ui, &mut lights));
    frame(&ctx, click(first, "Lighting"), |ui| {
        toggle_lights(ui, &mut lights)
    });
    assert!(lights.unwrap().layers.iter().all(|layer| layer.enabled));
}

#[test]
fn lighting_tab_can_turn_on_and_edit_while_off() {
    use crate::lighting::{self, LightUi};
    let layout = rigsy_core::layout::LayoutId::Origins.get();
    let ctx = context();
    let mut ui_state = LightUi::default();
    let mut lighting = default_lights();
    lighting.off = true;
    let mut config = DeviceConfig {
        lighting: Some(lighting),
        ..Default::default()
    };
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            lighting::show(ui, &mut ui_state, &mut config, layout);
        })
    };
    let first = draw(vec![]);
    draw(click(first, "Turn on"));
    assert!(!config.lighting.as_ref().unwrap().off);

    config.lighting.as_mut().unwrap().off = true;
    let mut draw = |events| {
        frame(&ctx, events, |ui| {
            lighting::show(ui, &mut ui_state, &mut config, layout);
        })
    };
    let first = draw(vec![]);
    draw(click(first, "Lighting effect"));
    let choices = draw(vec![]);
    draw(click(choices, "Paint"));
    assert!(ui_state.painting(&config));
    assert!(!config.lighting.as_ref().unwrap().off);

    config.lighting.as_mut().unwrap().off = true;
    ui_state.touch(
        &mut config,
        crate::stage::Touch::Hit(vec!["A".into()]),
        false,
    );
    assert!(!config.lighting.unwrap().off);
}

#[test]
fn lighting_off_survives_a_profile_reload_and_restores_the_exact_setup() {
    for scope in scopes() {
        let mut profile = Profile::new("Default");
        profile.app_settings.push(AppRule::new("Game", ["game.exe"]));
        let mut original = default_lights();
        original.brightness = 0.37;
        let mut disabled = original.layers[0].clone();
        disabled.enabled = false;
        original.layers.push(disabled);
        profile.devices.entry("mouse".into()).or_default().lighting = Some(original.clone());

        let change = |profile: &mut Profile| {
            let ctx = context();
            let mut edited = rigsy_core::apps::effective(profile, &scope).unwrap();
            let lights = &mut edited.devices.get_mut("mouse").unwrap().lighting;
            let first = frame(&ctx, vec![], |ui| toggle_lights(ui, lights));
            frame(&ctx, click(first, "Lighting"), |ui| toggle_lights(ui, lights));
            rigsy_core::apps::set_for(profile, &scope, &edited).unwrap();
        };
        change(&mut profile);
        let off = rigsy_core::apps::effective(&profile, &scope).unwrap();
        let lights = &off.devices["mouse"].lighting;
        assert_eq!(light_label(lights), "Off");
        let lights = lights.as_ref().unwrap();
        assert_eq!(lights.layers, original.layers);
        assert_eq!(lights.brightness, original.brightness);
        let layout = rigsy_core::catalog::by_slug("pulsefire-dart").unwrap().layout();
        assert!(lights.render(layout, 0.0).iter().all(|color| *color == Rgb::BLACK));
        let path = std::env::temp_dir().join(format!("rigsy-lighting-test-{}.toml", std::process::id()));
        rigsy_core::profile::save_profile(&path, &profile).unwrap();
        profile = rigsy_core::profile::read_profile(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        change(&mut profile);
        let on = rigsy_core::apps::effective(&profile, &scope).unwrap();
        assert_eq!(on.devices["mouse"].lighting, Some(original), "{scope:?}");
    }
}
