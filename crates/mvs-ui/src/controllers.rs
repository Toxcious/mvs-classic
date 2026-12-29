//! The game thread publishes the current controller layout and drains setup requests.
//! Keep device handles in the app. A preview or test can supply the same panel without hardware.
use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Auto,
    Xbox,
    Ps4,
    Ps5,
    Nintendo,
    /// PlayStation face buttons with Back instead of a touchpad click.
    Ps4Back,
    Ps5Back,
}

impl Style {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Xbox, Self::Ps4, Self::Ps5, Self::Nintendo];
    pub const RESOLVED: [Self; 7] =
        [Self::Auto, Self::Xbox, Self::Ps4, Self::Ps5, Self::Nintendo, Self::Ps4Back, Self::Ps5Back];
    pub fn effective(self, detected: Self) -> Self {
        match (self, detected) {
            (Self::Auto, d) => d,
            (Self::Ps4, Self::Ps4Back | Self::Ps5Back) => Self::Ps4Back,
            (Self::Ps5, Self::Ps4Back | Self::Ps5Back) => Self::Ps5Back,
            _ => self,
        }
    }
    pub fn label(self) -> &'static str {
        let style = match self {
            Self::Ps4Back => Self::Ps4,
            Self::Ps5Back => Self::Ps5,
            other => other,
        };
        crate::menu::custom_text::gamepad::STYLE_LABELS[style as usize]
    }
}

/// The device reported by the driver. Choosing different button labels leaves its shape unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Model {
    #[default]
    Generic,
    Ps4,
    Ps5,
    Xbox,
    Xbox360,
    SwitchPro,
    JoyLeft,
    JoyRight,
    JoyPair,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub slot: Option<usize>,
    pub model: Model,
    pub vibrating: bool,
    pub detected: Style,
    pub style: Style,
    pub enabled: bool,
    pub mapped: bool,
    pub buttons: u16,
    /// Left and right sticks (up positive), then left and right triggers.
    pub axes: [f32; 6],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wizard {
    pub id: u32,
    pub step: usize,
    pub total: usize,
    pub prompt: String,
    pub ready: bool,
    pub armed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Panel {
    pub devices: Vec<Device>,
    pub wizard: Option<Wizard>,
    pub status: String,
    pub swap: bool,
    pub testing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Show(bool),
    Style(u32, Style),
    Enabled(u32, bool),
    Assign(u32, usize),
    Swap(bool),
    Rumble(u32),
    Map(u32),
    Skip,
    Cancel,
    Reset(u32),
    Accept,
    Test(bool),
}

#[derive(Default)]
struct State {
    initialized: bool,
    mapping_changed: bool,
    panel: Panel,
    commands: Vec<Command>,
    slots: [Style; 4],
    active: usize,
    players: [Option<usize>; 8],
    swap: bool,
}

thread_local! {
    static STATE:RefCell<State>=RefCell::default();
}

pub fn send(cmd: Command) {
    STATE.with_borrow_mut(|s| s.commands.push(cmd));
}
pub fn commands() -> Vec<Command> {
    STATE.with_borrow_mut(|s| std::mem::take(&mut s.commands))
}
pub fn publish(panel: Panel) {
    STATE.with_borrow_mut(|s| s.panel = panel);
}
pub fn panel() -> Panel {
    STATE.with_borrow(|s| s.panel.clone())
}
/// Suppress the first sample under a new mapping. A button already down can now mean Submit.
pub fn mapping_changed(changed: bool) {
    STATE.with_borrow_mut(|s| s.mapping_changed = changed);
}
pub fn suppress_navigation() -> bool {
    capturing() || STATE.with_borrow(|s| s.mapping_changed)
}
pub fn capturing() -> bool {
    STATE.with_borrow(|s| s.panel.testing || s.panel.wizard.is_some())
}
pub fn set_styles(slots: [Style; 4], active: usize, players: [Option<usize>; 8], swap: bool) {
    STATE.with_borrow_mut(|s| {
        s.initialized = true;
        s.slots = slots;
        s.active = active;
        s.players = players;
        s.swap = swap;
    });
}
pub fn initialized() -> bool {
    STATE.with_borrow(|s| s.initialized)
}
pub fn seat(player: usize, pad: usize) {
    STATE.with_borrow_mut(|s| {
        if let Some(slot) = s.players.get_mut(player) {
            *slot = Some(pad);
        }
    });
}
pub fn bind_player(player: usize, pad: usize) {
    STATE.with_borrow_mut(|s| {
        if let Some(slot) = s.players.get_mut(player) {
            *slot = Some(pad);
            s.active = pad;
        }
    });
}
impl State {
    fn style(&self, pad: usize) -> Style {
        match self.slots.get(pad).copied().unwrap_or_default() {
            Style::Auto => Style::Xbox,
            style => style,
        }
    }
    fn player(&self, player: usize) -> Style {
        self.style(self.players.get(player).copied().flatten().unwrap_or(self.active))
    }
}
pub fn active_slot() -> usize {
    STATE.with_borrow(|s| s.active)
}
pub fn active_style() -> Style {
    STATE.with_borrow(|s| s.style(s.active))
}
pub fn player_style(player: usize) -> Style {
    STATE.with_borrow(|s| s.player(player))
}
pub fn swapped() -> bool {
    STATE.with_borrow(|s| s.swap && s.style(s.active) == Style::Nintendo)
}
pub fn player_swapped(player: usize) -> bool {
    STATE.with_borrow(|s| s.swap && s.player(player) == Style::Nintendo)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_layouts_follow_their_owner_when_focus_moves() {
        set_styles([Style::Ps4, Style::Nintendo, Style::Ps5, Style::Xbox], 0, [None; 8], true);
        bind_player(0, 0);
        bind_player(1, 1);
        assert!(swapped());
        assert!(!player_swapped(0));
        assert_eq!(player_style(0), Style::Ps4);
        bind_player(2, 2);
        assert!(!swapped());
        assert!(player_swapped(1));
        assert_eq!(active_style(), Style::Ps5);
    }
}
