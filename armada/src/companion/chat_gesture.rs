use super::{
    BookPage, Companion, Message, PadButton, PadEvent, PadFocus, PadPress,
    controller::{Face, TalkShortcut, TalkShoulder},
};
use crate::rooms::chat::TalkInput;
use iced::Task;

#[derive(Default)]
pub(super) struct Gesture {
    shortcut: Option<TalkShortcut>,
    held: Vec<PadPress>,
    phase: Phase,
}

#[derive(Default)]
enum Phase {
    #[default]
    Pending,
    Holding,
    Drain,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    None,
    Navigate(PadPress),
    Start,
    Release,
    Cancel,
}

impl Gesture {
    fn matches(&self) -> bool {
        let Some(shortcut) = self.shortcut else {
            return false;
        };
        let face = match shortcut.face {
            Face::X => PadPress::FaceLeft,
            Face::Y => PadPress::FaceTop,
            Face::B => PadPress::Navigate(PadButton::Back),
            Face::A => return false,
        };
        match shortcut.shoulder {
            None => self.held == [face],
            Some(TalkShoulder::Left) => self.held == [PadPress::PageLeft, face],
            Some(TalkShoulder::Right) => self.held == [PadPress::PageRight, face],
        }
    }

    fn bind(&mut self, shortcut: Option<TalkShortcut>) -> Action {
        if self.shortcut == shortcut {
            return Action::None;
        }
        self.shortcut = shortcut;
        if !self.held.is_empty() {
            self.phase = Phase::Drain;
        }
        Action::Cancel
    }

    fn step(&mut self, event: PadEvent) -> Action {
        match event {
            PadEvent::ChatInterrupted => {
                self.held.clear();
                self.phase = Phase::Pending;
                Action::Cancel
            }
            PadEvent::ChatEdge(button, false) => {
                let Some(index) = self.held.iter().position(|key| *key == button) else {
                    return Action::None;
                };
                self.held.swap_remove(index);
                if !self.held.is_empty() {
                    return Action::None;
                }
                match std::mem::take(&mut self.phase) {
                    Phase::Pending => Action::Navigate(button),
                    Phase::Holding => Action::Release,
                    Phase::Drain => Action::None,
                }
            }
            PadEvent::ChatEdge(button, true) => {
                if self.held.contains(&button) {
                    return Action::None;
                }
                self.held.push(button);
                if matches!(self.phase, Phase::Pending) {
                    if self.matches() {
                        self.phase = Phase::Holding;
                        return Action::Start;
                    }
                    if self.held.len() == 1 {
                        return Action::None;
                    }
                }
                self.drain()
            }
            PadEvent::Press(press) if self.held.is_empty() => Action::Navigate(press),
            PadEvent::Press(_) => self.drain(),
            _ => Action::None,
        }
    }

    fn drain(&mut self) -> Action {
        if matches!(
            std::mem::replace(&mut self.phase, Phase::Drain),
            Phase::Holding
        ) {
            Action::Cancel
        } else {
            Action::None
        }
    }
}

impl Companion {
    pub(super) fn interrupt_chat_pad(&mut self) {
        self.chat_gesture = Gesture::default();
        self.rooms.chat.cancel_controller_talk();
    }

    pub(super) fn sync_chat_pad(&mut self) {
        let owned = match self.pad_focus {
            PadFocus::Direct { .. } => true,
            PadFocus::Game => self
                .controls
                .as_ref()
                .and_then(|c| c.book_capture(BookPage::Chat))
                .is_some(),
            PadFocus::Addon => false,
        };
        if !owned || !self.chat_input() {
            self.interrupt_chat_pad();
            return;
        }
        let shortcut = TalkShortcut::read(&self.log.world.fields);
        if self.chat_gesture.bind(shortcut) == Action::Cancel {
            self.rooms.chat.cancel_controller_talk();
        }
    }

    pub(super) fn chat_pad_event(&mut self, event: PadEvent) -> Task<Message> {
        match self.chat_gesture.step(event) {
            Action::None => Task::none(),
            Action::Navigate(press) => self.navigate_pad(press),
            Action::Start => self.chat_talk_edge(TalkInput::Controller, true),
            Action::Release => self.chat_talk_edge(TalkInput::Controller, false),
            Action::Cancel => {
                self.rooms.chat.cancel_controller_talk();
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::{Cancel, Navigate, Release, Start};
    use PadEvent::{ChatEdge as Edge, ChatInterrupted};
    use PadPress::{FaceLeft, FaceTop, PageLeft, PageRight};
    use serde_json::json;

    const BACK: PadPress = PadPress::Navigate(PadButton::Back);
    const ACCEPT: PadPress = PadPress::Navigate(PadButton::Accept);

    fn gesture(voice: serde_json::Value) -> Gesture {
        let fields = json!({"actionbar":{"hudS":{"voice":voice}}});
        let mut gesture = Gesture::default();
        gesture.bind(TalkShortcut::read(&fields));
        gesture
    }

    #[test]
    fn both_transports_record_once_until_both_buttons_lift_in_either_order() {
        use crate::input_controls::{InputControls, NativePad, PadPhase};
        use evdev::{KeyCode as Key, KeyEvent};
        use std::time::Instant;

        for bumper in [("PADLSHOULDER", Key::BTN_TL), ("PADRSHOULDER", Key::BTN_TR)] {
            for face in [
                ("PAD3", Key::BTN_NORTH),
                ("PAD4", Key::BTN_WEST),
                ("PAD2", Key::BTN_EAST),
            ] {
                for (first, last) in [(bumper, face), (face, bumper)] {
                    let edges = [(bumper, true), (face, true), (first, false), (last, false)];
                    let relay =
                        InputControls::chat_test_edges(&edges.map(|((key, _), down)| (key, down)));
                    let mut native = NativePad::default();
                    let mut key = |code, down| {
                        native.input(
                            KeyEvent::new(code, i32::from(down)).into(),
                            Some(PadPhase::Chat),
                            Instant::now(),
                        )
                    };
                    assert_eq!(key(Key::BTN_SELECT, true), Some(PadEvent::Browse));
                    assert_eq!(key(Key::BTN_SELECT, false), None);
                    let direct = edges.map(|((_, code), down)| key(code, down).unwrap());
                    assert_eq!(relay, direct);
                    let mut pad = gesture(json!({"face":face.0,"shoulder":bumper.0}));
                    for (event, action) in
                        direct
                            .into_iter()
                            .zip([Action::None, Start, Action::None, Release])
                    {
                        assert_eq!(pad.step(event), action);
                        assert_eq!(pad.step(event), Action::None);
                    }
                }
            }
        }
    }

    #[test]
    fn solo_taps_navigate_on_lift_and_only_explicit_west_alone_records() {
        for voice in [
            json!(null),
            json!(false),
            json!({"face":"F5"}),
            json!({"face":"PAD3","shoulder":"PADLSHOULDER"}),
        ] {
            let mut pad = gesture(voice);
            for button in [PageLeft, PageRight, BACK, ACCEPT, FaceLeft, FaceTop] {
                assert_eq!(pad.step(Edge(button, true)), Action::None);
                assert_eq!(pad.step(Edge(button, false)), Navigate(button));
            }
            for event in [
                Edge(FaceLeft, true),
                Edge(PageLeft, true),
                Edge(FaceLeft, false),
                Edge(PageLeft, false),
            ] {
                assert_eq!(pad.step(event), Action::None);
            }
        }
        let mut pad = gesture(json!({"face":"PAD3"}));
        assert_eq!(pad.step(Edge(FaceLeft, true)), Start);
        assert_eq!(pad.step(Edge(FaceLeft, false)), Release);
    }

    #[test]
    fn interruptions_discard_the_chord_and_require_a_fresh_confirmation() {
        for interruption in [ChatInterrupted, Edge(ACCEPT, true), Edge(PageRight, true)] {
            let mut pad = gesture(json!({"face":"PAD2","shoulder":"PADRSHOULDER"}));
            assert_eq!(pad.step(Edge(PageRight, true)), Action::None);
            assert_eq!(pad.step(Edge(BACK, true)), Start);
            assert_eq!(pad.step(Edge(PageRight, false)), Action::None);
            assert_eq!(pad.step(interruption), Cancel);
            for button in [BACK, PageRight, ACCEPT] {
                assert_eq!(pad.step(Edge(button, false)), Action::None);
            }
            assert_eq!(pad.step(Edge(ACCEPT, true)), Action::None);
            assert_eq!(pad.step(Edge(ACCEPT, false)), Navigate(ACCEPT));
        }
    }

    #[test]
    fn disabling_or_remapping_mid_hold_cancels_without_replaying_back_or_paging() {
        for next in [
            None,
            Some(TalkShortcut {
                face: Face::X,
                shoulder: None,
            }),
        ] {
            let mut pad = gesture(json!({"face":"PAD2","shoulder":"PADLSHOULDER"}));
            assert_eq!(pad.step(Edge(PageLeft, true)), Action::None);
            assert_eq!(pad.step(Edge(BACK, true)), Start);
            assert_eq!(pad.bind(next), Cancel);
            assert_eq!(pad.step(Edge(BACK, false)), Action::None);
            assert_eq!(pad.step(Edge(PageLeft, false)), Action::None);
            assert_eq!(
                pad.step(Edge(FaceLeft, true)),
                if next.is_some() { Start } else { Action::None }
            );
        }
    }
}
