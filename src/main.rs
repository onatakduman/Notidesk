//! Notidesk for Linux: a GTK 4 / libadwaita desktop client for ntfy.

mod actions;
mod application;
mod config;
mod emoji;
mod i18n;
mod i18n_tr;
mod manager;
mod markdown;
mod models;
mod notify;
mod persistence;
mod sound;
mod system;
mod ui;

use adw::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const STYLE: &str = include_str!("../data/style.css");

fn main() -> glib::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("notidesk=info")).init();
    glib::set_application_name("Notidesk");
    glib::set_prgname(Some(config::APP_ID));

    let gapp = adw::Application::builder()
        .application_id(config::APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    gapp.add_main_option(
        "background",
        glib::Char::from(b'b'),
        glib::OptionFlags::NONE,
        glib::OptionArg::None,
        "Start without showing the window",
        None,
    );

    let app: Rc<RefCell<Option<Rc<application::App>>>> = Rc::default();

    let a = app.clone();
    gapp.connect_startup(move |gapp| {
        gtk::Window::set_default_icon_name(config::APP_ID);
        let provider = gtk::CssProvider::new();
        provider.load_from_string(STYLE);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            // Debug builds run from the source tree, where the icon isn't installed yet.
            #[cfg(debug_assertions)]
            gtk::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/data/icons"));
        }
        *a.borrow_mut() = Some(application::App::new(gapp));
        // Logout and `kill` send SIGTERM: quit cleanly so history, resume points and
        // settings are written (the shutdown handler below).
        const SIGINT: i32 = 2;
        const SIGTERM: i32 = 15;
        for signal in [SIGINT, SIGTERM] {
            let g = gapp.clone();
            glib_unix::unix_signal_add_local_once(signal, move || g.quit());
        }
    });

    let a = app.clone();
    gapp.connect_activate(move |_| {
        if let Some(app) = a.borrow().clone() {
            app.present();
        }
    });

    let a = app.clone();
    gapp.connect_command_line(move |gapp, cmd| {
        let background = cmd.options_dict().contains("background");
        // Started hidden (login) the first time; a later launch shows the window.
        if !background || cmd.is_remote() {
            gapp.activate();
        } else if let Some(app) = a.borrow().clone() {
            if !app.settings.borrow().run_in_background {
                // Nothing would keep the process alive without a window.
                app.present();
            }
        }
        glib::ExitCode::SUCCESS
    });

    let a = app.clone();
    gapp.connect_shutdown(move |_| {
        if let Some(app) = a.borrow_mut().take() {
            app.manager.stop_all();
            app.manager.flush();
            app.persistence.save_settings(&app.settings.borrow());
        }
    });

    gapp.run()
}
