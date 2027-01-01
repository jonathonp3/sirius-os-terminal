mod agent;
mod cli;
mod settings;
mod themes;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4 as gtk;
use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use vte4 as vte;
use vte4::prelude::*;

use crate::settings::{SavedTab, Settings};

const APP_ID: &str = "org.siriusos.Capella";
const APP_NAME: &str = "Capella";

thread_local! {
    static CURRENT_APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
    static INITIAL_COMMAND: RefCell<Option<cli::Command>> = const { RefCell::new(None) };
    static THEME_OVERLAY_PROVIDER: RefCell<Option<gtk::CssProvider>> =
        const { RefCell::new(None) };
    static THEME_MATCHING_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

struct BundledTheme {
    name: &'static str,
    light: Option<&'static str>,
    dark: &'static str,
}

const BUNDLED_THEMES: &[BundledTheme] = &[
    BundledTheme {
        name: "Sweet",
        light: Some(include_str!("../themes/libadwaita/Sweet/light.css")),
        dark: include_str!("../themes/libadwaita/Sweet/dark.css"),
    },
    BundledTheme {
        name: "Sweet-Ambar",
        light: Some(include_str!("../themes/libadwaita/Sweet-Ambar/light.css")),
        dark: include_str!("../themes/libadwaita/Sweet-Ambar/dark.css"),
    },
    BundledTheme {
        name: "Sweet-Ambar-Blue",
        light: Some(include_str!(
            "../themes/libadwaita/Sweet-Ambar-Blue/light.css"
        )),
        dark: include_str!("../themes/libadwaita/Sweet-Ambar-Blue/dark.css"),
    },
    BundledTheme {
        name: "Sweet-Ambar-Blue-Dark",
        light: None,
        dark: include_str!("../themes/libadwaita/Sweet-Ambar-Blue-Dark/dark.css"),
    },
    BundledTheme {
        name: "Sweet-Dark",
        light: None,
        dark: include_str!("../themes/libadwaita/Sweet-Dark/dark.css"),
    },
    BundledTheme {
        name: "Sweet-mars",
        light: None,
        dark: include_str!("../themes/libadwaita/Sweet-mars/dark.css"),
    },
    BundledTheme {
        name: "Space-dark",
        light: Some(include_str!("../themes/libadwaita/Space-dark/light.css")),
        dark: include_str!("../themes/libadwaita/Space-dark/dark.css"),
    },
];

fn theme_overlay_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        gtk::glib::user_data_dir().join("themes"),
        gtk::glib::home_dir().join(".themes"),
    ];
    dirs.extend(
        gtk::glib::system_data_dirs()
            .into_iter()
            .map(|directory| directory.join("themes")),
    );
    dirs
}

fn safe_theme_name(theme_name: &str) -> bool {
    !theme_name.is_empty() && theme_name != "." && theme_name != ".." && !theme_name.contains('/')
}

fn find_theme_directory_overlay_in(
    theme_dirs: &[PathBuf],
    theme_name: &str,
    dark: bool,
) -> Option<PathBuf> {
    if !safe_theme_name(theme_name) {
        return None;
    }
    let preferred = if dark { "dark.css" } else { "light.css" };
    let fallback = if dark { "light.css" } else { "dark.css" };
    for theme_root in theme_dirs {
        let overlay_dir = theme_root.join(theme_name).join("libadwaita");
        for filename in [preferred, fallback] {
            let path = overlay_dir.join(filename);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn bundled_theme(theme_name: &str, dark: bool) -> Option<&'static str> {
    let theme = BUNDLED_THEMES
        .iter()
        .find(|theme| theme.name == theme_name)?;
    if dark {
        Some(theme.dark)
    } else if let Some(light) = theme.light {
        Some(light)
    } else {
        Some(theme.dark)
    }
}

fn system_theme_overlay(theme_name: &str, dark: bool) -> Option<String> {
    if let Some(path) = find_theme_directory_overlay_in(&theme_overlay_dirs(), theme_name, dark) {
        if let Ok(css) = std::fs::read_to_string(path) {
            return Some(css);
        }
    }
    bundled_theme(theme_name, dark).map(str::to_string)
}

fn update_system_theme_overlay(settings: &gio::Settings) {
    let theme_name = settings.string("gtk-theme");
    let css = system_theme_overlay(&theme_name, adw::StyleManager::default().is_dark());
    let Some(display) = gtk::gdk::Display::default() else {
        return;
    };
    THEME_OVERLAY_PROVIDER.with(|slot| {
        if let Some(previous) = slot.borrow_mut().take() {
            gtk::style_context_remove_provider_for_display(&display, &previous);
        }
        if let Some(css) = css {
            let provider = gtk::CssProvider::new();
            provider.load_from_string(&css);
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            *slot.borrow_mut() = Some(provider);
        }
    });
}

fn install_system_theme_matching() {
    if THEME_MATCHING_INSTALLED.with(|installed| installed.replace(true)) {
        return;
    }
    let settings = gio::Settings::new("org.gnome.desktop.interface");
    update_system_theme_overlay(&settings);
    let settings_theme = settings.clone();
    settings.connect_changed(Some("gtk-theme"), move |_, _| {
        update_system_theme_overlay(&settings_theme);
    });
    let settings_scheme = settings.clone();
    adw::StyleManager::default().connect_dark_notify(move |_| {
        update_system_theme_overlay(&settings_scheme);
    });
}

struct App {
    window: adw::ApplicationWindow,
    tab_view: adw::TabView,
    search_bar: gtk::SearchBar,
    search_entry: gtk::SearchEntry,
    context_menu: gtk::PopoverMenu,
    settings: RefCell<Settings>,
    preferences_window: RefCell<Option<adw::Window>>,
    terminal_pids: RefCell<HashMap<usize, i32>>,
    agent_tabs: RefCell<Vec<agent::AgentTab>>,
    last_agent_tab_id: Cell<u64>,
    save_tabs: bool,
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
        cli::Action::Mcp => return agent::run_mcp(),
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
    application.connect_shutdown(|_| agent::shutdown());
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

    install_system_theme_matching();
    let app = App::new(application);
    CURRENT_APP.with(|slot| *slot.borrow_mut() = Some(app.clone()));
    if let Err(error) = agent::start() {
        eprintln!("capella: agent socket unavailable: {error}");
    }
    app.window.connect_is_active_notify(move |window| {
        if window.is_active() {
            agent::mark_active();
        }
    });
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

fn append_edit_sections(menu: &gio::Menu) {
    let clipboard = gio::Menu::new();
    clipboard.append(Some("Copy"), Some("win.copy"));
    clipboard.append(Some("Paste"), Some("win.paste"));
    menu.append_section(None, &clipboard);

    let selection = gio::Menu::new();
    selection.append(Some("Select All"), Some("win.select-all"));
    selection.append(Some("Select None"), Some("win.select-none"));
    menu.append_section(None, &selection);

    let search = gio::Menu::new();
    search.append(Some("Search"), Some("win.search"));
    menu.append_section(None, &search);

    let reset = gio::Menu::new();
    reset.append(Some("Reset"), Some("win.reset"));
    reset.append(Some("Reset and Clear"), Some("win.reset-and-clear"));
    menu.append_section(None, &reset);
}

fn terminal_context_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    append_edit_sections(&menu);
    menu
}

impl App {
    fn new(application: &adw::Application) -> Rc<Self> {
        let initial_command = INITIAL_COMMAND.with(|slot| slot.borrow_mut().take());
        let save_tabs = initial_command.is_none();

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
        append_edit_sections(&menu);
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

        let search_entry = gtk::SearchEntry::new();
        search_entry.set_placeholder_text(Some("Search"));
        search_entry.set_width_chars(28);
        let search_previous = gtk::Button::from_icon_name("go-up-symbolic");
        search_previous.set_tooltip_text(Some("Previous match"));
        let search_next = gtk::Button::from_icon_name("go-down-symbolic");
        search_next.set_tooltip_text(Some("Next match"));
        let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        search_box.append(&search_entry);
        search_box.append(&search_previous);
        search_box.append(&search_next);
        let search_bar = gtk::SearchBar::new();
        search_bar.set_child(Some(&search_box));
        search_bar.set_show_close_button(true);
        search_bar.set_key_capture_widget(Some(&window));
        search_bar.set_hexpand(true);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&search_bar);
        content.append(&tab_view);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.add_top_bar(&tab_bar);
        toolbar.set_content(Some(&content));
        window.set_content(Some(&toolbar));

        let context_model = terminal_context_menu();
        let context_menu = gtk::PopoverMenu::from_model(Some(&context_model));
        context_menu.set_has_arrow(false);
        context_menu.set_parent(&window);

        let app = Rc::new(Self {
            window,
            tab_view,
            search_bar,
            search_entry,
            context_menu,
            settings: RefCell::new(Settings::load()),
            preferences_window: RefCell::new(None),
            terminal_pids: RefCell::new(HashMap::new()),
            agent_tabs: RefCell::new(Vec::new()),
            last_agent_tab_id: Cell::new(0),
            save_tabs,
        });

        app.install_actions(application);
        app.connect_signals();

        let weak = Rc::downgrade(&app);
        new_tab_button.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.new_tab(None, None);
            }
        });

        let weak = Rc::downgrade(&app);
        search_previous.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.find_match(false);
            }
        });
        let weak = Rc::downgrade(&app);
        search_next.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.find_match(true);
            }
        });

        if let Some(command) = initial_command.as_ref() {
            app.new_tab(Some(command), None);
        } else {
            let (saved_tabs, selected_tab) = {
                let settings = app.settings.borrow();
                (settings.tabs.clone(), settings.selected_tab)
            };
            if saved_tabs.is_empty() {
                app.new_tab(None, None);
            } else {
                for tab in &saved_tabs {
                    app.new_tab(None, tab.directory.as_deref());
                }
                let pages = app.tab_view.pages();
                let index = selected_tab.min(saved_tabs.len().saturating_sub(1));
                if let Some(page) = pages
                    .item(index as u32)
                    .and_then(|item| item.downcast::<adw::TabPage>().ok())
                {
                    app.tab_view.set_selected_page(&page);
                }
            }
        }
        app.window.present();
        app.focus_current_terminal();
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
                    app.new_tab(None, None);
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
                    app.restore_terminal_focus();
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
                    app.restore_terminal_focus();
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
        add_window_action(application, &self.window, "select-none", &[], move || {
            if let Some(app) = weak.upgrade() {
                if let Some(terminal) = app.current_terminal() {
                    terminal.unselect_all();
                }
            }
        });

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "search",
            &["<Control><Shift>f"],
            move || {
                if let Some(app) = weak.upgrade() {
                    app.open_search();
                }
            },
        );

        let weak = Rc::downgrade(self);
        add_window_action(application, &self.window, "reset", &[], move || {
            if let Some(app) = weak.upgrade() {
                if let Some(terminal) = app.current_terminal() {
                    terminal.reset(false, false);
                }
            }
        });

        let weak = Rc::downgrade(self);
        add_window_action(
            application,
            &self.window,
            "reset-and-clear",
            &[],
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Some(terminal) = app.current_terminal() {
                        terminal.reset(true, true);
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
            let app = weak.upgrade();
            if let Some(app) = app.as_ref() {
                app.agent_tabs
                    .borrow_mut()
                    .retain(|tab| tab.page.as_ptr() != page.as_ptr());
            }
            view.close_page_finish(page, true);
            if last {
                if let Some(app) = app {
                    app.window.close();
                }
            }
            gtk::glib::Propagation::Stop
        });

        let weak = Rc::downgrade(self);
        self.tab_view.connect_selected_page_notify(move |view| {
            if let Some(page) = view.selected_page() {
                if let Ok(terminal) = page.child().downcast::<vte::Terminal>() {
                    if let Some(app) = weak.upgrade() {
                        app.apply_search();
                        if !app.search_bar.is_search_mode() {
                            terminal.grab_focus();
                        }
                    } else {
                        terminal.grab_focus();
                    }
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.search_entry.connect_search_changed(move |_| {
            if let Some(app) = weak.upgrade() {
                app.apply_search();
            }
        });

        let weak = Rc::downgrade(self);
        self.search_entry.connect_activate(move |_| {
            if let Some(app) = weak.upgrade() {
                app.find_match(true);
            }
        });

        let weak = Rc::downgrade(self);
        self.search_entry.connect_stop_search(move |_| {
            if let Some(app) = weak.upgrade() {
                app.search_bar.set_search_mode(false);
            }
        });

        let weak = Rc::downgrade(self);
        self.search_bar
            .connect_search_mode_enabled_notify(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.apply_search();
                }
            });

        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(app) = weak.upgrade() {
                app.save_session();
                app.context_menu.unparent();
            }
            gtk::glib::Propagation::Proceed
        });

        let weak = Rc::downgrade(self);
        self.context_menu.connect_closed(move |_| {
            if let Some(app) = weak.upgrade() {
                app.restore_terminal_focus();
            }
        });
    }

    fn new_tab(
        self: &Rc<Self>,
        command: Option<&cli::Command>,
        working_directory: Option<&str>,
    ) -> u64 {
        let terminal = vte::Terminal::new();
        terminal.set_hexpand(true);
        terminal.set_vexpand(true);
        terminal.set_scrollback_lines(10_000);
        terminal.set_allow_hyperlink(true);
        apply_terminal_settings(&terminal, &self.settings.borrow());

        let weak = Rc::downgrade(self);
        let terminal_for_context = terminal.downgrade();
        let context_gesture = gtk::GestureClick::new();
        context_gesture.set_button(gtk::gdk::BUTTON_SECONDARY);
        context_gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
        context_gesture.connect_pressed(move |_, _, x, y| {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let Some(terminal) = terminal_for_context.upgrade() else {
                return;
            };
            let Some(point) =
                terminal.compute_point(&app.window, &gtk::graphene::Point::new(x as f32, y as f32))
            else {
                return;
            };
            app.show_context_menu(point.x().round() as i32, point.y().round() as i32);
        });
        terminal.add_controller(context_gesture);

        let terminal_key = terminal.as_ptr() as usize;
        let page = self.tab_view.append(&terminal);
        page.set_title("Terminal");
        page.set_icon(Some(&gio::ThemedIcon::new("utilities-terminal-symbolic")));
        self.tab_view.set_selected_page(&page);
        terminal.grab_focus();

        let id = agent::next_tab_id(self.last_agent_tab_id.get());
        self.last_agent_tab_id.set(id);
        self.agent_tabs.borrow_mut().push(agent::AgentTab {
            id,
            terminal: terminal.clone(),
            page: page.clone(),
        });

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
        let working_directory = working_directory
            .filter(|directory| !directory.is_empty() && Path::new(directory).is_dir())
            .unwrap_or(home.as_str())
            .to_owned();
        let weak = Rc::downgrade(self);
        terminal.spawn_async(
            vte::PtyFlags::DEFAULT,
            Some(&working_directory),
            &argv,
            &["TERM=xterm-256color", "COLORTERM=truecolor"],
            gtk::glib::SpawnFlags::DEFAULT,
            || {},
            -1,
            None::<&gio::Cancellable>,
            move |result| match result {
                Ok(pid) => {
                    if let Some(app) = weak.upgrade() {
                        app.terminal_pids.borrow_mut().insert(terminal_key, pid.0);
                    }
                }
                Err(error) => {
                    if let Some(app) = weak.upgrade() {
                        show_error(&app.window, failure_heading, &error.to_string());
                    }
                }
            },
        );
        id
    }

    fn current_terminal(&self) -> Option<vte::Terminal> {
        self.tab_view
            .selected_page()
            .and_then(|page| page.child().downcast::<vte::Terminal>().ok())
    }

    fn focus_current_terminal(&self) {
        if self.search_bar.is_search_mode() {
            return;
        }
        if let Some(terminal) = self.current_terminal() {
            terminal.grab_focus();
        }
    }

    fn restore_terminal_focus(self: &Rc<Self>) {
        if !self.window.is_active() {
            return;
        }
        self.focus_current_terminal();
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
            if let Some(app) = weak.upgrade() {
                if app.window.is_active() {
                    app.focus_current_terminal();
                }
            }
        });
    }

    fn open_search(&self) {
        self.search_bar.set_search_mode(true);
        self.search_entry.grab_focus();
        self.search_entry.select_region(0, -1);
        self.apply_search();
    }

    fn show_context_menu(&self, x: i32, y: i32) {
        self.context_menu
            .set_pointing_to(Some(&gtk::gdk::Rectangle::new(x, y, 1, 1)));
        self.context_menu.popup();
    }

    fn apply_search(&self) {
        let regex = if self.search_bar.is_search_mode() {
            let text = self.search_entry.text();
            if text.is_empty() {
                None
            } else {
                let escaped = gtk::glib::Regex::escape_string(text.as_str());
                vte::Regex::for_search(escaped.as_str(), 0).ok()
            }
        } else {
            None
        };

        let pages = self.tab_view.pages();
        for index in 0..pages.n_items() {
            let Some(page) = pages
                .item(index)
                .and_then(|item| item.downcast::<adw::TabPage>().ok())
            else {
                continue;
            };
            if let Ok(terminal) = page.child().downcast::<vte::Terminal>() {
                terminal.search_set_wrap_around(true);
                terminal.search_set_regex(regex.as_ref(), 0);
            }
        }
        if regex.is_some() {
            if let Some(terminal) = self.current_terminal() {
                terminal.search_find_next();
            }
        }
    }

    fn find_match(&self, forward: bool) {
        if let Some(terminal) = self.current_terminal() {
            if forward {
                terminal.search_find_next();
            } else {
                terminal.search_find_previous();
            }
        }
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

    fn save_session(&self) {
        if !self.save_tabs {
            return;
        }
        let pages = self.tab_view.pages();
        let pids = self.terminal_pids.borrow();
        let mut tabs = Vec::new();
        for index in 0..pages.n_items() {
            let Some(page) = pages
                .item(index)
                .and_then(|item| item.downcast::<adw::TabPage>().ok())
            else {
                continue;
            };
            let Ok(terminal) = page.child().downcast::<vte::Terminal>() else {
                continue;
            };
            let pid = pids.get(&(terminal.as_ptr() as usize)).copied();
            tabs.push(SavedTab {
                directory: terminal_directory(&terminal, pid),
            });
        }
        let selected = self
            .tab_view
            .selected_page()
            .map(|page| self.tab_view.page_position(&page))
            .unwrap_or(0)
            .max(0) as usize;
        let selected_tab = selected.min(tabs.len().saturating_sub(1));
        {
            let mut settings = self.settings.borrow_mut();
            settings.tabs = tabs;
            settings.selected_tab = selected_tab;
        }
        self.save_settings();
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

fn terminal_directory(terminal: &vte::Terminal, pid: Option<i32>) -> Option<String> {
    if let Some(uri) = terminal.current_directory_uri() {
        if let Some(path) = gio::File::for_uri(&uri).path() {
            if path.is_dir() {
                return Some(path.to_string_lossy().into_owned());
            }
        }
    }
    let pid = pid?;
    let path = std::fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
    if path.is_dir() {
        Some(path.to_string_lossy().into_owned())
    } else {
        None
    }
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

#[cfg(test)]
mod theme_overlay_tests {
    use super::{bundled_theme, find_theme_directory_overlay_in};
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "capella-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn bundled_overlays_cover_supported_themes() {
        for theme in [
            "Sweet",
            "Sweet-Ambar",
            "Sweet-Ambar-Blue",
            "Sweet-Ambar-Blue-Dark",
            "Sweet-Dark",
            "Sweet-mars",
            "Space-dark",
        ] {
            assert!(bundled_theme(theme, true).is_some(), "{theme} dark");
        }
        assert!(bundled_theme("Sweet", false).is_some());
        assert!(bundled_theme("Space-dark", false).is_some());
        assert!(bundled_theme("Not-A-Theme", true).is_none());
    }

    #[test]
    fn theme_directory_overlay_prefers_requested_mode() {
        let root = temp_dir("overlays");
        let overlay_dir = root.join("themes/Sweet-Test/libadwaita");
        std::fs::create_dir_all(&overlay_dir).unwrap();
        let dark = overlay_dir.join("dark.css");
        let light = overlay_dir.join("light.css");
        std::fs::write(&dark, "/* dark */").unwrap();
        std::fs::write(&light, "/* light */").unwrap();
        let theme_dirs = vec![root.join("themes")];

        assert_eq!(
            find_theme_directory_overlay_in(&theme_dirs, "Sweet-Test", true),
            Some(dark.clone())
        );
        assert_eq!(
            find_theme_directory_overlay_in(&theme_dirs, "Sweet-Test", false),
            Some(light)
        );
        std::fs::remove_file(overlay_dir.join("light.css")).unwrap();
        assert_eq!(
            find_theme_directory_overlay_in(&theme_dirs, "Sweet-Test", false),
            Some(dark)
        );
        assert!(find_theme_directory_overlay_in(&theme_dirs, "../Sweet-Test", false).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
