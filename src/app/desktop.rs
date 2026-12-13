//! Desktop integration (Windows/macOS): tray icon with a small menu and
//! system-wide hotkeys for memes, so memes can be switched while another
//! app (the browser with Meet) has focus.

use std::str::FromStr;

use crossbeam_channel::{Receiver, Sender};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};
use uuid::Uuid;

use crate::memes::model::Meme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Mini,
    NoMeme,
    Auto,
    Quit,
}

pub struct Tray {
    _icon: TrayIcon,
    rx: Receiver<MenuEvent>,
    show: MenuId,
    mini: MenuId,
    no_meme: MenuId,
    auto: MenuId,
    quit: MenuId,
}

impl Tray {
    /// Must be called on the main (event loop) thread.
    pub fn new(ctx: &egui::Context) -> anyhow::Result<Tray> {
        let (tx, rx): (Sender<MenuEvent>, Receiver<MenuEvent>) = crossbeam_channel::unbounded();
        let ctx2 = ctx.clone();
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            let _ = tx.send(e);
            ctx2.request_repaint();
        }));
        let t = crate::i18n::tr();
        let show = MenuItem::new(t.tray_show, true, None);
        let mini = MenuItem::new(t.tray_mini, true, None);
        let no_meme = MenuItem::new(t.no_meme, true, None);
        let auto = MenuItem::new(t.mode_auto, true, None);
        let quit = MenuItem::new(t.tray_quit, true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &show,
            &mini,
            &PredefinedMenuItem::separator(),
            &no_meme,
            &auto,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;
        let png = image::load_from_memory(include_bytes!("../../assets/icon.png"))?.to_rgba8();
        let small = image::imageops::resize(&png, 64, 64, image::imageops::FilterType::Triangle);
        let icon = tray_icon::Icon::from_rgba(small.into_raw(), 64, 64)?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("MemeCam")
            .with_icon(icon)
            .build()?;
        Ok(Tray {
            _icon: tray,
            rx,
            show: show.id().clone(),
            mini: mini.id().clone(),
            no_meme: no_meme.id().clone(),
            auto: auto.id().clone(),
            quit: quit.id().clone(),
        })
    }

    pub fn poll(&self) -> Vec<TrayAction> {
        self.rx
            .try_iter()
            .filter_map(|e| {
                if e.id == self.show {
                    Some(TrayAction::Show)
                } else if e.id == self.mini {
                    Some(TrayAction::Mini)
                } else if e.id == self.no_meme {
                    Some(TrayAction::NoMeme)
                } else if e.id == self.auto {
                    Some(TrayAction::Auto)
                } else if e.id == self.quit {
                    Some(TrayAction::Quit)
                } else {
                    None
                }
            })
            .collect()
    }
}

/// Parse "Ctrl+Shift+K" (our hotkey format, key names as egui prints them).
/// Returns None without at least one modifier: plain keys are never global.
pub fn parse_hotkey(s: &str) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    let parts: Vec<&str> = s
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let (key, modifiers) = parts.split_last()?;
    for m in modifiers {
        mods |= match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => Modifiers::CONTROL,
            "cmd" | "super" | "meta" => Modifiers::SUPER,
            "alt" | "option" => Modifiers::ALT,
            "shift" => Modifiers::SHIFT,
            _ => return None,
        };
    }
    if mods.is_empty() {
        return None;
    }
    let name = if key.len() == 1 && key.chars().all(|c| c.is_ascii_alphabetic()) {
        format!("Key{}", key.to_ascii_uppercase())
    } else if key.len() == 1 && key.chars().all(|c| c.is_ascii_digit()) {
        format!("Digit{key}")
    } else {
        key.to_string()
    };
    let code = Code::from_str(&name).ok()?;
    Some(HotKey::new(Some(mods), code))
}

pub struct GlobalHotkeys {
    manager: GlobalHotKeyManager,
    rx: Receiver<GlobalHotKeyEvent>,
    registered: Vec<(HotKey, Uuid)>,
    signature: String,
}

impl GlobalHotkeys {
    /// Must be called on the main (event loop) thread.
    pub fn new(ctx: &egui::Context) -> anyhow::Result<Self> {
        let manager = GlobalHotKeyManager::new()?;
        let (tx, rx) = crossbeam_channel::unbounded();
        let ctx2 = ctx.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            let _ = tx.send(e);
            ctx2.request_repaint();
        }));
        Ok(Self {
            manager,
            rx,
            registered: Vec::new(),
            signature: String::new(),
        })
    }

    /// Re-register when the set of meme hotkeys changes (or when disabled).
    pub fn sync(&mut self, memes: &[Meme], enabled: bool) {
        let wanted: Vec<(HotKey, Uuid)> = if enabled {
            memes
                .iter()
                .filter_map(|m| {
                    m.hotkey
                        .as_deref()
                        .and_then(parse_hotkey)
                        .map(|h| (h, m.id))
                })
                .collect()
        } else {
            Vec::new()
        };
        let sig = wanted
            .iter()
            .map(|(h, id)| format!("{}:{id}", h.id()))
            .collect::<Vec<_>>()
            .join(",");
        if sig == self.signature {
            return;
        }
        self.signature = sig;
        for (h, _) in self.registered.drain(..) {
            let _ = self.manager.unregister(h);
        }
        for (h, id) in wanted {
            match self.manager.register(h) {
                Ok(()) => self.registered.push((h, id)),
                Err(e) => {
                    tracing::warn!("global hotkey {h:?} not registered (used by another app?): {e}")
                }
            }
        }
    }

    /// Memes whose global hotkey was pressed since the last call.
    pub fn poll(&self) -> Vec<Uuid> {
        self.rx
            .try_iter()
            .filter(|e| e.state() == HotKeyState::Pressed)
            .filter_map(|e| {
                self.registered
                    .iter()
                    .find(|(h, _)| h.id() == e.id())
                    .map(|(_, id)| *id)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hotkeys() {
        let h = parse_hotkey("Ctrl+Shift+K").unwrap();
        assert_eq!(
            h,
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyK)
        );
        assert_eq!(
            parse_hotkey("Alt+1").unwrap(),
            HotKey::new(Some(Modifiers::ALT), Code::Digit1)
        );
        assert_eq!(
            parse_hotkey("Ctrl+F5").unwrap(),
            HotKey::new(Some(Modifiers::CONTROL), Code::F5)
        );
        assert!(parse_hotkey("K").is_none(), "plain keys are not global");
        assert!(parse_hotkey("Hyper+K").is_none());
        assert!(parse_hotkey("").is_none());
    }
}
