mod cli;
mod settings;
mod themes;

use std::cell::RefCell;
use std::rc::Rc;

use gtk4 as gtk;
use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use vte4 as vte;
use vte4::prelude::*;

use crate::settings::Settings;

const APP_ID: &str = "org.siriusos.Capella";
const APP_NAME: &str = "Capella";

thread_local! {
    static CURRENT_APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
    static INITIAL_COMMAND: RefCell<Option<cli::Command>> = const { RefCell::new(None) };
}

struct App {
    window: adw::ApplicationWindow,
    tab_view: adw::TabView,
    settings: RefCell<Settings>,
    preferences_window: RefCell<Option<adw::Window>>,
}

fn main() -> gtk::glib::ExitCode {
    let action = match cli::parse(std::env::args().skip(1)) {
        Ok(action) => action,
        Err(message) => {
            eprintln!("capella: {message}");
            eprintln!("{}", cli::USAGE);
            return gtk::glib::ExitCode::new(2);
        }
    };
    match action {
        cli::Action::Version => {
            println!("capella {}", env!("CARGO_PKG_VERSION"));
            return gtk::glib::ExitCode::SUCCESS;
        }
        cli::Action::Help => {
            println!("{}", cli::USAGE);
            return gtk::glib::ExitCode::SUCCESS;
        }
        cli::Action::Launch(launch) => {
            let command = match launch {
                cli::Launch::Shell => None,
                cli::Launch::Command(command) => Some(command),
            };
            INITIAL_COMMAND.with(|slot| *slot.borrow_mut() = command);
        }
    }

    // A command launch must still run when another Capella instance is open.
    // Giving it a separate application instance lets it create its own window
    // and execute the command in that window's first tab instead of being
    // swallowed by single-instance activation.
    let flags = if INITIAL_COMMAND.with(|slot| slot.borrow().is_some()) {
        gio::ApplicationFlags::NON_UNIQUE
    } else {
        gio::ApplicationFlags::empty()
    };
    let application = adw::Application::builder()
        .application_id(APP_ID)
        .flags(flags)
        .build();
    application.connect_activate(activate);
    let program = std::env::args_os()
        .next()
        .unwrap_or_else(|| "capella".into());
    application.run_with_args_os(&[program])
}

fn activate(application: &adw::Application) {
    if let Some(app) = CURRENT_APP.with(|slot| slot.borrow().clone()) {
        app.window.present();
        return;
    }

    let app = App::new(application);
    CURRENT_APP.with(|slot| *slot.borrow_mut() = Some(app));
}

fn add_window_action(
    application: &adw::Application,
    window: &adw::ApplicationWindow,
    name: &str,
    accels: &[&str],
    callback: impl Fn() + 'static,
) {
    let action = gio::SimpleAction::new(name, None);
    action.connect_activate(move |_, _| callback());
    window.add_action(&action);
    application.set_accels_for_action(&format!("win.{name}"), accels);
}

impl App {
    fn new(application: &adw::Application) -> Rc<Self> {
        let window = adw::ApplicationWindow::builder()
            .application(application)
            .title(APP_NAME)
            .default_width(1000)
            .default_height(650)
            .build();
        window.set_size_request(480, 320);

        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&adw::WindowTitle::new(APP_NAME, "Terminal")));

        let new_tab_button = gtk::Button::from_icon_name("tab-new-symbolic");
        new_tab_button.set_tooltip_text(Some("New tab (Ctrl+Shift+T)"));
        header.pack_start(&new_tab_button);

        let menu = gio::Menu::new();
        menu.append(Some("New Tab"), Some("win.new-tab"));
        menu.append(Some("Close Tab"), Some("win.close-tab"));
        let edit = gio::Menu::new();
        edit.append(Some("Copy"), Some("win.copy"));
        edit.append(Some("Paste"), Some("win.paste"));
        edit.append(Some("Select All"), Some("win.select-all"));
        edit.append(Some("Reset"), Some("win.reset"));
        edit.append(Some("Clear Scrollback"), Some("win.clear-scrollback"));
        menu.append_section(None, &edit);
        let app_section = gio::Menu::new();
        app_section.append(Some("Preferences…"), Some("win.preferences"));
        app_section.append(Some("About Capella"), Some("win.about"));
        app_section.append(Some("Quit"), Some("win.quit"));
        menu.append_section(None, &app_section);
        let menu_button = gtk::MenuButton::new();
        menu_button.set_icon_name("open-menu-symbolic");
        menu_button.set_tooltip_text(Some("Main menu"));
        menu_button.set_menu_model(Some(&menu));
        header.pack_end(&menu_button);

        let tab_view = adw::TabView::new();
        tab_view.set_hexpand(true);
        tab_view.set_vexpand(true);
        let tab_bar = adw::TabBar::new();
        tab_bar.set_view(Some(&tab_view));
        tab_bar.set_autohide(false);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.add_top_bar(&tab_bar);
        toolbar.set_content(Some(&tab_view));
        window.set_content(Some(&toolbar));

        let app = Rc::new(Self {
            window,
            tab_view,
            settings: RefCell::new(Settings::load()),
            preferences_window: RefCell::new(None),
        });

        app.install_actions(application);
        app.connect_signals();

        let weak = Rc::downgrade(&app);
        new_tab_button.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.new_tab(None);
            }
        });

        let initial_command = INITIAL_COMMAND.with(|slot| slot.borrow_mut().take());
        app.new_tab(initial_command.as_ref());
        app.window.present();
        app
    }

    fn install_actions(self: &Rc<Self>, application: &adw::Application) {
        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "new-tab",
            &["<Control><Shift>t"],
            move || {
                if let Some(app) = weak.upgrade() {
                    app.new_tab(None);
                }
            },
        );

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "close-tab",
            &["<Control><Shift>w"],
            move || {
                if let Some(app) = weak.upgrade() {
                    app.close_current_tab();
                }
            },
        );

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "copy",
            &["<Control><Shift>c"],
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Some(terminal) = app.current_terminal() {
                        terminal.copy_clipboard_format(vte::Format::Text);
                    }
                }
            },
        );

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "paste",
            &["<Control><Shift>v"],
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Some(terminal) = app.current_terminal() {
                        terminal.paste_clipboard();
                    }
                }
            },
        );

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "select-all",
            &["<Control><Shift>a"],
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Some(terminal) = app.current_terminal() {
                        terminal.select_all();
                    }
                }
            },
        );

        let weak = Rc::downgrade(self);
        add_window_action(application, &self.window, "reset", &[], move || {
            if let Some(app) = weak.upgrade() {
                if let Some(terminal) = app.current_terminal() {
                    terminal.reset(true, true);
                }
            }
        });

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "clear-scrollback",
            &[],
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Some(terminal) = app.current_terminal() {
                        terminal.reset(false, true);
                    }
                }
            },
        );

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "preferences",
            &["<Control>comma"],
            move || {
                if let Some(app) = weak.upgrade() {
                    app.open_preferences();
                }
            },
        );

        let weak = Rc::downgrade(self);
        add_window_action(application, &self.window, "about", &[], move || {
            if let Some(app) = weak.upgrade() {
                app.show_about();
            }
        });

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "quit",
            &["<Control><Shift>q"],
            move || {
                if let Some(app) = weak.upgrade() {
                    app.window.close();
                }
            },
        );
    }

    fn connect_signals(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.tab_view.connect_close_page(move |view, page| {
            let last = view.n_pages() <= 1;
            view.close_page_finish(page, true);
            if last {
                if let Some(app) = weak.upgrade() {
                    app.window.close();
                }
            }
            gtk::glib::Propagation::Stop
        });

        self.tab_view.connect_selected_page_notify(move |view| {
            if let Some(page) = view.selected_page() {
                if let Ok(terminal) = page.child().downcast::<vte::Terminal>() {
                    terminal.grab_focus();
                }
            }
        });
    }

    fn new_tab(self: &Rc<Self>, command: Option<&cli::Command>) {
        let terminal = vte::Terminal::new();
        terminal.set_hexpand(true);
        terminal.set_vexpand(true);
        terminal.set_scrollback_lines(10_000);
        terminal.set_allow_hyperlink(true);
        apply_terminal_settings(&terminal, &self.settings.borrow());

        let page = self.tab_view.append(&terminal);
        page.set_title("Terminal");
        page.set_icon(Some(&gio::ThemedIcon::new("utilities-terminal-symbolic")));
        self.tab_view.set_selected_page(&page);
        terminal.grab_focus();

        let page_title = page.downgrade();
        terminal.connect_window_title_changed(move |terminal| {
            if let Some(page) = page_title.upgrade() {
                if let Some(title) = terminal.window_title() {
                    if !title.is_empty() {
                        page.set_title(title.as_str());
                    }
                }
            }
        });

        let weak = Rc::downgrade(self);
        let page_exit = page.downgrade();
        terminal.connect_child_exited(move |terminal, _| {
            if terminal.parent().is_none() {
                return;
            }
            let Some(app) = weak.upgrade() else {
                return;
            };
            if app.tab_view.n_pages() <= 1 {
                app.window.close();
            } else if let Some(page) = page_exit.upgrade() {
                app.tab_view.close_page(&page);
            }
        });

        let shell = std::env::var("SHELL")
            .ok()
            .filter(|shell| !shell.trim().is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        let argv = match command {
            Some(command) => command.argv(),
            None => vec![shell.as_str()],
        };
        let failure_heading = if command.is_some() {
            "Could not start the command"
        } else {
            "Could not start the shell"
        };
        let home = std::env::var("HOME")
            .ok()
            .filter(|home| !home.trim().is_empty())
            .unwrap_or_else(|| "/".into());
        let weak = Rc::downgrade(self);
        terminal.spawn_async(
            vte::PtyFlags::DEFAULT,
            Some(&home),
            &argv,
            &["TERM=xterm-256color", "COLORTERM=truecolor"],
            gtk::glib::SpawnFlags::DEFAULT,
            || {},
            -1,
            None::<&gio::Cancellable>,
            move |result| {
                if let Err(error) = result {
                    if let Some(app) = weak.upgrade() {
                        show_error(&app.window, failure_heading, &error.to_string());
                    }
                }
            },
        );
    }

    fn current_terminal(&self) -> Option<vte::Terminal> {
        self.tab_view
            .selected_page()
            .and_then(|page| page.child().downcast::<vte::Terminal>().ok())
    }

    fn close_current_tab(&self) {
        let Some(page) = self.tab_view.selected_page() else {
            return;
        };
        if self.tab_view.n_pages() <= 1 {
            self.window.close();
        } else {
            self.tab_view.close_page(&page);
        }
    }

    fn apply_settings(&self) {
        let settings = self.settings.borrow().clone();
        let pages = self.tab_view.pages();
        for index in 0..pages.n_items() {
            let Some(page) = pages
                .item(index)
                .and_then(|item| item.downcast::<adw::TabPage>().ok())
            else {
                continue;
            };
            if let Ok(terminal) = page.child().downcast::<vte::Terminal>() {
                apply_terminal_settings(&terminal, &settings);
            }
        }
    }

    fn save_settings(&self) {
        if let Err(error) = self.settings.borrow().save() {
            eprintln!("could not save Capella settings: {error}");
        }
    }

    fn open_preferences(self: &Rc<Self>) {
        if let Some(window) = self.preferences_window.borrow().clone() {
            window.present();
            return;
        }

        let window = adw::Window::builder()
            .title("Capella Preferences")
            .transient_for(&self.window)
            .modal(true)
            .default_width(520)
            .default_height(420)
            .build();
        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&adw::WindowTitle::new("Preferences", "")));

        let page = adw::PreferencesPage::new();
        let terminal_group = adw::PreferencesGroup::new();
        terminal_group.set_title("Terminal");

        let theme_names = themes::names().collect::<Vec<_>>();
        let theme_model = gtk::StringList::new(&theme_names);
        let theme_row = adw::ComboRow::new();
        theme_row.set_title("Color theme");
        theme_row.set_subtitle("Terminal palette; System keeps VTE's default colors");
        theme_row.set_model(Some(&theme_model));
        let current_theme = self.settings.borrow().theme.clone();
        let selected_theme = theme_names
            .iter()
            .position(|name| *name == current_theme.as_str())
            .unwrap_or(0);
        theme_row.set_selected(selected_theme as u32);
        terminal_group.add(&theme_row);

        let font_row = adw::SpinRow::with_range(8.0, 32.0, 1.0);
        font_row.set_title("Font size");
        font_row.set_subtitle("Terminal text size in points");
        font_row.set_value(self.settings.borrow().font_size as f64);
        terminal_group.add(&font_row);

        let blink_row = adw::SwitchRow::new();
        blink_row.set_title("Blink cursor");
        blink_row.set_active(self.settings.borrow().cursor_blink);
        terminal_group.add(&blink_row);

        let bell_row = adw::SwitchRow::new();
        bell_row.set_title("Audible bell");
        bell_row.set_active(self.settings.borrow().audible_bell);
        terminal_group.add(&bell_row);

        page.add(&terminal_group);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&page));
        window.set_content(Some(&toolbar));

        let weak = Rc::downgrade(self);
        theme_row.connect_selected_notify(move |row| {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let Some(name) = theme_names.get(row.selected() as usize).copied() else {
                return;
            };
            {
                let mut settings = app.settings.borrow_mut();
                if settings.theme == name {
                    return;
                }
                settings.theme = name.to_owned();
            }
            app.apply_settings();
            app.save_settings();
        });

        let weak = Rc::downgrade(self);
        font_row.connect_value_notify(move |row| {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let size = row.value().round().clamp(8.0, 32.0) as i32;
            {
                let mut settings = app.settings.borrow_mut();
                if settings.font_size == size {
                    return;
                }
                settings.font_size = size;
            }
            app.apply_settings();
            app.save_settings();
        });

        let weak = Rc::downgrade(self);
        blink_row.connect_active_notify(move |row| {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let active = row.is_active();
            {
                let mut settings = app.settings.borrow_mut();
                if settings.cursor_blink == active {
                    return;
                }
                settings.cursor_blink = active;
            }
            app.apply_settings();
            app.save_settings();
        });

        let weak = Rc::downgrade(self);
        bell_row.connect_active_notify(move |row| {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let active = row.is_active();
            {
                let mut settings = app.settings.borrow_mut();
                if settings.audible_bell == active {
                    return;
                }
                settings.audible_bell = active;
            }
            app.apply_settings();
            app.save_settings();
        });

        let weak = Rc::downgrade(self);
        window.connect_close_request(move |_| {
            if let Some(app) = weak.upgrade() {
                *app.preferences_window.borrow_mut() = None;
            }
            gtk::glib::Propagation::Proceed
        });

        *self.preferences_window.borrow_mut() = Some(window.clone());
        window.present();
    }

    fn show_about(&self) {
        let about = adw::AboutWindow::builder()
            .application_name(APP_NAME)
            .application_icon(APP_ID)
            .developer_name("Sirius OS")
            .version(env!("CARGO_PKG_VERSION"))
            .comments(
                "Native terminal emulator for Sirius OS.\n\nBuilt with GTK4, libadwaita, and VTE.",
            )
            .website("https://github.com/jonathonp3/sirius-os-terminal")
            .license_type(gtk::License::MitX11)
            .build();
        about.set_transient_for(Some(&self.window));
        about.set_modal(true);
        about.present();
    }
}

fn apply_terminal_settings(terminal: &vte::Terminal, settings: &Settings) {
    let font = gtk::pango::FontDescription::from_string(&format!(
        "Monospace {}",
        settings.font_size.clamp(8, 32)
    ));
    terminal.set_font(Some(&font));
    terminal.set_cursor_blink_mode(if settings.cursor_blink {
        vte::CursorBlinkMode::On
    } else {
        vte::CursorBlinkMode::Off
    });
    terminal.set_audible_bell(settings.audible_bell);
    apply_theme(terminal, &settings.theme);
}

fn apply_theme(terminal: &vte::Terminal, theme_name: &str) {
    if let Some(theme) = themes::find(theme_name).and_then(themes::Theme::resolve) {
        let palette = theme.palette.iter().collect::<Vec<_>>();
        terminal.set_colors(Some(&theme.foreground), Some(&theme.background), &palette);
        terminal.set_color_cursor_foreground(theme.cursor_foreground.as_ref());
        terminal.set_color_cursor(theme.cursor_background.as_ref());
    } else {
        // `System` (and any unrecognised value) restores VTE's built-in
        // colors, including the default foreground, background, and palette.
        terminal.set_colors(None, None, &[]);
        terminal.set_color_cursor_foreground(None);
        terminal.set_color_cursor(None);
    }
}

fn show_error(parent: &impl IsA<gtk::Window>, heading: &str, message: &str) {
    let dialog = adw::MessageDialog::new(Some(parent), Some(heading), Some(message));
    dialog.set_modal(true);
    dialog.add_response("close", "Close");
    dialog.set_default_response(Some("close"));
    dialog.set_close_response("close");
    dialog.present();
}
