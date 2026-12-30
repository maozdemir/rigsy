mod instance;
mod native_window;
mod registry;

pub use instance::Instance;
use native_window::NativeWindow;
use registry::Registry;

use crate::{
    icon,
    lifecycle::{close_action, CloseAction, CloseRequest, TrayWatchdog},
    startup::Startup,
    App,
};
use eframe::{egui, Frame};
use rigsy_core::profile::{OnClose, Settings};
use std::{cell::RefCell, rc::Rc, time::Instant};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

const TITLE: &str = "Rigsy";

pub struct Desktop {
    instance: Instance,
    window: Option<NativeWindow>,
    tray: Option<Tray>,
    tray_watchdog: TrayWatchdog,
    pub startup: Startup,
    pub asking: bool,
}

impl Desktop {
    pub fn new(instance: Instance, start_hidden: bool, ctx: &egui::Context) -> Self {
        let window = NativeWindow::attach(ctx);
        let tray = window.as_ref().and_then(|_| Tray::new().ok());
        let desktop = Self {
            instance,
            window,
            tray,
            tray_watchdog: TrayWatchdog::default(),
            startup: Startup::default(),
            asking: false,
        };
        if start_hidden {
            desktop.hide();
        }
        desktop
    }

    pub fn load_startup(&mut self, settings: &mut Settings) -> std::io::Result<()> {
        let exe = std::env::current_exe()?;
        self.startup = Startup::load(&mut Registry, Some(&exe), settings)?;
        Ok(())
    }

    pub fn change_startup(
        &mut self,
        settings: &mut Settings,
        enabled: bool,
    ) -> std::io::Result<()> {
        self.startup.set(&mut Registry, settings, enabled)
    }

    pub fn refresh_startup(&mut self) {
        self.startup.refresh(&mut Registry);
    }

    pub fn hidden(&self) -> bool {
        self.window.as_ref().is_some_and(NativeWindow::hidden)
    }

    pub fn tray_ready(&self) -> bool {
        self.tray.as_ref().is_some_and(Tray::ready)
    }

    pub fn hide(&self) -> bool {
        self.window
            .as_ref()
            .is_some_and(|window| self.tray_ready() && window.hide())
    }

    pub fn show(&self) {
        if let Some(window) = &self.window {
            window.open();
        }
    }

    pub fn poll(&mut self, setting: OnClose, ctx: &egui::Context) -> bool {
        let mut open = self.instance.take_open();
        let mut quit = false;
        if let Some(tray) = &self.tray {
            for event in MenuEvent::receiver().try_iter() {
                open |= event.id == *tray.open.id();
                quit |= event.id == *tray.quit.id();
            }
            for event in TrayIconEvent::receiver().try_iter() {
                if event.id() == tray.icon.id() {
                    open |= matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } | TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        }
                    );
                }
            }
        }
        if let Some(window) = &self.window {
            let request = window.take_request();
            let request = if quit { Some(CloseRequest::Quit) } else { request };
            if let Some(request) = request {
                match close_action(request, setting, self.tray_ready()) {
                    CloseAction::Ask => self.asking = true,
                    CloseAction::Hide => self.asking = !self.hide(),
                    CloseAction::Quit => {
                        self.asking = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        return true;
                    }
                }
                open |= self.asking;
            }
            let tray_lost = self.tray_watchdog.should_show(
                !open && window.hidden(),
                Instant::now(),
                || self.tray.as_ref().is_some_and(Tray::ready),
            );
            if open || tray_lost {
                window.open();
            }
        } else if open {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        false
    }

    pub fn update_tooltip(&mut self, release: Option<&rigsy_core::updater::Release>) {
        if let Some(tray) = &mut self.tray {
            let tip = release.map_or_else(
                || TITLE.to_owned(),
                |release| format!("Rigsy: version {} is available", release.version),
            );
            if tip != tray.tip && tray.icon.set_tooltip(Some(&tip)).is_ok() {
                tray.tip = tip;
            }
        }
    }
}

struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    quit: MenuItem,
    tip: String,
}

impl Tray {
    fn new() -> anyhow::Result<Self> {
        let menu = Menu::new();
        let open = MenuItem::new("Open Rigsy", true, None);
        let quit = MenuItem::new("Quit", true, None);
        menu.append_items(&[&open, &quit])?;
        let mark = icon();
        let icon = TrayIconBuilder::new()
            .with_icon(Icon::from_rgba(mark.rgba, mark.width, mark.height)?)
            .with_tooltip(TITLE)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            icon,
            open,
            quit,
            tip: TITLE.into(),
        })
    }

    fn ready(&self) -> bool {
        // Building can succeed before Explorer is ready. A successful shell
        // modification confirms this icon is present. tray-icon re-adds it on TaskbarCreated.
        self.icon.set_tooltip(Some(&self.tip)).is_ok()
    }
}

/// Shares the app with the synchronous Windows end-session handler on this thread.
pub struct WindowApp(Rc<RefCell<App>>);

impl WindowApp {
    pub fn new(app: App) -> Self {
        let app = Rc::new(RefCell::new(app));
        if let Some(window) = app
            .borrow()
            .desktop
            .as_ref()
            .and_then(|desktop| desktop.window.as_ref())
        {
            window.bind(&app);
        }
        Self(app)
    }
}

impl eframe::App for WindowApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut Frame) {
        self.0.borrow_mut().logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.0.borrow_mut().ui(ui, frame);
        let dialog = self.0.borrow_mut().profile_file.take();
        if let Some(dialog) = dialog {
            // The native picker has its own message loop. Keep the app available
            // so WM_ENDSESSION can save and restore sound during the dialog.
            if let Some(path) = dialog.choose() {
                let mut app = self.0.borrow_mut();
                if !app.stopping {
                    let action = dialog.finish(&path, &app.list);
                    app.handle(action);
                }
            }
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.0.borrow_mut().raw_input_hook(ctx, input);
    }

    fn on_exit(&mut self, glow: Option<&eframe::glow::Context>) {
        self.0.borrow_mut().on_exit(glow);
    }
}
