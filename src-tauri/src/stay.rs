//! The app stays on after its window closes: the icon in the menu bar or tray, the pause, opening at login, and a second
//! start that shows the window that is already there. What is kept is in `project_core::staying`.

use crate::watch::Watch;
use crate::{blocking, data_dir};
use project_core::staying::{self, Staying};
use std::sync::{Mutex, MutexGuard};
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

/// Given to the app when it is opened at login.
pub const HIDDEN: &str = "--hidden";
const MAIN: &str = "main";
const SHOWN: &str = "shown";

/// What Home counts, for all projects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Needs {
    count: u32,
    /// Everything was read.
    whole: bool,
}

#[derive(Clone)]
struct Tray {
    icon: TrayIcon,
    needs: MenuItem<tauri::Wry>,
    pause: CheckMenuItem<tauri::Wry>,
    keep: CheckMenuItem<tauri::Wry>,
    login: CheckMenuItem<tauri::Wry>,
}

#[derive(Default)]
struct Inner {
    staying: Staying,
    needs: Needs,
    /// `None` where the system has no place for it.
    tray: Option<Tray>,
    /// The question of the first close is on the screen.
    asking: bool,
}

#[derive(Default)]
pub struct Stay(Mutex<Inner>);

impl Stay {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Close {
    Hide,
    Ask,
    Quit,
}

/// Linux has desktops that take the icon and never show it. There the answer to the question is for that time only, so that
/// Quit can always be reached; whoever ticks the entry in the menu does see the icon.
const ICON_MAY_BE_MISSING: bool = cfg!(target_os = "linux");

/// Without an icon there would be no way back to a hidden window. A second close while the question is there is no answer.
fn on_close(keep: Option<bool>, tray: bool, asking: bool) -> Close {
    match keep {
        _ if !tray => Close::Quit,
        Some(true) => Close::Hide,
        Some(false) => Close::Quit,
        None if asking => Close::Quit,
        None => Close::Ask,
    }
}

fn needs_text(n: Needs, paused: bool) -> String {
    let text = match n {
        Needs { count: 0, whole } => match whole {
            true => "Nothing needs you".to_string(),
            false => "Nothing needs you so far, but not everything was read".to_string(),
        },
        Needs { count, whole } => format!(
            "{count} {} you{}",
            if count == 1 {
                "thing needs"
            } else {
                "things need"
            },
            if whole {
                ""
            } else {
                " so far: not everything was read"
            }
        ),
    };
    if paused {
        format!("Paused. {text}")
    } else {
        text
    }
}

/// Beside the icon. A plus stands for what was not read.
fn title(n: Needs) -> Option<String> {
    (n.count > 0).then(|| format!("{}{}", n.count, if n.whole { "" } else { "+" }))
}

/// A ring with a dot, drawn as a template: macOS gives it the colour of the menu bar.
fn template() -> Image<'static> {
    const SIZE: u32 = 44;
    let middle = f64::from(SIZE - 1) / 2.0;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let far = (f64::from(x) - middle).hypot(f64::from(y) - middle);
            // one pixel of softness at each edge
            let ring = (17.0 - far).min(far - 12.0);
            let dot = 5.5 - far;
            let ink = (ring.max(dot) + 0.5).clamp(0.0, 1.0);
            rgba.extend([0, 0, 0, (ink * 255.0) as u8]);
        }
    }
    Image::new_owned(rgba, SIZE, SIZE)
}

/// Hidden while it fills the screen, a window on macOS leaves its black space behind: it leaves full screen first.
fn hide(w: &tauri::WebviewWindow) {
    // not every system tells the page that nobody sees it
    let _ = w.emit(SHOWN, false);
    if !(cfg!(target_os = "macos") && w.is_fullscreen().unwrap_or(false)) {
        let _ = w.hide();
        return;
    }
    let _ = w.set_fullscreen(false);
    let w = w.clone();
    std::thread::spawn(move || {
        // the system says nothing when its animation, of about a second, has ended
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let _ = w.hide();
    });
}

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = w.emit(SHOWN, true);
    }
}

pub fn opened_hidden(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().any(|a| a == HIDDEN)
}

/// A second start, in the app that runs already.
pub fn second_start(app: &AppHandle, args: Vec<String>, _cwd: String) {
    if !opened_hidden(args) {
        show(app);
    }
}

fn build_tray(app: &AppHandle, staying: Staying) -> tauri::Result<Tray> {
    let login = app.autolaunch().is_enabled().unwrap_or(false);
    let check = |id: &str, text: &str, on: bool| {
        CheckMenuItem::with_id(app, id, text, true, on, None::<&str>)
    };
    let needs = MenuItem::with_id(
        app,
        "needs",
        needs_text(Needs::default(), staying.paused),
        false,
        None::<&str>,
    )?;
    let open = MenuItem::with_id(app, "open", "Open Oratio Vibe", true, None::<&str>)?;
    let pause = check("pause", "Pause reading by itself", staying.paused)?;
    let keep = check(
        "keep",
        "Keep running when the window is closed",
        staying.keep == Some(true),
    )?;
    let login = check("login", "Open at login", login)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Oratio Vibe", true, None::<&str>)?;
    let line = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(
        app,
        &[
            &needs,
            &open,
            &line()?,
            &pause,
            &keep,
            &login,
            &line()?,
            &quit,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id("stay")
        .menu(&menu)
        .tooltip("Oratio Vibe")
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| chosen(app, event.id().as_ref()));
    if cfg!(target_os = "macos") {
        builder = builder.icon_templated(template());
    } else if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    Ok(Tray {
        icon: builder.build(app)?,
        needs,
        pause,
        keep,
        login,
    })
}

/// Read what is kept and put up the icon. Called before anything is watched, so that a pause holds from the start.
pub fn setup(app: &AppHandle) -> Result<Staying, String> {
    let staying = staying::read(&data_dir(app)?);
    // on Linux a missing library ends in a panic there, and the app works without the icon
    let tray = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build_tray(app, staying)));
    let tray = tray.ok().and_then(Result::ok);
    let hidden = tray.is_some() && opened_hidden(std::env::args());
    app.manage(Stay(Mutex::new(Inner {
        staying,
        tray,
        ..Default::default()
    })));
    if !hidden {
        show(app);
    }
    Ok(staying)
}

/// The icon and its menu say what is so, also after something could not be changed. Drawn on the main thread, from what is
/// known by then, and without the lock: a menu item changed from another thread waits for the main one.
fn redraw(app: &AppHandle) {
    let to = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (tray, needs, staying) = {
            let stay = to.state::<Stay>();
            let inner = stay.lock();
            (inner.tray.clone(), inner.needs, inner.staying)
        };
        if let Some(t) = tray {
            draw(&t, needs, staying);
        }
    });
}

fn draw(t: &Tray, needs: Needs, staying: Staying) {
    let text = needs_text(needs, staying.paused);
    let _ = t.needs.set_text(&text);
    let _ = t.icon.set_tooltip(Some(format!("Oratio Vibe: {text}")));
    // Windows has no room beside the icon
    if !cfg!(target_os = "windows") {
        let _ = t.icon.set_title(title(needs));
    }
    let _ = t.pause.set_checked(staying.paused);
    let _ = t.keep.set_checked(staying.keep == Some(true));
}

/// Change what is kept. It holds now even when it could not be written; then the reason is given back.
fn change(app: &AppHandle, f: impl FnOnce(&mut Staying)) -> Result<(), String> {
    let saved = {
        // held until it is saved, so that two changes are kept in their order
        let stay = app.state::<Stay>();
        let mut inner = stay.lock();
        f(&mut inner.staying);
        if let Some(watch) = app.try_state::<Watch>() {
            watch.pause(inner.staying.paused);
        }
        data_dir(app).and_then(|dir| staying::write(&dir, inner.staying))
    };
    // after the lock: on the main thread this draws at once, and takes it again
    redraw(app);
    saved
}

fn tell(app: &AppHandle, what: &str, why: String) {
    app.dialog()
        .message(format!("{what} ({why})"))
        .title("Oratio Vibe")
        .show(|_| {});
}

fn change_or_tell(app: &AppHandle, f: impl FnOnce(&mut Staying)) {
    if let Err(why) = change(app, f) {
        tell(
            app,
            "This holds until you quit, but it could not be saved for next time.",
            why,
        );
    }
}

fn chosen(app: &AppHandle, id: &str) {
    match id {
        "open" => show(app),
        "quit" => app.exit(0),
        "pause" => change_or_tell(app, |s| s.paused = !s.paused),
        "keep" => change_or_tell(app, |s| s.keep = Some(s.keep != Some(true))),
        "login" => {
            let login = app.autolaunch();
            let on = login.is_enabled().unwrap_or(false);
            let done = if on { login.disable() } else { login.enable() };
            // an entry made for all users cannot be removed by one, and the package does not say so
            let why = match done {
                Err(e) => Some(e.to_string()),
                Ok(()) if login.is_enabled().is_ok_and(|now| now == on) => {
                    Some("the system kept it as it was".into())
                }
                Ok(()) => None,
            };
            if let Some(why) = why {
                tell(app, "Opening at login could not be changed.", why);
            }
            let tray = app.state::<Stay>().lock().tray.clone();
            if let Some(t) = tray {
                let _ = t.login.set_checked(login.is_enabled().unwrap_or(false));
            }
        }
        _ => {}
    }
}

pub fn window_event(window: &tauri::Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    let app = window.app_handle().clone();
    let what = {
        let stay = app.state::<Stay>();
        let mut inner = stay.lock();
        let what = on_close(inner.staying.keep, inner.tray.is_some(), inner.asking);
        inner.asking |= what == Close::Ask;
        what
    };
    match what {
        Close::Quit => app.exit(0),
        Close::Hide => {
            api.prevent_close();
            if let Some(w) = app.get_webview_window(MAIN) {
                hide(&w);
            }
        }
        Close::Ask => {
            api.prevent_close();
            let place = if cfg!(target_os = "macos") {
                "menu bar"
            } else {
                "tray"
            };
            let again = if ICON_MAY_BE_MISSING {
                " To stop this question, tick \"Keep running when the window is closed\" in its menu."
            } else {
                ""
            };
            let to = app.clone();
            app.dialog()
                .message(format!("Oratio Vibe can go on following your projects with its window closed. Its icon in the {place} shows how many things need you, and there you can pause it or quit.{again}"))
                .title("Keep Oratio Vibe running?")
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Keep running".into(),
                    "Quit".into(),
                ))
                // else macOS shows a pop-up of its own, which stays when the app is gone
                .parent(window)
                .show(move |keep| answered(&to, keep));
        }
    }
}

/// Only "Keep running" is kept, and not on Linux: closing the question looks the same as "Quit", so the next close asks again.
fn answered(app: &AppHandle, keep: bool) {
    app.state::<Stay>().lock().asking = false;
    if !keep {
        app.exit(0);
        return;
    }
    if !ICON_MAY_BE_MISSING {
        change_or_tell(app, |s| s.keep = Some(true));
    }
    if let Some(w) = app.get_webview_window(MAIN) {
        hide(&w);
    }
}

/// The number on Home, from the window.
#[tauri::command]
pub async fn needs_cmd(app: AppHandle, count: u32, whole: bool) -> Result<(), String> {
    blocking(move || {
        app.state::<Stay>().lock().needs = Needs { count, whole };
        redraw(&app);
    })
    .await
}

/// Resolves to why it could not be saved for next time, if so. It holds all the same.
#[tauri::command]
pub async fn pause_cmd(app: AppHandle, on: bool) -> Result<Option<String>, String> {
    blocking(move || change(&app, |s| s.paused = on).err()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_hides_only_where_there_is_a_way_back() {
        for asking in [false, true] {
            assert_eq!(on_close(Some(true), true, asking), Close::Hide);
            assert_eq!(on_close(Some(false), true, asking), Close::Quit);
            for keep in [None, Some(true), Some(false)] {
                assert_eq!(on_close(keep, false, asking), Close::Quit);
            }
        }
        assert_eq!(on_close(None, true, false), Close::Ask);
        assert_eq!(on_close(None, true, true), Close::Quit);
    }

    #[test]
    fn the_icon_says_when_not_everything_was_read() {
        let n = |count, whole| Needs { count, whole };
        assert_eq!(title(n(0, false)), None);
        assert_eq!(title(n(3, true)).as_deref(), Some("3"));
        assert_eq!(title(n(3, false)).as_deref(), Some("3+"));
        assert_eq!(needs_text(n(0, true), false), "Nothing needs you");
        assert!(needs_text(n(0, false), false).contains("not everything was read"));
        assert_eq!(needs_text(n(1, true), false), "1 thing needs you");
        assert!(needs_text(n(2, false), true).starts_with("Paused. 2 things need you so far"));
    }

    #[test]
    fn only_a_start_at_login_is_hidden() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(opened_hidden(args(&["app", HIDDEN])));
        assert!(!opened_hidden(args(&["app", "--hidden=1"])));
        assert!(!opened_hidden(args(&["app"])));
    }

    #[test]
    fn the_template_has_a_clear_border_and_ink_in_the_middle() {
        let i = template();
        let alpha = |x: u32, y: u32| i.rgba()[((y * i.width() + x) * 4 + 3) as usize];
        assert_eq!((alpha(0, 0), alpha(22, 0), alpha(22, 22)), (0, 0, 255));
    }
}
