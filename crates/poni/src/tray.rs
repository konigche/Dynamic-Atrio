//! Notification-area icon and its menu (also shown on right-click of the island).

use crate::events::WM_APP_TRAY;
use crate::state::OyenzaLink;
use crate::updates::UpdateLine;
use poni_core::settings::{IdleStyle, Settings, Theme};
use windows::core::{Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Tray {
    hwnd: HWND,
}

impl Tray {
    pub fn add(hwnd: HWND) -> Result<Tray> {
        unsafe {
            let hinst = GetModuleHandleW(None)?;
            // Ask for the small-icon size so Windows picks poni.ico's own 16-24 px
            // frames; LoadIconW gives the 32 px one and shrinks it (blurry).
            let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
            let icon = LoadImageW(hinst, PCWSTR(1 as _), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
                .map(|h| HICON(h.0))
                .or_else(|_| LoadIconW(hinst, PCWSTR(1 as _)))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))?;
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_APP_TRAY,
                hIcon: icon,
                ..Default::default()
            };
            let tip: Vec<u16> = format!("Dynamic Atrio {}", crate::version::VERSION).encode_utf16().collect();
            nid.szTip[..tip.len()].copy_from_slice(&tip);
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                return Err(windows::core::Error::from_win32());
            }
        }
        Ok(Tray { hwnd })
    }

    pub fn remove(self) {
        unsafe {
            let nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: 1, ..Default::default() };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuCmd {
    ToggleIdleStyle(IdleStyle),
    SetTheme(Theme),
    ToggleSystemHistory,
    ToggleLyrics,
    TogglePronunciation,
    /// true: hide in full-screen apps; false: stay on top of them.
    SetHideFullscreen(bool),
    /// Show over games (frame rate, GPU and CPU on the island over a game).
    ToggleGameStats,
    /// Show over games for a few seconds at a time instead of all along.
    ToggleGamePeek,
    ToggleSounds,
    TogglePinned,
    /// "Ocultar la isla" (Ctrl+Alt+H): off the screen until brought back.
    ToggleHidden,
    /// "Move island to the centre": back from where it was dragged.
    CentreIsland,
    ToggleAutostart,
    /// "Advanced settings…": the Settings window.
    ShowSettings,
    OpenSettings,
    ReloadSettings,
    OpenDataFolder,
    /// "About Oyenza Studio 0.2.3 (…)": opens this version's release notes.
    About,
    /// "Lyrics by LRCLIB": opens lrclib.net.
    LyricsCredit,
    AppleMusicToken,
    AppleMusicHelp,
    AppleMusicForget,
    OyenzaSignIn,
    OyenzaCancel,
    OyenzaDisconnect,
    OyenzaOpen,
    ToggleOyenzaAmounts,
    RecordScreen,
    /// "Actualizar a Dynamic Atrio 0.2.5…" (`crate::updates`).
    Update,
    /// "Check for updates…": read the update file now (`crate::updates`).
    CheckForUpdates,
    Quit,
}

pub enum MenuItem {
    Item { label: String, cmd: MenuCmd, checked: bool },
    /// A greyed line that only says something ("Connected as …").
    Info { label: String },
    Sub { label: String, items: Vec<MenuItem> },
    Separator,
}

fn item(label: &str, cmd: MenuCmd, checked: bool) -> MenuItem {
    MenuItem::Item { label: label.to_string(), cmd, checked }
}

/// An idle look as the menu names it. In the Oyen theme the eyes are Oyen's own.
fn idle_label(s: IdleStyle, _theme: Theme) -> &'static str {
    match s {
        IdleStyle::Clock => "Reloj",
        IdleStyle::Eyes => "Ojos",
        IdleStyle::Minimal => "Mínima",
        IdleStyle::Hidden => "Oculta hasta pasar el mouse",
        IdleStyle::Status => "Barra de estado",
    }
}

/// `update`: a later version the update file offers, or Check for updates…
/// (`crate::updates::menu_line`).
pub fn menu_items(s: &Settings, pinned: bool, hidden: bool, oyenza: &OyenzaLink, recorder: bool, update: UpdateLine) -> Vec<MenuItem> {
    // The look the theme draws is the one checked: outside Pill, Status shows the clock.
    let shown = crate::pill::status::shown(s.theme, s.idle_style);
    let style = |st: IdleStyle| item(idle_label(st, s.theme), MenuCmd::ToggleIdleStyle(st), shown == st);
    let theme = |label: &str, t: Theme| item(label, MenuCmd::SetTheme(t), s.theme == t);
    let fullscreen = |label: &str, hide: bool| item(label, MenuCmd::SetHideFullscreen(hide), s.hide_in_fullscreen == hide);
    // Atrio (docs/isla.md in Social-manage): connect with a code, or let go.
    let atrio = match oyenza {
        OyenzaLink::Off => item("Conectar con Atrio…", MenuCmd::OyenzaSignIn, false),
        OyenzaLink::Connecting { .. } => item("Cancelar conexión con Atrio", MenuCmd::OyenzaCancel, false),
        OyenzaLink::Connected { account } => item(&format!("Desconectar de Atrio ({account})"), MenuCmd::OyenzaDisconnect, false),
    };
    let mut items = vec![
        item("Ajustes avanzados…", MenuCmd::ShowSettings, false),
        MenuItem::Separator,
        item("Abrir Atrio", MenuCmd::OyenzaOpen, false),
        atrio,
        MenuItem::Separator,
        item("Ocultar la isla\tCtrl+Alt+H", MenuCmd::ToggleHidden, hidden),
        item("Mantener la isla abierta", MenuCmd::TogglePinned, pinned),
        MenuItem::Sub {
            label: "Tema".into(),
            items: vec![theme("Clásico", Theme::Classic), theme("Crema", Theme::Oyen), theme("Cristal", Theme::Glass), theme("Píldora", Theme::Pill), theme("Diorama", Theme::Diorama), theme("Atrio día", Theme::AtrioDia), theme("Atrio noche", Theme::AtrioNoche)],
        },
        // The status bar is listed only in Pill, as on the Settings page: the
        // other themes would draw the clock for it (Diorama its picture).
        MenuItem::Sub { label: "En reposo".into(), items: crate::pill::status::looks(s.theme).iter().map(|l| style(*l)).collect() },
        MenuItem::Separator,
        item("Letras sincronizadas", MenuCmd::ToggleLyrics, s.lyrics),
        item("Pronunciación de letras (romaji, pinyin, coreano)", MenuCmd::TogglePronunciation, s.lyrics_pronunciation),
        apple_music_menu(),
        item("Sonidos", MenuCmd::ToggleSounds, s.sounds),
        MenuItem::Sub {
            label: "Con apps en pantalla completa".into(),
            items: vec![
                fullscreen("Ocultar", true),
                fullscreen("Quedarse encima", false),
                MenuItem::Separator,
                item("Mostrar FPS, GPU y CPU sobre juegos", MenuCmd::ToggleGameStats, s.game_stats),
                item("Solo unos segundos (sin retraso extra)", MenuCmd::ToggleGamePeek, s.game_peek),
            ],
        },
        item("Iniciar con Windows", MenuCmd::ToggleAutostart, crate::autostart::is_enabled()),
        MenuItem::Separator,
        item("Abrir archivo de ajustes", MenuCmd::OpenSettings, false),
        item("Recargar ajustes", MenuCmd::ReloadSettings, false),
        item("Abrir carpeta de datos", MenuCmd::OpenDataFolder, false),
        item("Letras de LRCLIB", MenuCmd::LyricsCredit, false),
        // Which version and build this is, as the Mac menu says it.
        item(&crate::version::about_label(), MenuCmd::About, false),
        MenuItem::Separator,
        item("Salir de Dynamic Atrio", MenuCmd::Quit, false),
    ];
    // Only once the island was dragged off the middle: the way back, under Keep island open.
    if s.island_x.is_some() {
        let at = items.iter().position(|i| matches!(i, MenuItem::Item { cmd: MenuCmd::TogglePinned, .. })).map_or(items.len(), |i| i + 1);
        items.insert(at, item("Volver la isla al centro", MenuCmd::CentreIsland, false));
    }
    // Only while the System add-on is on: its page's history, under Sounds.
    if s.system_on() {
        let at = items.iter().position(|i| matches!(i, MenuItem::Item { cmd: MenuCmd::ToggleSounds, .. })).unwrap_or(items.len());
        items.insert(at, item("Guardar historial de Sistema", MenuCmd::ToggleSystemHistory, s.system_history));
    }
    // Only once the separate recorder app is installed: until then the
    // island doesn't mention recording at all.
    if recorder {
        items.splice(0..0, [item("Grabar esta pantalla", MenuCmd::RecordScreen, false), MenuItem::Separator]);
    }
    match update {
        // A new version first, until it is installed.
        UpdateLine::Offer(v) => {
            items.splice(0..0, [item(&format!("Actualizar a Dynamic Atrio {v}…"), MenuCmd::Update, false), MenuItem::Separator]);
        }
        // Otherwise a look on request, under the version line.
        UpdateLine::Check => {
            let at = items.iter().position(|i| matches!(i, MenuItem::Item { cmd: MenuCmd::About, .. })).map_or(items.len(), |i| i + 1);
            items.insert(at, item("Buscar actualizaciones…", MenuCmd::CheckForUpdates, false));
        }
        UpdateLine::None => {}
    }
    items
}

/// Opt-in lyrics from Apple Music with the user's own token.
fn apple_music_menu() -> MenuItem {
    let on = crate::paths::apple_music_token_path().exists();
    let mut items = vec![
        item("Usar token del portapapeles", MenuCmd::AppleMusicToken, false),
        item("Cómo obtener el token", MenuCmd::AppleMusicHelp, false),
    ];
    if on {
        items.push(MenuItem::Separator);
        items.push(item("Quitar token", MenuCmd::AppleMusicForget, false));
    }
    MenuItem::Sub { label: if on { "Letras de Apple Music: activadas".into() } else { "Letras de Apple Music".into() }, items }
}

fn build(menu: HMENU, items: &[MenuItem], cmds: &mut Vec<MenuCmd>) {
    for it in items {
        unsafe {
            match it {
                MenuItem::Item { label, cmd, checked } => {
                    cmds.push(*cmd);
                    let id = cmds.len();
                    let w: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
                    let flags = MF_STRING | if *checked { MF_CHECKED } else { MF_UNCHECKED };
                    let _ = AppendMenuW(menu, flags, id, PCWSTR(w.as_ptr()));
                }
                MenuItem::Info { label } => {
                    let w: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
                    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED | MF_DISABLED, 0, PCWSTR(w.as_ptr()));
                }
                MenuItem::Sub { label, items } => {
                    if let Ok(sub) = CreatePopupMenu() {
                        build(sub, items, cmds);
                        let w: Vec<u16> = label.encode_utf16().chain(Some(0)).collect();
                        let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr()));
                    }
                }
                MenuItem::Separator => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
            }
        }
    }
}

/// Show the menu at `pt` (screen pixels); returns the chosen command.
pub fn show_menu(owner: HWND, pt: POINT, items: &[MenuItem]) -> Option<MenuCmd> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let mut cmds = Vec::new();
        build(menu, items, &mut cmds);
        // Required so the menu closes when clicking elsewhere; afterwards the
        // previous app gets its focus back.
        let prev = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, owner, None);
        let _ = PostMessageW(owner, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        let idx = chosen.0 as usize;
        let cmd = if idx == 0 { None } else { cmds.get(idx - 1).copied() };
        let launches = matches!(
            cmd,
            Some(MenuCmd::ShowSettings | MenuCmd::OpenSettings | MenuCmd::OpenDataFolder | MenuCmd::About | MenuCmd::LyricsCredit | MenuCmd::AppleMusicHelp | MenuCmd::OyenzaOpen)
        );
        if !launches && !prev.is_invalid() && prev != owner && IsWindow(prev).as_bool() && GetForegroundWindow() == owner {
            let _ = SetForegroundWindow(prev);
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fullscreen_choices(s: &Settings) -> Vec<(String, MenuCmd, bool)> {
        let items = menu_items(s, false, false, &OyenzaLink::Off, false, UpdateLine::None);
        let Some(MenuItem::Sub { items, .. }) = items.into_iter().find(|i| matches!(i, MenuItem::Sub { label, .. } if label == "Con apps en pantalla completa")) else {
            panic!("no full-screen submenu");
        };
        items
            .into_iter()
            .filter_map(|i| match i {
                MenuItem::Item { label, cmd, checked } => Some((label, cmd, checked)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_menu_connects_to_atrio_and_lets_go() {
        let cmds = |link: &OyenzaLink| -> Vec<(String, MenuCmd)> {
            menu_items(&Settings::default(), false, false, link, false, UpdateLine::None)
                .into_iter()
                .filter_map(|i| match i {
                    MenuItem::Item { label, cmd, .. } => Some((label, cmd)),
                    _ => None,
                })
                .collect()
        };
        let off = cmds(&OyenzaLink::Off);
        assert!(off.iter().any(|(l, c)| l == "Conectar con Atrio…" && *c == MenuCmd::OyenzaSignIn));
        assert!(off.iter().any(|(l, c)| l == "Abrir Atrio" && *c == MenuCmd::OyenzaOpen));
        let waiting = cmds(&OyenzaLink::Connecting { code: "ABCD-EFGH".into(), url: String::new(), until: 0.0 });
        assert!(waiting.iter().any(|(_, c)| *c == MenuCmd::OyenzaCancel) && !waiting.iter().any(|(_, c)| *c == MenuCmd::OyenzaSignIn));
        let on = cmds(&OyenzaLink::Connected { account: "r•••@example.com".into() });
        assert!(on.iter().any(|(l, c)| l == "Desconectar de Atrio (r•••@example.com)" && *c == MenuCmd::OyenzaDisconnect));
    }

    #[test]
    fn the_menu_says_which_version_this_is() {
        let items = menu_items(&Settings::default(), false, false, &OyenzaLink::Off, false, UpdateLine::None);
        let labels: Vec<(String, MenuCmd)> = items
            .into_iter()
            .filter_map(|i| match i {
                MenuItem::Item { label, cmd, .. } => Some((label, cmd)),
                _ => None,
            })
            .collect();
        let at = |cmd: MenuCmd| labels.iter().position(|l| l.1 == cmd);
        let about = at(MenuCmd::About).expect("no About line");
        assert!(labels[about].0.starts_with(&format!("Acerca de Dynamic Atrio {}", env!("CARGO_PKG_VERSION"))), "{}", labels[about].0);
        // Right above Quit, with the lyrics credit kept above it.
        assert_eq!(at(MenuCmd::Quit), Some(about + 1));
        assert_eq!(at(MenuCmd::LyricsCredit), Some(about - 1));
    }

    #[test]
    fn a_new_version_comes_first_until_it_is_installed() {
        let s = Settings::default();
        let first = |update: UpdateLine| match menu_items(&s, false, false, &OyenzaLink::Off, true, update).into_iter().next() {
            Some(MenuItem::Item { label, cmd, .. }) => Some((label, cmd)),
            _ => None,
        };
        assert_eq!(first(UpdateLine::Offer("0.2.5".into())), Some(("Actualizar a Dynamic Atrio 0.2.5…".to_string(), MenuCmd::Update)));
        assert_eq!(first(UpdateLine::None).map(|(_, cmd)| cmd), Some(MenuCmd::RecordScreen));
        assert_eq!(first(UpdateLine::Check).map(|(_, cmd)| cmd), Some(MenuCmd::RecordScreen));
    }

    #[test]
    fn check_for_updates_sits_under_the_version_line() {
        let cmds = |update: UpdateLine| -> Vec<MenuCmd> {
            menu_items(&Settings::default(), false, false, &OyenzaLink::Off, false, update)
                .into_iter()
                .filter_map(|i| match i {
                    MenuItem::Item { cmd, .. } => Some(cmd),
                    _ => None,
                })
                .collect()
        };
        let items = cmds(UpdateLine::Check);
        let about = items.iter().position(|c| *c == MenuCmd::About).expect("no About line");
        assert_eq!(&items[about..], &[MenuCmd::About, MenuCmd::CheckForUpdates, MenuCmd::Quit]);
        // Not while a version is on offer (its line comes first), nor with the checks off.
        assert!(!cmds(UpdateLine::Offer("0.2.5".into())).contains(&MenuCmd::CheckForUpdates));
        assert!(!cmds(UpdateLine::None).contains(&MenuCmd::CheckForUpdates));
    }

    #[test]
    fn the_way_back_to_the_centre_shows_once_the_island_moved() {
        let cmds = |s: &Settings| -> Vec<MenuCmd> {
            menu_items(s, false, false, &OyenzaLink::Off, false, UpdateLine::None)
                .into_iter()
                .filter_map(|i| match i {
                    MenuItem::Item { cmd, .. } => Some(cmd),
                    _ => None,
                })
                .collect()
        };
        assert!(!cmds(&Settings::default()).contains(&MenuCmd::CentreIsland));
        let moved = cmds(&Settings { island_x: Some(0.8), ..Settings::default() });
        let pin = moved.iter().position(|c| *c == MenuCmd::TogglePinned).expect("no Keep island open");
        assert_eq!(moved.get(pin + 1), Some(&MenuCmd::CentreIsland));
    }

    #[test]
    fn system_history_is_in_the_menu_only_while_system_is_on() {
        let has = |s: &Settings| menu_items(s, false, false, &OyenzaLink::Off, false, UpdateLine::None).iter().position(|i| matches!(i, MenuItem::Item { cmd: MenuCmd::ToggleSystemHistory, .. }));
        let mut s = Settings::default();
        assert_eq!(has(&s), None, "System is off by default");
        s.set_addon(poni_core::addons::SYSTEM.id, true);
        let at = has(&s).expect("no System history item");
        // Right above Sounds, where it always was.
        let items = menu_items(&s, false, false, &OyenzaLink::Off, false, UpdateLine::None);
        assert!(matches!(&items[at + 1], MenuItem::Item { cmd: MenuCmd::ToggleSounds, .. }));
    }

    #[test]
    fn record_this_screen_shows_only_with_the_recorder() {
        let s = Settings::default();
        let first = |recorder: bool| match menu_items(&s, false, false, &OyenzaLink::Off, recorder, UpdateLine::None).into_iter().next() {
            Some(MenuItem::Item { label, cmd, .. }) => Some((label, cmd)),
            _ => None,
        };
        assert_eq!(first(true), Some(("Grabar esta pantalla".to_string(), MenuCmd::RecordScreen)));
        assert_ne!(first(false).map(|(_, cmd)| cmd), Some(MenuCmd::RecordScreen));
    }

    fn idle_choices(s: &Settings) -> Vec<(String, bool)> {
        let items = menu_items(s, false, false, &OyenzaLink::Off, false, UpdateLine::None);
        let Some(MenuItem::Sub { items, .. }) = items.into_iter().find(|i| matches!(i, MenuItem::Sub { label, .. } if label == "En reposo")) else {
            panic!("no idle look submenu");
        };
        items
            .into_iter()
            .filter_map(|i| match i {
                MenuItem::Item { label, checked, .. } => Some((label, checked)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn status_bar_is_listed_only_in_the_pill_theme() {
        let pill = Settings { theme: Theme::Pill, idle_style: IdleStyle::Status, ..Settings::default() };
        let labels: Vec<String> = idle_choices(&pill).into_iter().map(|c| c.0).collect();
        assert_eq!(labels, ["Reloj", "Ojos", "Mínima", "Oculta hasta pasar el mouse", "Barra de estado"]);
        assert_eq!(idle_choices(&pill).last(), Some(&("Barra de estado".to_string(), true)));
        // Another theme draws the clock for the status bar: Clock is checked,
        // and Status comes back with Pill.
        for theme in [Theme::Classic, Theme::Oyen, Theme::Glass, Theme::Diorama] {
            let s = Settings { theme, ..pill.clone() };
            let choices = idle_choices(&s);
            assert_eq!(choices.len(), if theme == Theme::Diorama { 3 } else { 4 }, "{theme:?}");
            assert_eq!(choices[0], ("Reloj".to_string(), true), "{theme:?}");
            assert!(choices.iter().skip(1).all(|c| !c.1), "{theme:?}");
            assert!(choices.iter().all(|c| c.0 != "Barra de estado"), "{theme:?}");
        }
        // Diorama's looks by name: its picture with the time, the picture
        // alone, and nothing until the pointer comes. It has no eyes: a
        // setting left on Eyes shows the picture alone, so Minimal is checked.
        let diorama = Settings { theme: Theme::Diorama, idle_style: IdleStyle::Minimal, ..Settings::default() };
        let looks = [("Reloj".to_string(), false), ("Mínima".to_string(), true), ("Oculta hasta pasar el mouse".to_string(), false)];
        assert_eq!(idle_choices(&diorama), looks);
        assert_eq!(idle_choices(&Settings { idle_style: IdleStyle::Eyes, ..diorama }), looks);
    }

    /// Where a theme comes in the menu. No `_` arm: a theme added to the
    /// enum stops this compiling until it has a place, and then the test
    /// below asks the menu for it.
    fn place(t: Theme) -> usize {
        match t {
            Theme::Classic => 0,
            Theme::Oyen => 1,
            Theme::Glass => 2,
            Theme::Pill => 3,
            Theme::Diorama => 4,
            Theme::AtrioDia => 5,
            Theme::AtrioNoche => 6,
        }
    }

    fn theme_choices(s: &Settings) -> Vec<(String, MenuCmd, bool)> {
        let items = menu_items(s, false, false, &OyenzaLink::Off, false, UpdateLine::None);
        let Some(MenuItem::Sub { items, .. }) = items.into_iter().find(|i| matches!(i, MenuItem::Sub { label, .. } if label == "Tema")) else {
            panic!("no theme submenu");
        };
        items
            .into_iter()
            .filter_map(|i| match i {
                MenuItem::Item { label, cmd, checked } => Some((label, cmd, checked)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_theme_submenu_has_every_theme_and_checks_the_one_in_use() {
        let names = ["Clásico", "Crema", "Cristal", "Píldora", "Diorama", "Atrio día", "Atrio noche"];
        let choices = theme_choices(&Settings::default());
        assert_eq!(choices.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), names);
        for (i, (label, cmd, _)) in choices.iter().enumerate() {
            let MenuCmd::SetTheme(theme) = *cmd else { panic!("{label} doesn't set a theme") };
            assert_eq!(place(theme), i, "{label}");
            // Picked, it is the one checked.
            let checked: Vec<bool> = theme_choices(&Settings { theme, ..Settings::default() }).into_iter().map(|c| c.2).collect();
            assert_eq!(checked, (0..names.len()).map(|j| j == i).collect::<Vec<_>>(), "{label}");
        }
    }

    #[test]
    fn start_with_windows_follows_the_full_screen_submenu() {
        // Over maximized windows (Step aside) is gone: nothing sits between them.
        let items = menu_items(&Settings::default(), false, false, &OyenzaLink::Off, false, UpdateLine::None);
        let fs = items.iter().position(|i| matches!(i, MenuItem::Sub { label, .. } if label == "Con apps en pantalla completa")).expect("full-screen submenu");
        assert!(matches!(items.get(fs + 1), Some(MenuItem::Item { cmd: MenuCmd::ToggleAutostart, .. })));
    }

    #[test]
    fn full_screen_submenu_checks_the_current_choice() {
        let mut s = Settings::default();
        for hide in [true, false] {
            s.hide_in_fullscreen = hide;
            let choices = fullscreen_choices(&s);
            assert_eq!(
                choices,
                vec![
                    ("Ocultar".to_string(), MenuCmd::SetHideFullscreen(true), hide),
                    ("Quedarse encima".to_string(), MenuCmd::SetHideFullscreen(false), !hide),
                    ("Mostrar FPS, GPU y CPU sobre juegos".to_string(), MenuCmd::ToggleGameStats, false),
                    ("Solo unos segundos (sin retraso extra)".to_string(), MenuCmd::ToggleGamePeek, false),
                ]
            );
        }
    }
}
