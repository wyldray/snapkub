//! What the editor looks like.

use std::borrow::Cow;

use application::{
    edit::{Picked, Tool},
    ports::PortError,
};
use domain::{
    document::{
        BACKGROUND_CORNER, BADGE_RADIUS, BADGE_TIP, Badge, Bend, Choices, DOWN, FIRST_NUMBERS,
        Figure, FontName, Head, Icon, LineStyle, PicPoint, PicRect, Shape, Swatch,
    },
    geometry::{DipPoint, DipRect, DipSize, PxPoint, PxRect, Scale},
    picture::Picture,
    scaling::{magnified, scaled, scaled_rows},
};

use super::{
    Bar, Done, Editor, EditorCommand, Home, centred, choice,
    line_menu::{self, Offer},
    plan::{self, Tray},
    popup::Popup,
};
use crate::{
    face::{Drop, Stage},
    glass::Glass,
    icons, mark_icons,
    painter::{Align, OWN_FONT, Painter, Type},
    panel::{Control, Kind, View},
    sheet, step_badge,
    strings::{self, editor as words, keys},
    surface::Surface,
    text_field::Look,
    theme::{Colour, DARK_INK, DIM, SHADOW, SNAP, Theme, WHITE, corner},
    voice::{Note, Role, Spoken},
};

const GRID: f32 = 20.0;
/// Every so many lines one is stronger.
const GRID_STRONG: usize = 5;
const SHEET_SHADOW: Drop = Drop {
    down: 12.0,
    blur: 36.0,
    colour: SHADOW.alpha(0.18),
};
/// What is there but of no use right now.
const FAINT: f32 = 0.4;
const ICON: f32 = 22.0;
const TOOL_ICON: f32 = 24.0;
const SWATCH: f32 = 28.0;
const HOLDS_PICTURES: EditorCommand = EditorCommand::Tool(Tool::Picture);
/// The sign that a button opens something.
const OPENS: f32 = 16.0;
pub(super) const GRIP: f32 = 10.0;
const CROP_LINE: f32 = 2.5;
const CROP_DASH: [f32; 2] = [8.0, 6.0];
/// Numbers of the notes. A number is never used for another note.
const NOTE_QUESTION: u32 = 1;
const NOTE_HINT: u32 = 2;
const NOTE_SIZE: u32 = 3;
const NOTE_WIDTH: u32 = 4;
const NOTE_STEPPER: u32 = 5;
const NOTE_WARNING: u32 = 6;

/// The buttons of the tools, from top to bottom: what they do, what they are called and their icon.
const TOOL_BUTTONS: [(EditorCommand, [&str; 3], &str); plan::TOOLS] = [
    (EditorCommand::Tool(Tool::Pen), words::PEN, icons::EDIT),
    (
        EditorCommand::Tool(Tool::Highlighter),
        words::HIGHLIGHTER,
        icons::HIGHLIGHTER,
    ),
    (EditorCommand::Tool(Tool::Arrow), words::ARROW, icons::ARROW),
    (
        EditorCommand::Tool(Tool::Figure),
        words::FIGURE,
        icons::FIGURE,
    ),
    (EditorCommand::Tool(Tool::Text), words::TEXT, icons::TEXT),
    (EditorCommand::Tool(Tool::Step), words::STEP, icons::STEP),
    (EditorCommand::Tool(Tool::Icon), words::ICON, icons::SMILE),
    (HOLDS_PICTURES, words::PICTURE, icons::PICTURE),
    (EditorCommand::Tool(Tool::Cover), words::COVER, icons::COVER),
    (EditorCommand::Tool(Tool::Crop), words::CROP, icons::CROP),
    (EditorCommand::Backdrop, words::BACKDROP, icons::BACKDROP),
];

impl View for Editor {
    type Command = EditorCommand;

    fn size(&self) -> DipSize {
        self.plan.size
    }

    fn controls(&self) -> Vec<Control<EditorCommand>> {
        let mut all = self.header_controls();
        all.extend(TOOL_BUTTONS.iter().enumerate().map(|(i, tool)| {
            let (command, [name, ..], _) = *tool;
            // Only the tool in the hand is full of colour. The backdrop is on or off beside it.
            let is_on = command == EditorCommand::Tool(self.editing.tool());
            choice(is_on, command, self.plan.tool(i)).tip(name)
        }));
        match self.bar() {
            Bar::Nothing => {}
            Bar::Pictures => {
                all.push(Control::plain(EditorCommand::Browse, self.plan.browse()));
            }
            Bar::Covers => {
                let button = if self.is_finding {
                    Control::plain(EditorCommand::StopFinding, self.plan.browse())
                } else {
                    Control::plain(EditorCommand::FindPrivate, self.plan.browse())
                        .tip(words::FIND_TIP)
                };
                all.push(button);
            }
            Bar::Colours(tray) => {
                let names = Swatch::ALL.into_iter().zip(words::COLOURS).enumerate();
                all.extend(names.map(|(i, (colour, name))| {
                    let command = EditorCommand::Colour(colour);
                    Control::plain(command, self.plan.colour(tray, i)).tip(name)
                }));
                match tray {
                    Tray::Nothing => {}
                    Tray::Font => {
                        let place = self.plan.fonts_button();
                        all.push(Control::plain(EditorCommand::Fonts, place).tip(words::FONT_TIP));
                        let size = self.choices().letters.size;
                        all.extend(self.stepper(
                            (EditorCommand::Smaller, size.smaller().is_some()),
                            (EditorCommand::Larger, size.larger().is_some()),
                            words::SIZE_STEPS,
                        ));
                    }
                    Tray::Badges => {
                        let names = Badge::ALL.into_iter().zip(words::BADGES).enumerate();
                        all.extend(names.map(|(i, (badge, name))| {
                            let is_on = badge == self.choices().badge;
                            let place = self.plan.small(tray, i);
                            choice(is_on, EditorCommand::Badge(badge), place).tip(name)
                        }));
                        let first = self.editing.first_number();
                        all.extend(self.stepper(
                            (EditorCommand::CountDown, first > *FIRST_NUMBERS.start()),
                            (EditorCommand::CountUp, first < *FIRST_NUMBERS.end()),
                            words::COUNT_STEPS,
                        ));
                    }
                    Tray::Figures => {
                        let names = Figure::ALL.into_iter().zip(words::FIGURES).enumerate();
                        all.extend(names.map(|(i, (figure, name))| {
                            let is_on = figure == self.choices().figure;
                            let place = self.plan.small(tray, i);
                            choice(is_on, EditorCommand::Figure(figure), place).tip(name)
                        }));
                        let filled = Control::plain(EditorCommand::Filled, self.plan.filled());
                        all.push(filled.tip(words::FILLED));
                    }
                    Tray::Icon => {
                        let place = self.plan.icons_button();
                        all.push(Control::plain(EditorCommand::Icons, place));
                    }
                    Tray::Line => {}
                }
                if matches!(tray, Tray::Line | Tray::Figures | Tray::Icon) {
                    let place = self.plan.line_button(tray);
                    let button = Control::plain(EditorCommand::Lines, place).tip(self.lines_tip());
                    all.push(or_off(self.has_line(), button));
                }
            }
            Bar::Question => all.extend([
                Control::plain(EditorCommand::Lose, self.plan.lose()),
                Control::main(EditorCommand::Keep, self.plan.keep()),
            ]),
        }
        // Last, because it lies on top.
        all.extend(self.popup.iter().flat_map(Popup::controls));
        all
    }

    fn can_drag(&self, at: DipPoint) -> bool {
        self.plan.header().contains(at)
    }

    fn canvas(&self) -> Option<PxRect> {
        Some(self.scale.rect_px(self.plan.canvas()))
    }

    fn is_typing(&self) -> bool {
        self.is_writing() || self.popup.is_some()
    }

    fn is_solid(&self) -> bool {
        true
    }

    fn takes_free_keys(&self) -> bool {
        true
    }

    fn rescale(&mut self, scale: Scale) {
        self.reshaped(|editor| editor.scale = scale);
    }

    fn dress(&self, stage: &mut Stage) {
        self.dressed.set(Some(self.look_of_dress()));
        stage.clear();
        let theme = stage.theme();
        // Whatever cannot be drawn is left out. The buttons still work.
        let _ = stage.paint(|p| paper(p, self.plan.all(), &theme));
        stage.shadow(self.fit().seen(), SHEET_SHADOW, self.plan.canvas());
        let _ = stage.paint(|p| self.paint_name(p, &theme));
        let icons = self.out_icons();
        let all = self.plan.all();
        for pane in [
            self.plan.steps_pane(icons),
            self.plan.out_pane(icons),
            self.plan.window_pane(),
            self.plan.tools_pane(),
        ] {
            stage.glass(pane, Glass::CLEAR, theme.clear, all);
        }
        let below = match self.bar() {
            Bar::Nothing => None,
            Bar::Pictures | Bar::Covers => Some(self.plan.browse_bar()),
            Bar::Colours(tray) => Some(self.plan.bar(tray)),
            Bar::Question => Some(self.plan.question()),
        };
        if let Some(below) = below {
            stage.glass(below, Glass::PANEL, theme.panel, all);
        }
        // After the panes, so that their shadows do not look like a part of the picture.
        self.lay_sheet(stage);
    }

    fn set_out(&self, stage: &mut Stage) {
        self.lay_seen_rows(stage);
        self.lay_settling_sheet(stage);
    }

    fn paint(&self, p: &Painter, theme: &Theme) {
        self.paint_work(p, theme);
        self.paint_scroll_bar(p, theme);
        self.paint_hint(p, theme);
        let style = Type::regular(15.0);
        if let Some(place) = self.size_place() {
            p.text(&self.size_words(), place, style, Align::Right, theme.muted);
        }
        if let Bar::Colours(tray) = self.bar()
            && tray != Tray::Nothing
        {
            p.fill(self.plan.tray_line(tray), 0.0, theme.line);
            self.paint_stepper(tray, p, theme);
        }
        if self.is_asking {
            let bar = self.plan.question();
            let room = self.plan.lose().x - bar.x - 22.0;
            let text = DipRect::new(bar.x + 22.0, bar.y, room, bar.h);
            let [question, ..] = self.question();
            p.text(question, text, Type::regular(17.0), Align::Left, theme.ink);
        }
        self.paint_field(p);
        self.paint_warning(p, theme);
        if let Some(popup) = &self.popup {
            popup.paint(p, theme);
        }
    }

    fn paint_control(&self, c: &Control<EditorCommand>, _: bool, p: &Painter, theme: &Theme) {
        let ink = match c.kind {
            Kind::Main => WHITE,
            Kind::Off => theme.ink.alpha(FAINT),
            _ => theme.ink,
        };
        let icon = |path| {
            let r = centred(c.place, ICON);
            p.icon(path, icons::VIEW, r, icons::STROKE, ink);
        };
        let save = Type::regular(16.0);
        let loud = Type::medium(18.0);
        if self.is_switched_on(c.command) {
            let ring = c.place.inset(3.0);
            p.outline(ring, corner::BUTTON - 2.0, 2.0, SNAP);
        }
        let [_, lose, keep] = self.question();
        let done = self.done.map(|(done, _)| done);
        match c.command {
            EditorCommand::Undo => icon(icons::UNDO),
            EditorCommand::Redo => icon(icons::REDO),
            EditorCommand::Delete => icon(icons::BIN),
            EditorCommand::Smaller | EditorCommand::CountDown => icon(icons::MINUS),
            EditorCommand::Larger | EditorCommand::CountUp => icon(icons::PLUS),
            EditorCommand::Read => icon(icons::READ),
            EditorCommand::Pin if done == Some(Done::Pinned) => icon(icons::TICK),
            EditorCommand::Pin => icon(icons::PIN),
            EditorCommand::Close => icon(icons::CLOSE),
            EditorCommand::Minimise => icon(icons::MINIMISE),
            EditorCommand::FillScreen if self.fills_screen() => icon(icons::UNFILL),
            EditorCommand::FillScreen => icon(icons::FILL),
            EditorCommand::Save if done == Some(Done::Saved) => {
                labelled(p, c.place, icons::TICK, words::SAVED, save, ink);
            }
            EditorCommand::Save => {
                labelled(p, c.place, icons::SAVE, words::SAVE, save, ink);
            }
            EditorCommand::Main => {
                let (icon, label) = match (self.home, done) {
                    (_, Some(Done::Copied)) => (icons::TICK, words::COPIED),
                    (Home::Clipboard, _) => (icons::COPY, words::COPY),
                    (Home::Set | Home::Pin, _) => (icons::TICK, words::DONE),
                };
                labelled(p, c.place, icon, label, loud, ink);
            }
            EditorCommand::Tool(_) | EditorCommand::Backdrop => {
                let Some((_, _, path)) = TOOL_BUTTONS.iter().find(|t| t.0 == c.command) else {
                    return;
                };
                let r = centred(c.place, TOOL_ICON);
                p.icon(path, icons::VIEW, r, icons::STROKE, ink);
                if c.command == EditorCommand::Tool(Tool::Cover) {
                    p.shape(icons::COVER_BAR, icons::VIEW, r, ink);
                }
            }
            EditorCommand::Colour(colour) => {
                self.paint_swatch(centred(c.place, SWATCH), colour, p, theme);
            }
            EditorCommand::Badge(badge) => {
                paint_badge_button(c.place, badge, c.kind == Kind::Main, p, theme);
            }
            EditorCommand::Figure(figure) => {
                let r = centred(c.place, TOOL_ICON);
                let r = DipRect::new(r.x + 2.0, r.y + 3.0, r.w - 4.0, r.h - 6.0);
                let line = (!self.choices().is_filled).then(|| icons::STROKE.into());
                sheet::paint_figure(p, figure, r, 0.4, line, ink);
            }
            EditorCommand::Filled => {
                let r = centred(c.place, ICON);
                p.shape(icons::HALF, icons::VIEW, r, ink);
                p.icon(icons::FIGURE, icons::VIEW, r, icons::STROKE, ink);
            }
            EditorCommand::Browse => {
                labelled(p, c.place, icons::FOLDER, self.browse_words(), save, ink);
            }
            EditorCommand::FindPrivate => {
                labelled(p, c.place, icons::FIND, words::FIND, save, ink);
            }
            EditorCommand::StopFinding => {
                labelled(p, c.place, icons::CLOSE, words::FINDING, save, ink);
            }
            EditorCommand::Icon(icon) => {
                let r = centred(c.place, 28.0);
                let is_on = self.choices().icon == Some(icon);
                let ink = if is_on { WHITE } else { theme.ink };
                p.icon(mark_icons::path(icon), icons::VIEW, r, icons::STROKE, ink);
            }
            EditorCommand::Icons => {
                let icon = mark_icons::path(self.choices().icon.unwrap_or_default());
                let r = c.place;
                let square = centred(DipRect::new(r.x + 10.0, r.y, ICON, r.h), ICON);
                p.icon(icon, icons::VIEW, square, icons::STROKE, ink);
                let words = DipRect::new(square.right() + 8.0, r.y, r.w, r.h);
                p.text(
                    words::ICONS_TIP,
                    words,
                    Type::regular(16.0),
                    Align::Left,
                    ink,
                );
                paint_opens(r, p, theme);
            }
            EditorCommand::Lines => {
                let r = c.place;
                let sample = DipRect::new(r.x, r.y, r.w - OPENS - 4.0, r.h);
                line_menu::paint_sample(p, sample, self.choices(), self.offer(), ink);
                paint_opens(r, p, theme);
            }
            EditorCommand::Width(_)
            | EditorCommand::Thinner
            | EditorCommand::Thicker
            | EditorCommand::Style(_)
            | EditorCommand::Bend(_)
            | EditorCommand::Head(_) => line_menu::paint_choice(c, p, ink),
            EditorCommand::Fonts => self.paint_font_button(c.place, p, theme),
            EditorCommand::Font(row) => {
                if let Some(Popup::Fonts(fonts)) = &self.popup {
                    fonts.paint_row(row, self.choices().letters.font.as_ref(), p, theme);
                }
            }
            EditorCommand::Lose => p.text(lose, c.place, save, Align::Centre, ink),
            EditorCommand::Keep => {
                p.text(keep, c.place, Type::medium(17.0), Align::Centre, ink);
            }
        }
    }

    fn title(&self) -> Cow<'_, str> {
        words::TITLE.into()
    }

    fn spoken(&self, c: &Control<EditorCommand>) -> Spoken {
        let [_, lose, keep] = self.question();
        let done = self.done.map(|(done, _)| done);
        match c.command {
            EditorCommand::Undo => Spoken::new(words::UNDO),
            EditorCommand::Redo => Spoken::new(words::REDO),
            EditorCommand::Delete => Spoken::new(words::DELETE),
            EditorCommand::Smaller | EditorCommand::Larger => {
                let [less, more] = words::SIZE_STEPS;
                let is_more = c.command == EditorCommand::Larger;
                Spoken::new(if is_more { more } else { less })
            }
            EditorCommand::CountDown | EditorCommand::CountUp => {
                let [less, more] = words::COUNT_STEPS;
                let is_more = c.command == EditorCommand::CountUp;
                Spoken::new(if is_more { more } else { less })
            }
            EditorCommand::Read => Spoken::new(words::READ),
            EditorCommand::Pin if done == Some(Done::Pinned) => Spoken::new(words::PINNED),
            EditorCommand::Pin => Spoken::new(words::PIN),
            EditorCommand::Close => Spoken::new(words::CLOSE),
            EditorCommand::Minimise => Spoken::new(words::MINIMISE),
            EditorCommand::FillScreen if !self.can_fill() => {
                Spoken::new(self.fill_words()).hint(words::FILLS_ALREADY)
            }
            EditorCommand::FillScreen => Spoken::new(self.fill_words()),
            EditorCommand::Save if done == Some(Done::Saved) => {
                Spoken::new(words::SAVED).key(keys::SAVE)
            }
            EditorCommand::Save => Spoken::new(words::SAVE_TIP),
            EditorCommand::Main => self.spoken_main(done),
            EditorCommand::Tool(_) | EditorCommand::Backdrop => {
                let known = TOOL_BUTTONS.iter().find(|t| t.0 == c.command);
                let [name, hint, _] = known.map_or([""; 3], |(_, words, _)| *words);
                let said = Spoken::new(name).hint(hint);
                match c.command {
                    // Pressed again, it goes.
                    EditorCommand::Backdrop if self.document().background().is_some() => {
                        said.role(Role::Switch(true))
                    }
                    EditorCommand::Backdrop => Spoken::new(name).role(Role::Switch(false)),
                    EditorCommand::Tool(tool) => {
                        said.role(Role::Choice(self.editing.tool() == tool))
                    }
                    _ => said,
                }
            }
            EditorCommand::Colour(colour) => {
                let at = Swatch::ALL.iter().position(|s| *s == colour);
                let name = at.and_then(|i| words::COLOURS.get(i));
                let said = Spoken::new(name.copied().unwrap_or_default());
                said.role(Role::Choice(self.editing.colour() == colour))
            }
            EditorCommand::Badge(badge) => {
                let at = Badge::ALL.iter().position(|b| *b == badge);
                let name = at.and_then(|i| words::BADGES.get(i));
                let said = Spoken::new(name.copied().unwrap_or_default());
                said.role(Role::Choice(self.choices().badge == badge))
            }
            EditorCommand::Figure(figure) => {
                let at = Figure::ALL.iter().position(|f| *f == figure);
                let name = at.and_then(|i| words::FIGURES.get(i));
                let said = Spoken::new(name.copied().unwrap_or_default());
                said.role(Role::Choice(self.choices().figure == figure))
            }
            EditorCommand::Filled => {
                Spoken::new(words::FILLED).role(Role::Switch(self.choices().is_filled))
            }
            EditorCommand::Browse => Spoken::new(self.browse_words()),
            EditorCommand::FindPrivate => Spoken::new(words::FIND).hint(words::FIND_TIP),
            EditorCommand::StopFinding => Spoken::new(words::FINDING),
            EditorCommand::Icon(icon) => {
                let said = Spoken::new(icon_name(icon));
                said.role(Role::Choice(self.choices().icon == Some(icon)))
            }
            EditorCommand::Icons => {
                let now = self.choices().icon.unwrap_or_default();
                Spoken::new(words::ICONS_TIP).hint(icon_name(now))
            }
            EditorCommand::Lines => {
                let Choices {
                    line, bend, head, ..
                } = self.choices();
                let mut now = words::width(line.width.number());
                let offer = self.offer();
                if offer >= Offer::Styles {
                    now = format!("{now} {}", style_name(line.style));
                }
                if offer >= Offer::Arrows {
                    now = format!("{now} {} {}", bend_name(*bend), head_name(*head));
                }
                Spoken::new(self.lines_tip()).hint(&now)
            }
            EditorCommand::Width(_) => Spoken::named(""),
            EditorCommand::Thinner => Spoken::new(words::WIDTH_STEPS[0]),
            EditorCommand::Thicker => Spoken::new(words::WIDTH_STEPS[1]),
            EditorCommand::Style(style) => {
                let is_on = self.choices().line.style == style;
                Spoken::new(style_name(style)).role(Role::Choice(is_on))
            }
            EditorCommand::Bend(bend) => {
                let is_on = self.choices().bend == bend;
                Spoken::new(bend_name(bend)).role(Role::Choice(is_on))
            }
            EditorCommand::Head(head) => {
                let is_on = self.choices().head == head;
                Spoken::new(head_name(head)).role(Role::Choice(is_on))
            }
            EditorCommand::Fonts => {
                Spoken::named(&words::font(self.font_name())).hint(words::FONT_TIP)
            }
            EditorCommand::Font(row) => {
                let now = self.choices().letters.font.as_ref();
                match &self.popup {
                    Some(Popup::Fonts(fonts)) => fonts.spoken(row, now),
                    _ => Spoken::named(""),
                }
            }
            EditorCommand::Lose => Spoken::new(lose),
            EditorCommand::Keep => Spoken::new(keep),
        }
    }

    /// The question, the words of the tool in the hand that replace what it does, and how large the
    /// finished picture is.
    fn notes(&self) -> Vec<Note> {
        let mut notes = Vec::new();
        if self.is_asking {
            let [question, ..] = self.question();
            let place = self.plan.question();
            notes.push(Note::new(NOTE_QUESTION, question, place));
        } else {
            // What the tool does is on the tool's button.
            let [_, hint] = self.hint();
            let is_about_now = matches!(self.editing.picked(), Picked::Mark(_));
            if is_about_now || self.is_writing() {
                let [_, place] = self.plan.hint(self.tray());
                notes.push(Note::new(NOTE_HINT, hint, place));
            }
        }
        if let Some(place) = self.size_place() {
            notes.push(Note::new(NOTE_SIZE, self.size_words(), place));
        }
        if let Bar::Colours(tray) = self.bar()
            && let Some(number) = self.stepper_number(tray)
        {
            let [_, place, _] = self.plan.stepper(tray);
            let said = match tray {
                Tray::Badges => words::counts_from(&number),
                _ => words::letters_of(&number),
            };
            notes.push(Note::new(NOTE_STEPPER, said, place));
        }
        if let Some((words, _)) = &self.warning {
            let place = self.plan.warning(0.0);
            notes.push(Note::new(NOTE_WARNING, words.to_string(), place));
        }
        if let Some(Popup::Lines(menu)) = &self.popup {
            notes.push(Note::new(NOTE_WIDTH, menu.width_in_words(), menu.number()));
        }
        notes
    }

    fn news(&self) -> Vec<String> {
        if let Some((words, _)) = &self.warning {
            return vec![words.to_string()];
        }
        if self.is_asking {
            let [question, ..] = self.question();
            return vec![question.to_owned()];
        }
        if let Some(chosen) = self.popup.as_ref().and_then(Popup::news) {
            return vec![chosen];
        }
        let done = self.done.map(|(done, _)| match done {
            Done::Copied => words::COPIED,
            Done::Saved => words::SAVED,
            Done::Pinned => words::PINNED,
            Done::Placed => words::PLACED,
        });
        let [back, again] = words::STEPPED;
        let stepped = self
            .stepped
            .map(|(_, is_back)| if is_back { back } else { again });
        stepped.or(done).map(str::to_owned).into_iter().collect()
    }
}

impl Editor {
    /// Square buttons next to the one for saving. A pin that is being edited is a pin already.
    fn out_icons(&self) -> usize {
        match self.home {
            Home::Clipboard | Home::Set => 2,
            Home::Pin => 1,
        }
    }

    fn header_controls(&self) -> Vec<Control<EditorCommand>> {
        let icons = self.out_icons();
        let steps = self.plan.steps_pane(icons);
        let out = self.plan.out_pane(icons);
        let plain = Control::<EditorCommand>::plain;
        let main = Control::main(EditorCommand::Main, self.plan.main());
        let mut all = vec![
            or_off(
                self.editing.can_undo() || self.has_typed(),
                plain(EditorCommand::Undo, plan::in_pane(steps, 0)).tip(words::UNDO),
            ),
            or_off(
                self.editing.can_redo(),
                plain(EditorCommand::Redo, plan::in_pane(steps, 1)).tip(words::REDO),
            ),
            or_off(
                matches!(self.editing.picked(), Picked::Mark(_)) && !self.is_writing(),
                plain(EditorCommand::Delete, plan::in_pane(steps, 2)).tip(words::DELETE),
            ),
            plain(EditorCommand::Read, plan::in_pane(out, 0)).tip(words::READ),
        ];
        if icons > 1 {
            all.push(plain(EditorCommand::Pin, plan::in_pane(out, 1)).tip(words::PIN));
        }
        all.extend([
            plain(EditorCommand::Save, self.plan.save(icons)).tip(words::SAVE_TIP),
            main.tip(match self.home {
                Home::Clipboard => words::COPY_ENTER_TIP,
                Home::Set => words::DONE_SET,
                Home::Pin => words::DONE_PIN,
            }),
        ]);
        let window = self.plan.window_pane();
        let fill = plain(EditorCommand::FillScreen, plan::in_pane(window, 1));
        all.extend([
            plain(EditorCommand::Minimise, plan::in_pane(window, 0)).tip(words::MINIMISE),
            if self.can_fill() {
                fill.tip(self.fill_words())
            } else {
                or_off(false, fill).tip(words::FILLS_ALREADY)
            },
            plain(EditorCommand::Close, plan::in_pane(window, 2)).tip(words::CLOSE),
        ]);
        all
    }

    /// What the middle one of the window's own buttons does now.
    fn fill_words(&self) -> &'static str {
        if self.fills_screen() {
            words::USUAL_SIZE
        } else {
            words::FILL_SCREEN
        }
    }

    /// The main button says what it does with the picture, or that the picture was copied.
    fn spoken_main(&self, done: Option<Done>) -> Spoken {
        let (is_copied, to_clipboard) = (done == Some(Done::Copied), self.home == Home::Clipboard);
        let said = match (is_copied, to_clipboard) {
            (true, _) => Spoken::new(words::COPIED),
            (false, true) => Spoken::new(words::COPY_TIP).hint(words::COPY_ENTER),
            (false, false) => Spoken::new(words::DONE),
        };
        match self.home {
            Home::Clipboard if is_copied => said.key(keys::COPY),
            Home::Clipboard => said,
            Home::Set => said.hint(words::DONE_SET),
            Home::Pin => said.hint(words::DONE_PIN),
        }
    }

    /// The question before closing, and what its two buttons say.
    fn question(&self) -> [&'static str; 3] {
        let [question, lose, keep] = match self.home {
            Home::Clipboard => words::ASK_COPY,
            Home::Set => words::ASK_SET,
            Home::Pin => words::ASK_PIN,
        };
        let question = if self.ends_app {
            words::ASK_ENDS
        } else {
            question
        };
        [question, lose, keep]
    }

    /// How large the finished picture is, in words.
    fn size_words(&self) -> String {
        let size = self.size_shown();
        words::size(size.w, size.h)
    }

    /// Where the size goes. In a narrow window the question needs the room.
    fn size_place(&self) -> Option<DipRect> {
        let place = self.plan.measure(self.tray())?;
        let is_free = !self.is_asking || place.x >= self.plan.question().right();
        is_free.then_some(place)
    }

    fn browse_words(&self) -> &'static str {
        let [first, more] = words::BROWSE;
        if self.has_pictures() { more } else { first }
    }

    /// The font for the next words.
    fn font_name(&self) -> &str {
        let font = self.choices().letters.font.as_ref();
        font.map_or(OWN_FONT, FontName::as_str)
    }

    /// The buttons for less and for more of something, each with whether there is any.
    fn stepper(
        &self,
        less: (EditorCommand, bool),
        more: (EditorCommand, bool),
        tips: [&'static str; 2],
    ) -> [Control<EditorCommand>; 2] {
        let [left, _, right] = self.plan.stepper(self.tray());
        [(less, left, tips[0]), (more, right, tips[1])].map(|((command, is_on), place, tip)| {
            or_off(is_on, Control::plain(command, place).tip(tip))
        })
    }

    /// What is between those buttons.
    fn stepper_number(&self, tray: Tray) -> Option<String> {
        match tray {
            Tray::Font => Some(self.choices().letters.size.number().to_string()),
            Tray::Badges => Some(self.editing.first_number().to_string()),
            _ => None,
        }
    }

    fn paint_stepper(&self, tray: Tray, p: &Painter, theme: &Theme) {
        let Some(number) = self.stepper_number(tray) else {
            return;
        };
        let [_, place, _] = self.plan.stepper(tray);
        p.text(&number, place, Type::medium(16.0), Align::Centre, theme.ink);
        if tray == Tray::Badges {
            let place = self.plan.stepper_words(tray);
            p.text(
                words::COUNT_FROM,
                place,
                Type::regular(14.0),
                Align::Right,
                theme.muted,
            );
        }
    }

    /// Whether this button switches something that is on.
    fn is_switched_on(&self, command: EditorCommand) -> bool {
        match command {
            EditorCommand::Backdrop => self.document().background().is_some(),
            EditorCommand::Filled => self.choices().is_filled,
            _ => false,
        }
    }

    fn paint_warning(&self, p: &Painter, theme: &Theme) {
        let Some((words, _)) = &self.warning else {
            return;
        };
        let style = Type::regular(16.0);
        let place = self.plan.warning(p.measure(words, style));
        paint_popup(p, place, theme);
        let icon = DipRect::new(place.x + 14.0, place.y, ICON, place.h);
        p.icon(
            icons::WARNING,
            icons::VIEW,
            centred(icon, ICON),
            icons::STROKE,
            theme.snap_text,
        );
        let w = place.w - plan::WARNING_PAD - 12.0;
        let row = DipRect::new(place.x + plan::WARNING_PAD, place.y, w, place.h);
        p.text(
            &p.fitted(words, style, w),
            row,
            style,
            Align::Left,
            theme.ink,
        );
    }

    /// The name of the font, and a sign that a list opens.
    fn paint_font_button(&self, r: DipRect, p: &Painter, theme: &Theme) {
        let style = Type::regular(16.0);
        let w = r.w - OPENS - 3.0 * 10.0;
        let name = p.fitted(self.font_name(), style, w);
        let place = DipRect::new(r.x + 10.0, r.y, w, r.h);
        p.text(&name, place, style, Align::Left, theme.ink);
        paint_opens(r, p, theme);
    }

    /// How large the picture is now, or will be after the crop that people are drawing.
    fn size_shown(&self) -> domain::geometry::PxSize {
        let document = self.document();
        let pad = 2 * document.padding();
        let kept = match self.editing.cropping() {
            Some(kept) => kept.pixels().size(),
            None => document.crop().size(),
        };
        domain::geometry::PxSize::new(kept.w + pad, kept.h + pad)
    }

    // The picture

    /// The picture as it is shown, on its backdrop but without marks. Only the rows of the sheet that are
    /// in `part`, which is as wide as the sheet.
    pub(super) fn sheet(&self, part: PxRect) -> Result<Picture, PortError> {
        let (document, fit) = (self.document(), self.fit());
        let (picture, crop, image) = (document.picture(), document.crop(), fit.image());
        let shown = if fit.zoom() > 1.0 {
            let kept = scaled_rows(picture, crop, crop.size(), 0..crop.h)?;
            magnified(&kept, fit.zoom() as i32)?
        } else {
            let rows = part.y - image.y..part.bottom() - image.y;
            scaled_rows(picture, crop, image.size(), rows)?
        };
        let Some(swatch) = document.background() else {
            return Ok(shown);
        };
        let mut pixels = vec![swatch.argb(); part.size().area().unwrap_or(0)];
        let at = PxPoint::new(image.x - part.x, (image.y - part.y).max(0));
        Surface {
            pixels: &mut pixels,
            size: part.size(),
        }
        .lay_round(
            shown.argb(),
            shown.size(),
            at,
            PxRect::new(0, 0, part.w, part.h),
            self.corner(),
        );
        Ok(Picture::new(part.size(), pixels)?)
    }

    /// The corners of the picture on a backdrop, in pixels of the window.
    pub(super) fn corner(&self) -> f32 {
        BACKGROUND_CORNER * self.document().density() * self.fit().zoom()
    }

    fn lay_sheet(&self, stage: &mut Stage) {
        let fit = self.fit();
        let room = self.plan.canvas();
        let edge = stage.theme().panel.edge;
        let line = self.scale.rect_dip(fit.seen()).inset(-0.5);
        let _ = stage.paint(|p| p.outline(line, 0.0, 1.0, edge));
        // While it settles or is long, `set_out` draws it.
        if self.pop.is_none()
            && !fit.is_long()
            && let Ok(sheet) = self.sheet(fit.sheet())
        {
            stage.picture(&sheet, fit.sheet().origin(), room);
        }
    }

    /// What people see of a long picture. Nothing else of it is ever scaled or copied.
    fn lay_seen_rows(&self, stage: &mut Stage) {
        let (fit, part) = (self.fit(), self.seen_rows());
        if fit.is_long()
            && let Ok(rows) = self.sheet(part)
        {
            let seen = self.scale.rect_dip(fit.seen());
            stage.picture(&rows, part.origin(), seen);
        }
    }

    /// The rows that have to be drawn so that people see the right ones. Corners are round where the
    /// picture begins and ends, not where it goes out of sight, so those have to lie outside.
    pub(super) fn seen_rows(&self) -> PxRect {
        let fit = self.fit();
        let beyond = match self.document().background() {
            Some(_) => self.corner().ceil() as i32,
            None => 0,
        };
        let part = fit.seen().grow(beyond).intersect(fit.sheet());
        part.unwrap_or(fit.seen())
    }

    fn lay_settling_sheet(&self, stage: &mut Stage) {
        let Some(pop) = &self.pop else {
            return;
        };
        let place = self.fit().sheet();
        let mut kept = pop.sheet.borrow_mut();
        if kept.is_none() {
            *kept = self.sheet(place).ok();
        }
        let grown = place.scaled_about(place.middle(), self.grown);
        if let Some(sheet) = &*kept
            && let Ok(sheet) = scaled(sheet, grown.size())
        {
            stage.picture(&sheet, grown.origin(), self.plan.canvas());
        }
    }

    /// Keeps `draw` off what is above and below a long picture, but for a rim as wide as `beyond`.
    fn in_lane(&self, p: &Painter, beyond: f32, draw: impl FnOnce()) {
        p.clipped(self.lane().inset(-beyond), draw);
    }

    /// Everything on the picture that changes while people work.
    fn paint_work(&self, p: &Painter, theme: &Theme) {
        self.paint_marks(p);
        if self.fresh < 1.0 {
            let seen = self.scale.rect_dip(self.fit().seen());
            p.fill(seen, 0.0, theme.mat.alpha(1.0 - self.fresh));
        }
        match self.editing.cropping() {
            Some(kept) => self.paint_crop(kept, p),
            None => self.paint_grips(p),
        }
    }

    fn paint_marks(&self, p: &Painter) {
        let (document, fit) = (self.document(), self.fit());
        if document.marks().is_empty() {
            return;
        }
        let image = self.scale.rect_dip(fit.image());
        let middle = self.scale.rect_dip(fit.sheet()).centre();
        let zoom = fit.zoom() / self.scale.factor();
        let but = self.writing.as_ref().and_then(|w| w.spot.mark);
        self.in_lane(p, 0.0, || {
            p.turned(middle, self.grown, 0.0, || {
                sheet::within(p, document, image, zoom, || {
                    let zero = self.on_window(PicPoint::new(0.0, 0.0));
                    p.placed(zero, zoom, || sheet::draw_marks(p, document, but));
                });
            });
        });
    }

    /// Where a spot of the picture is on the window.
    fn on_window(&self, p: PicPoint) -> DipPoint {
        let at = self.fit().to_screen(p);
        DipPoint {
            x: at.x / self.scale.factor(),
            y: at.y / self.scale.factor(),
        }
    }

    pub(super) fn box_on_window(&self, r: PicRect) -> DipRect {
        let a = self.on_window(PicPoint::new(r.left, r.top));
        let b = self.on_window(PicPoint::new(r.right, r.bottom));
        DipRect::new(a.x, a.y, b.x - a.x, b.y - a.y)
    }

    /// What goes gets dark, as when people capture.
    fn paint_crop(&self, kept: PicRect, p: &Painter) {
        let all = self.scale.rect_dip(self.fit().sheet());
        // On whole pixels, or a thin light line stays between the dark parts.
        let kept = self
            .scale
            .rect_dip(self.scale.rect_px(self.box_on_window(kept)));
        let dark = Colour::rgb(0).alpha(DIM);
        let gone = [
            DipRect::new(all.x, all.y, all.w, kept.y - all.y),
            DipRect::new(all.x, kept.bottom(), all.w, all.bottom() - kept.bottom()),
            DipRect::new(all.x, kept.y, kept.x - all.x, kept.h),
            DipRect::new(kept.right(), kept.y, all.right() - kept.right(), kept.h),
        ];
        self.in_lane(p, 0.0, || {
            gone.iter().for_each(|r| p.fill(*r, 0.0, dark));
        });
        self.in_lane(p, CROP_LINE, || p.dashes(kept, CROP_LINE, CROP_DASH, SNAP));
    }

    /// Shows what can be taken hold of on a mark.
    fn paint_grips(&self, p: &Painter) {
        let document = self.document();
        let Some(id) = self.held_mark() else {
            return;
        };
        let grips = document.handles(id);
        if grips.is_empty()
            && let Some(mark) = document.mark(id)
        {
            let density = document.density();
            let around = match &mark.shape {
                Shape::Text {
                    at, text, letters, ..
                } => sheet::words_place(p, *at, text, letters, density),
                other => other.outer_bounds(density),
            };
            let around = self.box_on_window(around).inset(-4.0);
            self.in_lane(p, GRIP, || {
                p.outline(around, corner::SMALL, 3.0, WHITE);
                p.outline(around, corner::SMALL, 1.5, SNAP);
            });
        }
        // What is out of sight cannot be taken hold of.
        let lane = self.lane().inset(-1.0);
        let grips = grips.iter().map(|(_, at)| self.on_window(*at));
        for at in grips.filter(|at| lane.contains(*at)) {
            let half = GRIP / 2.0;
            let r = DipRect::new(at.x - half, at.y - half, GRIP, GRIP);
            p.fill(r.inset(-2.0), 4.0, SNAP);
            p.fill(r, 2.0, WHITE);
        }
    }

    // Words

    fn paint_name(&self, p: &Painter, theme: &Theme) {
        icons::mark(p, self.plan.mark());
        if let Some(r) = self.plan.name() {
            let style = Type::medium(20.0);
            p.text(strings::APP, r, style, Align::Left, theme.ink);
        }
    }

    /// The name of the tool in the hand and what to do with it.
    pub(super) fn hint(&self) -> [&'static str; 2] {
        let tool = EditorCommand::Tool(self.editing.tool());
        let wanted = match self.editing.picked() {
            Picked::Backdrop => EditorCommand::Backdrop,
            Picked::Nothing | Picked::Mark(_) => tool,
        };
        let known = TOOL_BUTTONS.iter().find(|(command, ..)| *command == wanted);
        let [name, first, again] = known.map_or([""; 3], |(_, words, _)| *words);
        let said = match self.editing.picked() {
            _ if self.is_writing() => words::WRITING,
            Picked::Mark(_) => self.picked_hint(),
            Picked::Nothing if self.fit().is_long() && !self.travel.is_known() => words::SCROLL_TIP,
            Picked::Nothing if self.has_used_tool() => again,
            Picked::Nothing if self.points() => words::STEP_TIP,
            Picked::Nothing | Picked::Backdrop => first,
        };
        [name, said]
    }

    /// What to do with the mark that is picked.
    fn picked_hint(&self) -> &'static str {
        match self.editing.tool() {
            Tool::Text => words::PICKED_TEXT,
            Tool::Step if self.points() => words::PICKED_TIP,
            Tool::Step => words::PICKED,
            Tool::Arrow if self.bends() => words::PICKED_BEND,
            Tool::Arrow => words::PICKED_ARROW,
            _ => words::PICKED_BOX,
        }
    }

    /// Whether the tool in the hand has left something on the picture.
    fn has_used_tool(&self) -> bool {
        let document = self.document();
        let is_cropped = document.crop().size() != document.picture().size();
        self.editing.has_own_marks() || (self.editing.tool() == Tool::Crop && is_cropped)
    }

    fn lines_tip(&self) -> &'static str {
        match self.offer() {
            Offer::Arrows => words::ARROW_LINES_TIP,
            Offer::Widths | Offer::Styles => words::LINES_TIP,
        }
    }

    /// Whether arrows that have a point to bend them by are in the hand.
    fn bends(&self) -> bool {
        self.editing.tool() == Tool::Arrow && self.choices().bend != Bend::Straight
    }

    /// Whether step numbers with a tip are in the hand.
    fn points(&self) -> bool {
        self.editing.tool() == Tool::Step && self.choices().badge.points()
    }

    fn paint_hint(&self, p: &Painter, theme: &Theme) {
        let [first, second] = self.plan.hint(self.tray());
        let [name, hint] = self.hint();
        if self.is_asking {
            return;
        }
        let (loud, quiet) = (Type::medium(15.0), Type::regular(15.0));
        // Half a sentence helps nobody, so in a narrow window the name has to do.
        let has_room = p.measure(hint, quiet) <= second.w;
        let row = if has_room { first } else { second };
        if p.measure(name, loud) > row.w {
            return;
        }
        p.text(name, row, loud, Align::Left, theme.ink);
        if has_room {
            p.text(hint, second, quiet, Align::Left, theme.muted);
        }
    }

    fn paint_swatch(&self, r: DipRect, swatch: Swatch, p: &Painter, theme: &Theme) {
        p.fill(r, corner::BUTTON, sheet::colour(swatch));
        // Without a line, white and black would be lost on glass of their own colour.
        let edge = r.inset(0.5);
        p.outline(edge, corner::BUTTON - 0.5, 1.0, theme.muted.alpha(0.5));
        if self.editing.colour() == swatch {
            let ring = r.inset(-3.25);
            p.outline(ring, corner::BUTTON + 3.25, 2.5, theme.ink);
        }
    }

    fn paint_field(&self, p: &Painter) {
        let Some(writing) = &self.writing else {
            return;
        };
        let colour = self.editing.colour();
        // The words have the colour they will have, so the ground has to let them be read.
        let ground = match colour {
            Swatch::White | Swatch::Yellow => DARK_INK,
            _ => WHITE,
        };
        let look = Look {
            ground,
            ink: sheet::colour(colour),
        };
        let field = &writing.field;
        let baseline = writing.place.y + writing.above;
        self.in_lane(p, 0.0, || field.paint(p, writing.place, baseline, &look));
    }
}

/// A sign at the right end of a button that it opens something.
fn paint_opens(r: DipRect, p: &Painter, theme: &Theme) {
    let arrow = DipRect::new(r.right() - 10.0 - OPENS, r.y, OPENS, r.h);
    let arrow = centred(arrow, OPENS);
    p.icon(icons::DOWN, icons::VIEW, arrow, 2.6, theme.muted);
}

/// The same button, which can be pressed only if `is_on`.
fn or_off(is_on: bool, c: Control<EditorCommand>) -> Control<EditorCommand> {
    Control {
        kind: if is_on { c.kind } else { Kind::Off },
        ..c
    }
}

fn style_name(style: LineStyle) -> &'static str {
    let at = LineStyle::ALL.iter().position(|s| *s == style);
    let name = at.and_then(|i| words::STYLES.get(i));
    name.copied().unwrap_or_default()
}

fn bend_name(bend: Bend) -> &'static str {
    let at = Bend::ALL.iter().position(|b| *b == bend);
    let name = at.and_then(|i| words::BENDS.get(i));
    name.copied().unwrap_or_default()
}

fn head_name(head: Head) -> &'static str {
    let at = Head::ALL.iter().position(|h| *h == head);
    let name = at.and_then(|i| words::HEADS.get(i));
    name.copied().unwrap_or_default()
}

fn icon_name(icon: Icon) -> &'static str {
    let at = Icon::all().position(|i| i == icon);
    let name = at.and_then(|i| words::ICONS.get(i));
    name.copied().unwrap_or_default()
}

/// The badge as it will be, only smaller, around the first number.
fn paint_badge_button(r: DipRect, badge: Badge, is_on: bool, p: &Painter, theme: &Theme) {
    const UNIT: f32 = 0.58;
    let (body, ground) = if is_on {
        (WHITE, SNAP)
    } else {
        (theme.ink, theme.surface)
    };
    let colours = step_badge::Colours {
        body,
        middle: ground,
        on_body: ground,
    };
    // With its tip it is higher, and all of it goes into the middle.
    let up = if badge.points() {
        (BADGE_TIP - BADGE_RADIUS) / 2.0 * UNIT
    } else {
        0.0
    };
    let at = DipPoint {
        x: r.centre().x,
        y: r.centre().y - up,
    };
    step_badge::paint(p, badge, (at, DOWN), UNIT, &colours, "1");
}

/// The window's ground: paper with a grid, as in the capture's other places, but with finer lines.
fn paper(p: &Painter, all: DipRect, theme: &Theme) {
    p.fill(all, corner::WINDOW, theme.mat);
    p.inside(all, corner::WINDOW, || {
        for is_strong in [false, true] {
            let colour = if is_strong {
                theme.grid
            } else {
                theme.fine_grid
            };
            let lines = |length: f32| {
                (0..(length / GRID).ceil() as usize)
                    .filter(move |i| i.is_multiple_of(GRID_STRONG) == is_strong)
                    .map(|i| i as f32 * GRID)
            };
            for x in lines(all.w) {
                p.fill(DipRect::new(x, 0.0, 1.0, all.h), 0.0, colour);
            }
            for y in lines(all.h) {
                p.fill(DipRect::new(0.0, y, all.w, 1.0), 0.0, colour);
            }
        }
    });
    let edge = all.inset(0.5);
    p.outline(edge, corner::WINDOW - 0.5, 1.0, theme.sheet_edge);
}

/// The ground of what opens above the bar. The picture's marks are drawn after the glass, so this one
/// is solid.
pub(super) fn paint_popup(p: &Painter, r: DipRect, theme: &Theme) {
    const SHADOW_REACH: u8 = 10;
    for out in 1..=SHADOW_REACH {
        let out = f32::from(out);
        let r = r.inset(-out);
        let r = DipRect::new(r.x, r.y + 3.0, r.w, r.h);
        p.fill(r, corner::WINDOW + out, SHADOW.alpha(0.016));
    }
    p.fill(r, corner::WINDOW, theme.surface);
    let edge = r.inset(0.5);
    p.outline(edge, corner::WINDOW - 0.5, 1.0, theme.line);
}

/// An icon with its words, together in the middle of `r`.
fn labelled(p: &Painter, r: DipRect, icon: &str, label: &str, style: Type, ink: Colour) {
    const BETWEEN: f32 = 8.0;
    let w = ICON + BETWEEN + p.measure(label, style);
    let x = r.centre().x - w / 2.0;
    let square = DipRect::new(x, r.centre().y - ICON / 2.0, ICON, ICON);
    p.icon(icon, icons::VIEW, square, icons::STROKE, ink);
    let text = DipRect::new(square.right() + BETWEEN, r.y, w, r.h);
    p.text(label, text, style, Align::Left, ink);
}
