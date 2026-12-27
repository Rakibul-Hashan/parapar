//! The icon in the notification area.
use anyhow::Result;
use parapar::engine::Engine;
use parapar::platform::windows::{monitor, MainWindow};
use std::cell::RefCell;
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

thread_local! {
    /// Lives on the window's thread. Dropping it removes the icon.
    static TRAY: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
}

pub fn install(engine: &Arc<Engine>, window: MainWindow) -> Result<()> {
    let open = MenuItem::with_id("open", "Open Parapar", true, None);
    let pause = MenuItem::with_id("pause", "Pause or resume sharing", true, None);
    let exit = MenuItem::with_id("exit", "Exit", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &pause, &PredefinedMenuItem::separator(), &exit])?;

    let picture = image::load_from_memory(super::ICON)?;
    let picture = picture.resize(32, 32, image::imageops::FilterType::Lanczos3).into_rgba8();
    let (width, height) = picture.dimensions();
    let tray = TrayIconBuilder::new()
        .with_tooltip("Parapar")
        .with_icon(Icon::from_rgba(picture.into_raw(), width, height)?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;
    TRAY.set(Some(tray));

    // Handled here and not in the window's update: a hidden window does not update.
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left, button_state: MouseButtonState::Up, ..
        } = event
        {
            window.show();
        }
    }));
    let engine = engine.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| match event.id.0.as_str() {
        "open" => window.show(),
        "pause" => engine.set_locked(!engine.snapshot().locked),
        "exit" => {
            engine.save_now();
            quit();
        }
        _ => {}
    })));
    Ok(())
}

/// Must run on the window's thread. Other computers notice the closed
/// connections and release anything still held.
pub fn quit() -> ! {
    TRAY.with(|tray| tray.take());
    monitor::disconnect_all();
    std::process::exit(0)
}
