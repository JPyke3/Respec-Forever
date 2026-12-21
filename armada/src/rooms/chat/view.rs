use super::*;
use crate::companion::focus::{button as press, button_with_id, confirm_button, press_button};
use crate::input_controls::PadPress;
use crate::localization::{tr, tr_format};
use crate::platform::PadButton;
use crate::rooms::{Pane, Surface, action, note, pane_scroll, surface};
use crate::skin::{self, MUTED, SERIF};
use iced::widget::text::Shaping;
use iced::widget::text_editor::TextEditor;
use iced::widget::{Space, canvas, column, container, mouse_area, opaque, row, stack, text};
use iced::{Alignment, Color, Fill, Length, Point, Rectangle, Renderer, Theme, mouse};

pub(super) const REVIEW_EDIT_FOCUS: &str = "chat-review-edit";

struct Mic;

impl canvas::Program<RoomMessage> for Mic {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = crate::companion::paint::frame(renderer, bounds);
        let tint = skin::colors(theme).accent;
        frame.fill(
            &canvas::Path::rounded_rectangle(
                Point::new(7., 2.),
                iced::Size::new(8., 13.),
                4.0.into(),
            ),
            tint,
        );
        frame.stroke(
            &canvas::Path::new(|p| {
                p.move_to(Point::new(4., 10.));
                p.quadratic_curve_to(Point::new(4., 17.), Point::new(11., 17.));
                p.quadratic_curve_to(Point::new(18., 17.), Point::new(18., 10.));
                p.move_to(Point::new(11., 17.));
                p.line_to(Point::new(11., 21.));
                p.move_to(Point::new(7., 21.));
                p.line_to(Point::new(15., 21.));
            }),
            canvas::Stroke::default().with_width(1.5).with_color(tint),
        );
        vec![frame.into_geometry()]
    }
}

fn control(label: &str, selected: bool, message: Message) -> Pane<'static> {
    press(
        action(
            text(tr(label).to_owned())
                .size(16)
                .center()
                .wrapping(text::Wrapping::WordOrGlyph),
            selected,
        ),
        RoomMessage::Chat(message),
    )
}

fn status_line(status: &str) -> Option<Pane<'static>> {
    (!status.is_empty()).then(|| {
        note(status.to_owned())
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
            .into()
    })
}

pub(super) struct Choice {
    label: String,
    color: Color,
    pub selected: bool,
    message: Message,
}

impl Choice {
    pub fn same_choice(&self, other: &Self) -> bool {
        match (&self.message, &other.message) {
            (Message::Tab(Some(a)), Message::Tab(Some(b)))
            | (Message::Target(_, a), Message::Target(_, b)) => a == b,
            (Message::Tab(None), Message::Tab(None)) => true,
            (Message::Filter(a), Message::Filter(b)) => a == b,
            _ => false,
        }
    }
}

pub(super) fn shorten(label: &str, limit: usize) -> String {
    if label.chars().count() > limit {
        format!("{}…", label.chars().take(limit - 1).collect::<String>())
    } else {
        label.to_owned()
    }
}

fn face(tab: &Tab) -> (String, Color) {
    match tab {
        None => (tr("All").into(), skin::GOLD),
        Some(Channel::Whisper(name)) => (name.clone(), color(chat_color("whisper"))),
        Some(target) => (target.caption(), target.tint()),
    }
}

impl State {
    pub(crate) fn band(&self) -> (String, Color, bool) {
        let (label, color) = face(&self.tabs.selected());
        (shorten(&label, 22), color, self.tabs.other_unread())
    }

    pub(crate) fn lines(&self) -> impl Iterator<Item = (&str, Color)> {
        self.lines.iter().map(|(line, tint)| (line.as_str(), *tint))
    }

    pub(super) fn refresh_lines(&mut self) {
        let selected = self
            .copy_whisper
            .clone()
            .map(Channel::Whisper)
            .or_else(|| self.tabs.selected());
        self.lines = rows(&self.log["lines"], 160)
            .filter(|line| self.tabs.shows(&selected, line))
            .filter_map(|line| {
                let body = clean(&line["text"], 800, false);
                if body.is_empty() {
                    return None;
                }
                let ch = word(&line["ch"]);
                let who = word(&line["who"]);
                let label = match ch.as_str() {
                    "channel" => word(&line["chan"]),
                    "whisper" if line["dir"] == "out" => format!("→ {who}"),
                    "whisper" => who.clone(),
                    _ => ch
                        .chars()
                        .next()
                        .map(|first| {
                            tr(&format!(
                                "{}{}",
                                first.to_uppercase(),
                                &ch[first.len_utf8()..]
                            ))
                            .to_owned()
                        })
                        .unwrap_or_default(),
                };
                let speaker = if who.is_empty() || ch == "whisper" || line["style"] == "plain" {
                    String::new()
                } else {
                    format!("{who}: ")
                };
                let line = if label.is_empty() {
                    body
                } else {
                    format!("[{label}] {speaker}{body}")
                };
                Some((line, color(chat_color(&ch))))
            })
            .collect();
    }

    pub(super) fn options(&self, menu: Menu) -> Vec<Choice> {
        if menu == Menu::Filters {
            let hidden = &self.tabs.prefs.hidden;
            let filters = self.tabs.filters();
            let all = filters.iter().all(|(key, _)| !hidden.contains(key));
            return std::iter::once((String::new(), tr("All").into()))
                .chain(filters)
                .map(|(key, label)| {
                    let selected = if key.is_empty() {
                        all
                    } else {
                        !hidden.contains(&key)
                    };
                    Choice {
                        label,
                        color: skin::TEXT,
                        selected,
                        message: Message::Filter(key),
                    }
                })
                .collect();
        }
        let home = menu == Menu::Home;
        let active = match menu {
            Menu::Home => self.tabs.selected(),
            Menu::Talk => Some(self.tabs.prefs.talk.clone()),
            _ => Some(self.target()),
        };
        let mut choices = self.tabs.choices(!home);
        if !home
            && active
                .as_ref()
                .is_some_and(|target| self.tabs.can.allows(target))
            && !choices.contains(&active)
        {
            choices.push(active.clone());
        }
        choices
            .into_iter()
            .map(|tab| {
                let selected = tab == active;
                let (mut label, color) = face(&tab);
                let message = if home {
                    if !selected && self.tabs.unread(&tab) {
                        label.push_str("  ●");
                    }
                    Message::Tab(tab)
                } else {
                    let target = tab.expect("send targets exclude All");
                    label = target.caption();
                    Message::Target(menu, target)
                };
                Choice {
                    label,
                    color,
                    selected,
                    message,
                }
            })
            .collect()
    }

    pub(super) fn focus_choice(&mut self, cursor: usize, count: usize) -> Task<RoomMessage> {
        use iced::widget::scrollable::{self, RelativeOffset};
        self.cursor = cursor.min(count - 1);
        scrollable::snap_to(
            scrollable::Id::new("chat-choices"),
            RelativeOffset {
                x: 0.,
                y: self.cursor as f32 / (count - 1).max(1) as f32,
            },
        )
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub(crate) fn navigate(&mut self, press: PadPress) -> Option<Message> {
        use PadButton::{Accept, Back, Down, Up};
        use PadPress::{Navigate, PageLeft, PageRight};
        if matches!(press, PageLeft | PageRight) {
            let choices = self.tabs.choices(false);
            let index = choices
                .iter()
                .position(|tab| *tab == self.tabs.selected())?;
            let next = index
                .saturating_add_signed(if press == PageRight { 1 } else { -1 })
                .min(choices.len() - 1);
            return Some(Message::Tab(choices[next].clone()));
        }
        if let Some(menu) = self.menu {
            let choices = self.options(menu);
            self.cursor = self.cursor.min(choices.len() - 1);
            return Some(match press {
                Navigate(Back) | PadPress::FaceTop => Message::Close,
                Navigate(Accept) => choices[self.cursor].message.clone(),
                Navigate(Up | Down) => Message::Cursor(
                    self.cursor
                        .saturating_add_signed(if press == Navigate(Up) { -1 } else { 1 })
                        .min(choices.len() - 1),
                ),
                _ => return None,
            });
        }
        (press == PadPress::Select).then_some(Message::Menu(Menu::Filters))
    }

    pub(crate) fn overlay(&self) -> Option<Pane<'static>> {
        let menu = self.menu?;
        let title = match menu {
            Menu::Home => "Chat",
            Menu::Talk => "Hold to Talk",
            Menu::Send => "Send to",
            Menu::Filters => "Filters",
        };
        let choices = self.options(menu);
        let cursor = self.cursor.min(choices.len() - 1);
        let items = column(choices.into_iter().enumerate().map(|(i, choice)| {
            let mark = match (menu, choice.selected) {
                (Menu::Filters, true) => "[x]",
                (Menu::Filters, false) => "[ ]",
                (_, true) => "●",
                _ => " ",
            };
            confirm_button(
                crate::rooms::cursor_action(
                    row![
                        text(mark)
                            .shaping(Shaping::Advanced)
                            .size(16)
                            .width(32)
                            .color(skin::GOLD),
                        text(choice.label)
                            .shaping(Shaping::Advanced)
                            .size(17)
                            .color(choice.color)
                    ],
                    i == cursor,
                )
                .width(Fill)
                .padding([6, 12]),
                RoomMessage::Chat(choice.message),
            )
        }))
        .spacing(3);
        let panel = container(
            column![
                row![
                    text(tr(title))
                        .font(SERIF)
                        .size(22)
                        .color(skin::GOLD)
                        .width(Fill),
                    crate::companion::focus::button_with_id(
                        action(text(tr("Close")).size(16), false),
                        RoomMessage::Chat(Message::Close),
                        Some("chat-menu")
                    )
                ]
                .align_y(iced::Alignment::Center),
                pane_scroll(items)
                    .id(iced::widget::scrollable::Id::new("chat-choices"))
                    .height(Length::Shrink),
            ]
            .spacing(8),
        )
        .style(skin::panel)
        .padding(14)
        .width(380)
        .max_height(470);
        Some(
            stack![
                opaque(
                    mouse_area(container(Space::new(Fill, Fill)).style(|_| {
                        container::Style::default().background(Color::from_rgba(0., 0., 0., 0.52))
                    }))
                    .on_press(RoomMessage::Chat(Message::Close))
                ),
                container(opaque(panel)).center(Fill)
            ]
            .into(),
        )
    }

    pub(super) fn feed(&self, line_size: f32, width: f32) -> Pane<'_> {
        let mut messages = self.lines().peekable();
        let selected = self.tabs.selected();
        let lines = if messages.peek().is_none() {
            column![note(tr(if selected.is_none() {
                "Waiting for chat"
            } else {
                "No messages in this channel."
            }))]
        } else {
            column(messages.map(|(line, tint)| {
                text(line)
                    .font(skin::body_font())
                    .shaping(Shaping::Advanced)
                    .size(line_size)
                    .color(tint)
                    .into()
            }))
            .spacing(6)
        };
        let log = surface(
            container(pane_scroll(lines).height(Length::Shrink).anchor_bottom())
                .width(Fill)
                .align_bottom(Fill),
            Surface::List,
        );
        let choices = self.tabs.choices(false);
        let index = choices
            .iter()
            .position(|t| *t == selected)
            .unwrap_or_default();
        let fit = (((width - 200.) / 95.) as usize).clamp(2, choices.len());
        let start = index
            .saturating_sub((fit - 2) / 2)
            .clamp(1, choices.len() - fit + 1);
        let tab = |key: Tab| {
            let (mut label, tint) = face(&key);
            if let Some(Channel::Named(name)) = &key {
                label = match name.as_str() {
                    "LookingForGroup" => "LFG".into(),
                    "LocalDefense" => tr("Defense").into(),
                    "WorldDefense" => tr("World").into(),
                    _ => label,
                };
            }
            let dot = if key != selected && self.tabs.unread(&key) {
                " ●"
            } else {
                ""
            };
            let label = text(format!("{}{dot}", shorten(&label, 8)))
                .shaping(Shaping::Advanced)
                .size(15)
                .color(tint)
                .center()
                .width(Fill)
                .wrapping(iced::widget::text::Wrapping::None);
            confirm_button(
                action(label, key == selected)
                    .padding([5, 2])
                    .width(Fill)
                    .height(36),
                RoomMessage::Chat(Message::Tab(key)),
            )
        };
        let arrow = |label: &'static str, step: isize| -> Pane<'static> {
            let button = action(text(label).size(19).center().width(Fill), false)
                .width(36)
                .height(36);
            if let Some(key) = index.checked_add_signed(step).and_then(|i| choices.get(i)) {
                confirm_button(button, RoomMessage::Chat(Message::Tab(key.clone())))
            } else {
                button.into()
            }
        };
        let bar = row![arrow("‹", -1), tab(None)]
            .extend(choices[start..start + fit - 1].iter().cloned().map(tab))
            .push(arrow("›", 1))
            .push_maybe(selected.is_none().then(|| {
                press(
                    action(text(tr("Filters")).size(15), false).height(36),
                    RoomMessage::Chat(Message::Menu(Menu::Filters)),
                )
            }))
            .spacing(4);
        column![bar, log].spacing(5).height(Fill).into()
    }

    fn destination(&self, target: &Channel, picker: Option<Menu>, width: Length) -> Pane<'static> {
        let label = target.caption();
        let text = text(format!(
            "{}{}",
            shorten(&label, 16),
            if picker.is_some() { "  ▴" } else { "" }
        ))
        .shaping(Shaping::Advanced)
        .size(16)
        .color(target.tint())
        .center()
        .width(if width == Length::Shrink {
            Length::Shrink
        } else {
            Fill
        })
        .wrapping(text::Wrapping::WordOrGlyph);
        let chip = action(text, false).width(width).padding([8, 6]);
        let chip = if let Some(menu) = picker {
            press(chip, RoomMessage::Chat(Message::Menu(menu)))
        } else {
            chip.into()
        };
        if label.chars().count() > 16 {
            super::super::hint(chip, label)
        } else {
            chip
        }
    }

    pub(crate) fn keyboard_button(&self, layout: Layout) -> Pane<'static> {
        let (label, size, id) = if self.review.is_some() {
            ("Edit", 16, REVIEW_EDIT_FOCUS)
        } else if layout == Layout::Pod {
            ("Type", 19, POD_TYPE_FOCUS)
        } else if matches!(self.board, InputBoard::Closed) {
            ("Type", 16, POD_TYPE_FOCUS)
        } else {
            ("Keyboard", 16, POD_TYPE_FOCUS)
        };
        button_with_id(
            action(
                text(tr(label))
                    .size(size)
                    .center()
                    .wrapping(text::Wrapping::WordOrGlyph),
                matches!(self.board, InputBoard::Keyboard(_)),
            ),
            RoomMessage::Chat(Message::ToggleKeyboard),
            Some(id),
        )
    }

    fn mic(&self, shortcut: Option<Pane<'static>>, width: Length) -> Pane<'static> {
        let caption = |label: &'static str| {
            text(label)
                .shaping(Shaping::Advanced)
                .size(17)
                .wrapping(text::Wrapping::WordOrGlyph)
        };
        let contents = row![canvas::Canvas::new(Mic).width(22).height(22)]
            .spacing(8)
            .align_y(Alignment::Center);
        let contents = if let Some(speech) = &self.talk {
            contents.push(caption(tr(if speech.talk.recording() {
                "Listening"
            } else {
                "Transcribing"
            })))
        } else if let Some(shortcut) = shortcut
            && let Some((before, after)) = tr("Hold {shortcut} to talk").split_once("{shortcut}")
        {
            let phrase = |part: &'static str| {
                let part = part.trim();
                (!part.is_empty()).then(|| caption(part))
            };
            contents
                .push_maybe(phrase(before))
                .push(shortcut)
                .push_maybe(phrase(after))
        } else {
            contents.push(caption(tr("Hold to Talk")))
        };
        press_button(
            action(
                container(contents)
                    .width(if width == Length::Shrink {
                        Length::Shrink
                    } else {
                        Fill
                    })
                    .align_x(Alignment::Center),
                true,
            )
            .width(width)
            .padding([9, 12]),
            RoomMessage::Chat(self.talk_down(TalkInput::Pointer)),
            RoomMessage::Chat(Message::TalkUp(TalkInput::Pointer)),
        )
    }

    pub(crate) fn voice_controls(&self, shortcut: Option<Pane<'static>>) -> Option<Pane<'static>> {
        (self.copy_whisper.is_none()).then(|| {
            if self.review.is_some() {
                return control("Cancel", false, Message::CancelSpeech);
            }
            let trailing = if self.talk.is_some() {
                control("Cancel", false, Message::CancelSpeech)
            } else {
                self.destination(&self.tabs.prefs.talk, Some(Menu::Talk), Length::Shrink)
            };
            row![self.mic(shortcut, Length::Shrink), trailing]
                .spacing(4)
                .align_y(Alignment::Center)
                .into()
        })
    }

    fn room_voice(&self, shortcut: Option<Pane<'static>>, ui_scale: f32) -> Pane<'_> {
        let (target, picker) = match &self.talk {
            Some(speech) => (&speech.target, None),
            None => (&self.tabs.prefs.talk, Some(Menu::Talk)),
        };
        let controls = row![
            self.mic(shortcut, Length::FillPortion(2)),
            self.destination(target, picker, Fill),
        ]
        .spacing(7)
        .align_y(Alignment::Center);
        let controls = if self.talk.is_some() {
            controls.push(control("Cancel", false, Message::CancelSpeech))
        } else {
            controls
                .push(self.keyboard_button(Layout::Room))
                .push(control("Quick chat", false, Message::TogglePhrases))
        };
        column![controls]
            .push_maybe(self.talk.as_ref().and_then(|speech| {
                (!speech.preview.text().is_empty())
                    .then(|| self.field(&speech.preview, ui_scale, false, false))
            }))
            .push_maybe(status_line(tr(self.status)))
            .spacing(7)
            .into()
    }

    fn field<'a>(
        &self,
        editor: &'a Editor,
        ui_scale: f32,
        compact: bool,
        editable: bool,
    ) -> Pane<'a> {
        let height = if compact {
            DRAFT_HEIGHT_PX / 2.0 + DRAFT_PADDING_PX
        } else {
            DRAFT_HEIGHT_PX
        };
        let field = TextEditor::new(&editor.content)
            .font(skin::body_font())
            .size(CHAT_DRAFT_PX / ui_scale)
            .line_height(DRAFT_LINE_HEIGHT)
            .padding(DRAFT_PADDING_PX / ui_scale)
            .height(height / ui_scale);
        if editable {
            field
                .placeholder(tr("Write a chat draft"))
                .on_action(|edit| RoomMessage::Chat(Message::Edit(edit)))
                .into()
        } else {
            field
                .style(|theme, _| {
                    use iced::widget::text_editor::{self, Status};
                    let mut style = text_editor::default(theme, Status::Active);
                    style.border.color = skin::GOLD;
                    style
                })
                .into()
        }
    }

    fn board(&self) -> Option<Pane<'_>> {
        match &self.board {
            InputBoard::Closed | InputBoard::Editing => None,
            InputBoard::Keyboard(board) => Some(board.view(
                "Chat keyboard",
                "",
                keyboard::Layout::Chat,
                |key| RoomMessage::Chat(Message::Key(key)),
            )),
            InputBoard::Phrases => Some(
                column(PRESETS.chunks(4).map(|phrases| {
                    row(phrases.iter().map(|&phrase| {
                        press(
                            action(text(phrase).size(16).center().width(Fill), false)
                                .width(Fill)
                                .height(38),
                            RoomMessage::Chat(Message::Phrase(phrase)),
                        )
                    }))
                    .spacing(5)
                    .into()
                }))
                .spacing(5)
                .into(),
            ),
        }
    }

    fn draft_controls(
        &self,
        ui_scale: f32,
        controls: Option<&InputControls>,
        options: Options,
        layout: Layout,
    ) -> Pane<'_> {
        let review = self.review.is_some();
        let typed = !review;
        let pod = layout == Layout::Pod;
        let draft = self.draft.text();
        let target = self.target();
        let command = is_command(&draft);
        let error = (!draft.is_empty())
            .then(|| validate_draft(&draft).err())
            .flatten();
        let can_copy = !draft.trim().is_empty() && error.is_none();
        let capture = controls.and_then(InputControls::chat_capture);
        let available = self.tabs.can.allows(&target);
        let copy_only = command || self.copy_whisper.is_some();
        let send = capture
            .filter(|_| can_copy && available && !copy_only)
            .map(|capture| {
                confirm_button(
                    action(text(tr("Send")).size(16).center(), true),
                    RoomMessage::Chat(Message::Send(capture, target.clone(), draft.clone())),
                )
            });
        let status = if let Some(error) = error {
            tr(error).to_owned()
        } else if !self.status.is_empty() {
            tr(self.status).to_owned()
        } else if !available {
            tr("This chat is no longer available.").to_owned()
        } else if can_copy && (copy_only || send.is_none()) {
            if let Channel::Whisper(name) = &target
                && !command
            {
                tr_format(
                    "Paste the draft into a whisper to {name} in WoW.",
                    &[("name", name)],
                )
            } else {
                tr(COPY_HINT).to_owned()
            }
        } else {
            String::new()
        };
        let picker = (typed && (self.copy_whisper.is_some() || self.tabs.selected().is_none()))
            .then_some(Menu::Send);
        let destination = self.destination(&target, picker, Length::Fixed(158.));
        let editing = matches!(self.board, InputBoard::Keyboard(_));
        let field = self.field(&self.draft, ui_scale, editing, true);
        let field: Pane<'_> = if pod {
            row![destination, field]
                .spacing(7)
                .align_y(Alignment::Center)
                .into()
        } else {
            column![
                row![destination]
                    .push_maybe(typed.then(|| control("Back", false, Message::CloseComposer)))
                    .push(self.keyboard_button(layout))
                    .push_maybe(typed.then(|| control(
                        "Quick chat",
                        matches!(self.board, InputBoard::Phrases),
                        Message::TogglePhrases,
                    )))
                    .spacing(7)
                    .width(Fill)
                    .wrap(),
                field,
            ]
            .spacing(7)
            .into()
        };
        let tools = row![
            text(format!(
                "{} / {MAX_DRAFT_BYTES} {}",
                draft.len(),
                tr("bytes")
            ))
            .color(MUTED)
            .size(14)
        ]
        .push_maybe((pod && typed).then(|| {
            control(
                "Quick chat",
                matches!(self.board, InputBoard::Phrases),
                Message::TogglePhrases,
            )
        }))
        .push_maybe((!draft.is_empty()).then(|| control("Clear", false, Message::Clear)))
        .push_maybe((review && !pod).then(|| control("Back", false, Message::CancelSpeech)))
        .push_maybe(
            (can_copy && (pod || send.is_none()))
                .then(|| control("Copy draft", send.is_none(), Message::Copy)),
        )
        .push_maybe(send)
        .spacing(7)
        .width(Fill)
        .wrap();
        column![field, tools]
            .push_maybe(status_line(&status))
            .push_maybe(self.draft.strip(options, &[], &self.local, |pick| {
                RoomMessage::Chat(Message::Suggestion(pick))
            }))
            .push_maybe(self.board())
            .spacing(7)
            .into()
    }

    pub(crate) fn view<'a>(
        &'a self,
        width: f32,
        ui_scale: f32,
        controls: Option<&InputControls>,
        options: Options,
        layout: Layout,
        shortcut: Option<Pane<'static>>,
    ) -> Pane<'a> {
        let composer = match (layout, &self.talk) {
            (Layout::Pod, Some(speech)) => {
                column![self.field(&speech.preview, ui_scale, false, false)]
                    .push_maybe(status_line(tr(self.status)))
                    .spacing(7)
                    .into()
            }
            (Layout::Room, Some(_)) => self.room_voice(shortcut, ui_scale),
            (Layout::Room, None)
                if self.review.is_none()
                    && self.copy_whisper.is_none()
                    && matches!(self.board, InputBoard::Closed) =>
            {
                self.room_voice(shortcut, ui_scale)
            }
            _ => self.draft_controls(ui_scale, controls, options, layout),
        };
        column![
            self.feed(CHAT_LINE_PX / ui_scale, width),
            container(composer)
                .width(Fill)
                .padding(10)
                .style(skin::panel),
        ]
        .spacing(7)
        .width(Fill)
        .height(Fill)
        .into()
    }
}
