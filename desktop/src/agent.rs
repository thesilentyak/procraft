//! The AI agent's switch, at the end of the Generate popover's server page: the helper's address and
//! its code, the switch that turns the link on, how the link stands and the last script run. What
//! runs is the core's (agent_link.rs, docs/agent.md); this shows it, tells it which artwork is open
//! and has the window drawn again once a script has changed it.

use std::sync::{Arc, Weak};
use std::time::Duration;

use egui::{Align2, Id, Rect, Ui, UiBuilder, pos2, vec2};
use procraft_core::{AgentLink, AgentLinkStatus, CanvasSession};

use crate::generation::{DIM, FIELD, INK, ROW, shorten, switch_row};
use crate::look::{Weight, argb, text};
use crate::panel;

/// What the part takes of the page.
pub const HEIGHT: f32 = 262.0;
/// The helper on this computer.
const HERE: &str = "127.0.0.1";
/// How often the link is looked at while it's on.
const LOOK: Duration = Duration::from_millis(500);

/// The app's one [`AgentLink`], and what its part of the page holds.
pub struct AgentUi {
    link: Arc<AgentLink>,
    /// The artwork the link was last told of.
    told: Weak<CanvasSession>,
    /// How many scripts had run at the last look.
    ran: u32,
    address: String,
    code: String,
    /// The address or code was changed and is to be kept, once neither is being typed in.
    changed: bool,
    typing: bool,
}

impl AgentUi {
    /// Off, with the address and code as kept in the preferences.
    pub fn new(address: &str, code: &str) -> AgentUi {
        AgentUi {
            link: AgentLink::new(),
            told: Weak::new(),
            ran: 0,
            address: if address.is_empty() { HERE } else { address }.to_owned(),
            code: code.to_owned(),
            changed: false,
            typing: false,
        }
    }

    /// Each frame, whatever is open: tells the link of `session` when it's another artwork, and
    /// while the link is on looks again twice a second, drawing what a script did as a plugin's
    /// action is drawn.
    pub fn follow(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>) {
        self.typing = false;
        if !std::ptr::eq(self.told.as_ptr(), Arc::as_ptr(session)) {
            self.told = Arc::downgrade(session);
            self.link.set_session(Some(Arc::clone(session)));
        }
        let status = self.link.status();
        if self.more_ran(status.scripts_run) {
            ctx.request_repaint();
        }
        if status.on {
            ctx.request_repaint_after(LOOK);
        }
    }

    /// The artwork is closing: the link lets go of it.
    pub fn leave(&mut self) {
        self.told = Weak::new();
        self.link.set_session(None);
    }

    /// The address and code to keep, when they've changed and aren't being typed in.
    pub fn take_kept(&mut self) -> Option<(String, String)> {
        (!self.typing && std::mem::take(&mut self.changed))
            .then(|| (self.address.trim().to_owned(), self.code.trim().to_owned()))
    }

    /// Whether scripts have run since the last look, `now` having run since the link was turned on.
    fn more_ran(&mut self, now: u32) -> bool {
        now > std::mem::replace(&mut self.ran, now)
    }

    /// The part, from `y` down.
    pub fn section(&mut self, ui: &mut Ui, left: f32, right: f32, y: f32) {
        let title = argb(panel::PANEL_TITLE);
        text(ui.painter(), pos2(left + 4.0, y + 14.0), Align2::LEFT_CENTER, "AI agent", 17.0, Weight::Bold, title);
        let what = "Lets Claude on this computer see this artwork and work on it. Each change is one undo.";
        note(ui, left, right, y + 28.0, what);
        let y = y + 70.0;
        let group = Rect::from_min_max(pos2(left, y), pos2(right, y + 88.0));
        ui.painter().rect_filled(group, 14.0, argb(ROW));
        let address = field(ui, left, right, y, "Address", HERE, &mut self.address);
        let code = field(ui, left, right, y + 44.0, "Code", "as the helper shows it", &mut self.code);
        self.typing = address.has_focus() || code.has_focus();
        let status = self.link.status();
        if address.changed() || code.changed() {
            self.changed = true;
            if status.on {
                self.link.stop();
            }
        }
        let y = y + 100.0;
        if switch_row(ui, left, right, y, "Let it work here", status.on) {
            if status.on {
                self.link.stop();
            } else {
                self.link.start(self.address.trim().to_owned(), self.code.trim().to_owned());
            }
        }
        let y = y + 50.0;
        let status = self.link.status();
        let under = note(ui, left, right, y, words(&status));
        if !status.last_script.is_empty() {
            note(ui, left, right, under + 2.0, &format!("Last: {}", shorten(&status.last_script, 46)));
        }
    }
}

/// How the link stands, in words even before it has any of its own.
fn words(status: &AgentLinkStatus) -> &str {
    match (status.words.as_str(), status.on) {
        ("", true) => "Connecting…",
        ("", false) => "Off",
        (words, _) => words,
    }
}

/// Small dim text at `y`, wrapped; where it ends.
fn note(ui: &mut Ui, left: f32, right: f32, y: f32, words: &str) -> f32 {
    let at = Rect::from_min_max(pos2(left + 4.0, y), pos2(right - 4.0, y + 32.0));
    let words = egui::RichText::new(words).font(Weight::Regular.font(12.5)).color(argb(DIM));
    ui.scope_builder(UiBuilder::new().max_rect(at), |ui| ui.add(egui::Label::new(words).wrap()).rect.bottom()).inner
}

/// A row of the group at `y`: its name and the field `value` is typed in, as the server's address.
fn field(ui: &mut Ui, left: f32, right: f32, y: f32, name: &str, hint: &str, value: &mut String) -> egui::Response {
    let at = pos2(left + 16.0, y + 22.0);
    text(ui.painter(), at, Align2::LEFT_CENTER, name, 15.0, Weight::Regular, argb(INK));
    let field = Rect::from_min_max(pos2(left + 84.0, y + 8.0), pos2(right - 10.0, y + 36.0));
    ui.painter().rect_filled(field, 9.0, argb(FIELD));
    egui::TextEdit::singleline(value)
        .id(field_id(name))
        .font(Weight::Regular.font(14.0))
        .text_color(argb(INK))
        .frame(egui::Frame::NONE)
        .margin(vec2(0.0, 0.0))
        .hint_text(hint)
        .desired_width(field.width() - 16.0)
        .show(&mut ui.new_child(UiBuilder::new().max_rect(field.shrink2(vec2(8.0, 6.0)))))
        .response
        .response
}

pub(crate) fn field_id(name: &str) -> Id {
    Id::unique(("agent field", name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_seen_once_and_counting_starts_over_with_the_link() {
        let mut ui = AgentUi::new("", "");
        let seen: Vec<bool> = [0, 1, 1, 3, 0, 1].into_iter().map(|n| ui.more_ran(n)).collect();
        assert_eq!(seen, [false, true, false, true, false, true]);
    }

    #[test]
    fn the_address_starts_at_this_computer_and_is_kept_once_not_typed_in() {
        let mut ui = AgentUi::new("", "abc");
        assert!(!ui.link.status().on, "off to start with");
        assert_eq!(ui.take_kept(), None, "nothing changed");
        ui.code = " 1234 ".to_owned();
        (ui.changed, ui.typing) = (true, true);
        assert_eq!(ui.take_kept(), None, "still being typed");
        ui.typing = false;
        assert_eq!(ui.take_kept(), Some((HERE.to_owned(), "1234".to_owned())));
        assert_eq!(ui.take_kept(), None, "kept once");
    }

    #[test]
    fn typing_in_a_field_turns_the_link_off() {
        let ctx = egui::Context::default();
        let mut agent = AgentUi::new("127.0.0.1:1", "");
        agent.link.start(agent.address.clone(), agent.code.clone());
        let mut frame = |events| {
            let input = egui::RawInput { events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| agent.section(ui, 0.0, 368.0, 0.0));
            out.textures_delta.clear();
            agent.link.status().on
        };
        frame(vec![]);
        ctx.memory_mut(|m| m.request_focus(field_id("Code")));
        assert!(frame(vec![]), "on until something is typed");
        assert!(!frame(vec![egui::Event::Text("7".to_owned())]), "the code changed");
        assert_eq!(agent.code, "7");
        assert_eq!(agent.take_kept(), None, "still being typed in");
    }

    #[test]
    fn the_link_always_has_words() {
        let mut status = AgentLinkStatus::default();
        assert_eq!(words(&status), "Off");
        status.on = true;
        assert_eq!(words(&status), "Connecting…");
        status.words = "Wrong code".to_owned();
        assert_eq!(words(&status), "Wrong code");
    }
}
