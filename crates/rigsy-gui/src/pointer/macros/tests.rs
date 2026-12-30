use super::*;

fn press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn recorded(events: Vec<egui::Event>) -> (Vec<(u8, u8)>, usize) {
    let mut ui = MacroUi {
        recording: true,
        shown: true,
        ..Default::default()
    };
    let mut input = egui::RawInput {
        events,
        ..Default::default()
    };
    ui.capture(&mut input);
    let keys = ui.captured.iter().map(|s| match s {
        Step::Keys {
            modifiers, keys, ..
        } => (*modifiers, keys[0]),
        _ => unreachable!(),
    });
    (keys.collect(), input.events.len())
}

#[test]
fn records_shortcuts_the_toolkit_translates() {
    let ctrl = egui::Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    let release = |modifiers| egui::Event::Key {
        key: egui::Key::V,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers,
    };
    let c = (1, keys::usage("C").unwrap());
    let v = (1, keys::usage("V").unwrap());
    let z = (1, keys::usage("Z").unwrap());
    assert_eq!(recorded(vec![egui::Event::Copy]).0, [c]);
    assert_eq!(
        recorded(vec![egui::Event::Paste("x".into()), release(ctrl)]).0,
        [v]
    );
    assert_eq!(recorded(vec![release(ctrl)]).0, [v]);
    assert_eq!(recorded(vec![release(egui::Modifiers::NONE)]).0, []);
    assert_eq!(recorded(vec![press(egui::Key::Z, ctrl)]), (vec![z], 0));
}

#[test]
fn records_positions_not_characters() {
    let shift = egui::Modifiers {
        shift: true,
        ..Default::default()
    };
    let bang = egui::Event::Key {
        key: egui::Key::Exclamationmark,
        physical_key: Some(egui::Key::Num1),
        pressed: true,
        repeat: false,
        modifiers: shift,
    };
    assert_eq!(recorded(vec![bang]).0, [(2, keys::usage("1").unwrap())]);
}

#[test]
fn stops_recording_when_the_editor_is_gone() {
    let mut ui = MacroUi {
        recording: true,
        ..Default::default()
    };
    let mut input = egui::RawInput {
        events: vec![egui::Event::Copy],
        ..Default::default()
    };
    ui.capture(&mut input);
    assert!(!ui.recording && ui.captured.is_empty() && input.events.len() == 1);
}

#[test]
fn knows_the_keys_on_a_keyboard() {
    use egui::Key::*;
    for k in [
        A,
        Z,
        Num0,
        Num9,
        F1,
        F12,
        Space,
        Enter,
        Tab,
        Escape,
        Backspace,
        Delete,
        Insert,
        Home,
        End,
        PageUp,
        PageDown,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        ArrowDown,
        Minus,
        Equals,
        Comma,
        Period,
        Slash,
        Backslash,
        Semicolon,
        Quote,
        Backtick,
        OpenBracket,
        CloseBracket,
        CapsLock,
        NumLock,
        ScrollLock,
        PrintScreen,
    ] {
        assert!(usage_of(k).is_some(), "{k:?}");
    }
}
