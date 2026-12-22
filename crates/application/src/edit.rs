//! Editing one picture: which tool is in the hand, and what a press, a drag and a colour do with it.
//!
//! There is no tool for moving things. Each tool takes hold of what it made itself: with the arrow
//! in the hand an arrow can be moved or bent, and everything else is ground to draw on. So an arrow can
//! start right on a step number. A click that draws nothing goes to whatever is there, and takes up the
//! tool that made it. What was just drawn is the mark that colours and sizes go to.

use domain::{
    document::{
        Badge, Bend, Choices, Document, DocumentError, Figure, Handle, Head, History, Icon,
        Lettering, LineStyle, LineWidth, Mark, MarkId, PicPoint, PicRect, Shape, StrokeBuilder,
        Swatch, Text,
    },
    picture::Picture,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Highlighter,
    Arrow,
    /// Boxes, circles, stars and so on.
    Figure,
    Text,
    Step,
    Icon,
    /// Holds the pictures that were put on this one. New ones come from files.
    Picture,
    Cover,
    Crop,
}

/// What colours, sizes and the Delete key go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Nothing that is there already: a colour is for what comes next.
    Nothing,
    Mark(MarkId),
    Backdrop,
}

/// What a press at some spot would do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    /// Nothing is in the way.
    Ground,
    Mark(MarkId),
    /// A grip of this mark.
    Grip(MarkId, Handle),
}

/// A place where people want to type.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// Where the first line stands.
    pub at: PicPoint,
    /// The text that is there already, if any.
    pub mark: Option<MarkId>,
}

/// What came of letting go.
#[derive(Clone, Debug, PartialEq)]
pub enum Released {
    Nothing,
    Cropped,
    Write(Spot),
}

/// What the hand is doing between a press and letting go. Every change is made to the document as it
/// was at the press, so small moves never add up to something else.
enum Grip {
    Drawing {
        before: Document,
        /// Where the press was, and how far off it may have been.
        from: PicPoint,
        reach: f32,
        /// Before that, it may still become a click.
        is_drag: bool,
        /// What the pen has drawn. Every other tool only needs `from` and where the pointer is now, so it
        /// collects nothing.
        points: Option<StrokeBuilder>,
    },
    Holding {
        before: Document,
        mark: MarkId,
        /// None moves all of it.
        handle: Option<Handle>,
        from: PicPoint,
        /// Moves that are shorter than this are a hand that shakes during a click.
        slack: f32,
        moved: bool,
    },
    Cropping {
        from: PicPoint,
        to: PicPoint,
    },
}

/// Within this part of the pointer's reach, a held mark stays where it is and nothing is drawn.
const SLACK: f32 = 0.4;
/// The grips of a mark that people chose by hand can be taken hold of from this much further off.
const WIDER: f32 = 1.5;

/// What people change step by step until it is right. All that they try is one step for undo.
#[derive(Clone, Copy, PartialEq)]
enum Trial {
    Width(MarkId),
    Size(MarkId),
    FirstNumber,
    Place(MarkId),
}

pub struct Editing {
    history: History,
    tool: Tool,
    choices: Choices,
    picked: Picked,
    /// People have just drawn what is picked, and did not touch it since.
    is_fresh: bool,
    grip: Option<Grip>,
    /// What people are trying out, and the picture with the last of it.
    tried: Option<(Trial, u64)>,
    /// What the first step number will say, as long as there is none.
    first_number: u32,
}

impl Editing {
    /// `density` is how many picture pixels a design unit takes: `1.5` on a screen at 150%.
    pub fn new(picture: Picture, density: f32) -> Self {
        Self {
            history: History::new(Document::new(picture).at_density(density)),
            tool: Tool::Pen,
            choices: Choices::default(),
            picked: Picked::Nothing,
            is_fresh: false,
            grip: None,
            tried: None,
            first_number: 1,
        }
    }

    /// Begins with what people had in the hand and what they chose on the picture before.
    pub fn with_choices(self, tool: Tool, choices: Choices) -> Self {
        // These two do something to this one picture, and are no way to begin with the next.
        let tool = match tool {
            Tool::Crop | Tool::Picture => Tool::Pen,
            _ => tool,
        };
        Self {
            tool,
            choices,
            ..self
        }
    }

    /// The picture as it is now, with what is being drawn.
    pub fn document(&self) -> &Document {
        self.history.current()
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// What the tool in the hand draws with, or the backdrop while colours go to that.
    pub fn colour(&self) -> Swatch {
        if self.is_highlighting() {
            self.choices.highlight
        } else {
            self.choices.colour
        }
    }

    fn remember_colour(&mut self, colour: Swatch) {
        if self.is_highlighting() {
            self.choices.highlight = colour;
        } else {
            self.choices.colour = colour;
        }
    }

    fn is_highlighting(&self) -> bool {
        self.tool == Tool::Highlighter && self.picked != Picked::Backdrop
    }

    pub fn choices(&self) -> &Choices {
        &self.choices
    }

    /// Whether there is anything that the tool in the hand made.
    pub fn has_own_marks(&self) -> bool {
        let mut marks = self.document().marks().iter();
        marks.any(|mark| maker(&mark.shape) == self.tool)
    }

    pub fn picked(&self) -> Picked {
        self.picked
    }

    /// The mark that people are drawing or moving, once it looks different from before.
    pub fn in_hand(&self) -> Option<&Mark> {
        let document = self.document();
        match self.grip.as_ref()? {
            Grip::Drawing { before, .. } => {
                let drawn = document.marks().get(before.marks().len());
                drawn.map(AsRef::as_ref)
            }
            Grip::Holding {
                mark, moved: true, ..
            } => document.mark(*mark),
            Grip::Holding { moved: false, .. } => None,
            Grip::Cropping { .. } => None,
        }
    }

    /// People are in the middle of a drag.
    pub fn is_dragging(&self) -> bool {
        self.grip.is_some()
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Something would be lost by closing now.
    pub fn is_dirty(&self) -> bool {
        self.history.is_dirty()
    }

    /// The picture was copied, saved or put where it belongs, as it was when it had this `revision`.
    pub fn mark_safe_as(&mut self, revision: u64) {
        self.history.mark_saved_as(revision);
    }

    /// What was safe as `revision` is gone again.
    pub fn mark_lost(&mut self, revision: u64) {
        self.history.forget_saved(revision);
    }

    /// A number that only this very state of the picture has.
    pub fn revision(&self) -> u64 {
        self.history.revision()
    }

    // Tools and colours

    pub fn take(&mut self, tool: Tool) {
        self.let_go();
        self.tool = tool;
        self.picked = Picked::Nothing;
    }

    /// Puts a backdrop behind the picture or takes it away. Colours go to it until something else is
    /// touched.
    pub fn toggle_backdrop(&mut self) -> Result<(), DocumentError> {
        self.let_go();
        let now = self.document();
        let next = now.background().is_none().then_some(self.choices.colour);
        let document = now.with_background(next)?;
        self.history.commit(document);
        self.picked = match next {
            Some(_) => Picked::Backdrop,
            None => Picked::Nothing,
        };
        Ok(())
    }

    /// The colour for what comes next, and for what was touched last.
    pub fn choose(&mut self, colour: Swatch) {
        self.let_go();
        self.remember_colour(colour);
        let now = self.document();
        let next = match self.picked {
            Picked::Nothing => return,
            Picked::Mark(id) if now.mark(id).and_then(|m| m.shape.colour()) == Some(colour) => {
                return;
            }
            Picked::Backdrop if now.background() == Some(colour) => return,
            Picked::Mark(id) => now.with_colour(id, colour),
            Picked::Backdrop => now.with_background(Some(colour)),
        };
        // A cover has no colour to change.
        if let Ok(next) = next {
            self.history.commit(next);
        }
    }

    /// What the picture looks like with these letters in the text that was touched last. Nothing if that
    /// was no text, or if it has them already. Other letters need other room: `seat` answers where words
    /// that stand at a spot have to go, and how their lines break there.
    pub fn in_letters(
        &self,
        letters: &Lettering,
        seat: impl FnOnce(&Document, PicPoint, &str) -> (PicPoint, String),
    ) -> Option<Document> {
        let Picked::Mark(id) = self.picked else {
            return None;
        };
        let now = self.document();
        let Shape::Text {
            at, letters: old, ..
        } = &now.mark(id)?.shape
        else {
            return None;
        };
        if old == letters {
            return None;
        }
        let next = now.with_letters(id, letters.clone()).ok()?;
        // Larger and then smaller again ends where it began.
        let before = self.history.before_last();
        let before = before.filter(|_| self.is_trying(Trial::Size(id)));
        let at = before.and_then(|b| place_of(b, id)).unwrap_or(*at);
        // The lines break anew.
        let (at, words) = seat(&next, at, &self.words(id)?.replace('\n', ""));
        reworded(&next, id, at, &words).ok()
    }

    /// The letters for what comes next, and for the text that was touched last. `next` is what
    /// `in_letters` made of the picture. People try many sizes until one is right.
    pub fn choose_letters(&mut self, letters: Lettering, next: Option<Document>) {
        self.let_go();
        let is_size = self.choices.letters.font == letters.font;
        self.choices.letters = letters;
        match (next, self.picked) {
            (Some(next), Picked::Mark(id)) if is_size => self.try_out(Trial::Size(id), next),
            (Some(next), _) => self.history.commit(next),
            (None, _) => {}
        }
    }

    /// What the first step number says, or will say.
    pub fn first_number(&self) -> u32 {
        let now = self.document();
        if now.has_steps() {
            now.first_number()
        } else {
            self.first_number
        }
    }

    /// Step numbers on this picture begin at this one, for a picture that is not the first of several.
    pub fn choose_first_number(&mut self, number: u32) {
        self.let_go();
        let next = self.document().counted_from(number);
        self.first_number = next.first_number();
        if next.has_steps() {
            self.try_out(Trial::FirstNumber, next);
        }
    }

    /// One more try takes the place of the one before it.
    fn try_out(&mut self, trial: Trial, next: Document) {
        let is_step = if self.is_trying(trial) {
            self.history.amend(next)
        } else {
            let before = self.revision();
            self.history.commit(next);
            self.revision() != before
        };
        // Without a step of its own, the next try must not take the place of what was there before.
        self.tried = is_step.then(|| (trial, self.revision()));
    }

    fn is_trying(&self, trial: Trial) -> bool {
        self.tried == Some((trial, self.revision()))
    }

    /// The badge for the next step number, and for the one that was touched last.
    pub fn choose_badge(&mut self, badge: Badge) {
        self.choices.badge = badge;
        self.change_picked(|now, id| now.with_badge(id, badge));
    }

    /// The figure that is drawn next, and for the one that was touched last. One that was just drawn stays
    /// what it is: people choose another because they want that one too.
    pub fn choose_figure(&mut self, figure: Figure, is_filled: bool) {
        let is_next = self.is_fresh && figure != self.choices.figure;
        (self.choices.figure, self.choices.is_filled) = (figure, is_filled);
        if !is_next {
            self.change_picked(|now, id| now.with_figure(id, figure, is_filled));
        }
    }

    /// How thick the line of what is drawn next is, and of what was touched last. People try many of them
    /// until one is right.
    pub fn choose_width(&mut self, width: LineWidth) {
        self.choices.line.width = width;
        let Picked::Mark(id) = self.picked else {
            return;
        };
        self.let_go();
        if let Ok(next) = self.document().with_width(id, width) {
            self.try_out(Trial::Width(id), next);
        }
    }

    /// The style of the line of what is drawn next, and of what was touched last.
    pub fn choose_style(&mut self, style: LineStyle) {
        self.choices.line.style = style;
        self.change_picked(|now, id| now.with_style(id, style));
    }

    /// The head of the arrow that is drawn next, and of the one that was touched last.
    pub fn choose_head(&mut self, head: Head) {
        self.choices.head = head;
        self.change_picked(|now, id| now.with_head(id, head));
    }

    /// The way that the next arrow takes, and the one that was touched last.
    pub fn choose_bend(&mut self, bend: Bend) {
        self.choices.bend = bend;
        self.change_picked(|now, id| now.with_bend(id, bend));
    }

    /// The icon that is placed next, and for the one that was touched last, but not for one that was just
    /// placed.
    pub fn choose_icon(&mut self, icon: Icon) {
        self.choices.icon = Some(icon);
        if !self.is_fresh {
            self.change_picked(|now, id| now.with_icon(id, icon));
        }
    }

    /// Puts a picture in the middle of what people see, ready to be moved. Fails when there is no room for
    /// more marks or for more pictures.
    pub fn place(&mut self, picture: Picture, seen: PicRect) -> Result<(), DocumentError> {
        self.let_go();
        let now = self.document();
        let (next, mark) = now.with_mark(now.picture_in_the_middle(seen, picture.weakened()?))?;
        self.history.commit(next);
        self.tool = Tool::Picture;
        self.picked = Picked::Mark(mark);
        Ok(())
    }

    /// Covers all of these places in one step. If there is no room for that many marks it covers
    /// nothing, because people would take the picture for done.
    pub fn cover_all(&mut self, places: &[PicRect]) -> Result<(), DocumentError> {
        self.let_go();
        let mut next = self.document().clone();
        for rect in places {
            next = match next.with_mark(Shape::Cover { rect: *rect }) {
                Ok((next, _)) => next,
                // Nothing can be read in a place that small. The others still count.
                Err(DocumentError::TooSmall) => continue,
                Err(error) => return Err(error),
            };
        }
        if next.marks().len() != self.document().marks().len() {
            self.history.commit(next);
            self.picked = Picked::Nothing;
        }
        Ok(())
    }

    /// Does nothing to marks that cannot be changed like this.
    fn change_picked(
        &mut self,
        change: impl FnOnce(&Document, MarkId) -> Result<Document, DocumentError>,
    ) {
        self.let_go();
        let Picked::Mark(id) = self.picked else {
            return;
        };
        let now = self.document();
        if let Ok(next) = change(now, id)
            && next.mark(id) != now.mark(id)
        {
            self.history.commit(next);
        }
    }

    // The hand

    /// What is at a spot, as far as the tool in the hand can take hold of it. `reach` is how far off
    /// the pointer may be, in picture pixels.
    pub fn under(&self, at: PicPoint, reach: f32) -> Under {
        let document = self.document();
        if let Picked::Mark(id) = self.picked
            && let Some(handle) = document.handle_at(id, at, reach)
        {
            return Under::Grip(id, handle);
        }
        // What other tools made may lie on top, as an arrow does on the number it starts from.
        if let Some(id) = document.hit(at, reach, |mark| self.holds(mark)) {
            return match document.handle_at(id, at, reach) {
                Some(handle) => Under::Grip(id, handle),
                None => Under::Mark(id),
            };
        }
        // Next to what people chose by hand they more likely aim at its grips than at the ground.
        let chosen = match self.picked {
            Picked::Mark(id) if !self.is_fresh => Some(id),
            _ => None,
        };
        let grip = chosen.and_then(|id| Some((id, document.handle_at(id, at, WIDER * reach)?)));
        grip.map_or(Under::Ground, |(id, handle)| Under::Grip(id, handle))
    }

    /// Whether the tool in the hand made this mark. Going over a line again is how people draw, so the pen
    /// only holds one that they clicked on before.
    fn holds(&self, mark: &Mark) -> bool {
        self.tool == maker(&mark.shape)
            && (self.tool != Tool::Pen || self.picked == Picked::Mark(mark.id))
    }

    /// The button went down. Answers with a spot when people want to type there.
    pub fn press(&mut self, at: PicPoint, reach: f32) -> Option<Spot> {
        self.let_go();
        let (mark, handle) = match self.under(at, reach) {
            Under::Grip(id, handle) => (id, Some(handle)),
            Under::Mark(id) => (id, None),
            Under::Ground => return self.press_ground(at, reach),
        };
        self.pick(mark);
        self.history.begin_drag();
        self.grip = Some(Grip::Holding {
            before: self.document().clone(),
            mark,
            handle,
            from: at,
            slack: reach * SLACK,
            moved: false,
        });
        None
    }

    /// Colours and sizes go to this mark from now on, and what is drawn next looks like it.
    fn pick(&mut self, mark: MarkId) {
        (self.picked, self.is_fresh) = (Picked::Mark(mark), false);
        let shape = self.document().mark(mark).map(|m| m.shape.clone());
        let colour = shape.as_ref().and_then(Shape::colour);
        let line = shape.as_ref().and_then(Shape::line);
        match &shape {
            Some(Shape::Text { letters, .. }) => self.choices.letters = letters.clone(),
            Some(Shape::Step { badge, .. }) => self.choices.badge = *badge,
            Some(Shape::Icon { icon, .. }) => self.choices.icon = Some(*icon),
            Some(Shape::Figure {
                figure, is_filled, ..
            }) => (self.choices.figure, self.choices.is_filled) = (*figure, *is_filled),
            Some(Shape::Arrow { head, course, .. }) => {
                (self.choices.head, self.choices.bend) = (*head, course.bend());
            }
            _ => {}
        }
        if let Some(colour) = colour {
            self.remember_colour(colour);
        }
        if let Some(line) = line {
            self.choices.line = line;
        }
    }

    /// Esc: colours and sizes are only for what comes next again. Answers whether anything was picked.
    pub fn unpick(&mut self) -> bool {
        std::mem::replace(&mut self.picked, Picked::Nothing) != Picked::Nothing
    }

    /// Moves what was touched last by so many picture pixels, for the arrow keys. Answers whether there was
    /// anything to move.
    pub fn nudge(&mut self, dx: f32, dy: f32) -> bool {
        let Picked::Mark(id) = self.picked else {
            return false;
        };
        self.let_go();
        if let Ok(next) = self.document().with_moved(id, dx, dy) {
            self.try_out(Trial::Place(id), next);
        }
        true
    }

    /// The button went down and came up at the same spot, with a tool that only draws when it is dragged.
    /// Whatever is there gets picked, whoever made it.
    fn click(&mut self, at: PicPoint, reach: f32) {
        let Some(id) = self.document().hit(at, reach, |_| true) else {
            return;
        };
        if let Some(tool) = self.document().mark(id).map(|m| maker(&m.shape)) {
            self.tool = tool;
            self.pick(id);
        }
    }

    fn press_ground(&mut self, at: PicPoint, reach: f32) -> Option<Spot> {
        self.picked = Picked::Nothing;
        match self.tool {
            Tool::Text => return Some(Spot { at, mark: None }),
            Tool::Picture => self.click(at, reach),
            Tool::Step | Tool::Icon => {
                let before = if self.document().has_steps() {
                    self.document().clone()
                } else {
                    self.document().counted_from(self.first_number)
                };
                self.history.begin_drag();
                // It is there at once, and turns or grows if people go on to drag.
                let icon = self.choices.icon.unwrap_or_default();
                let colour = self.colour();
                let shape = match self.tool {
                    Tool::Step => before.step_at(at, colour, self.choices.badge),
                    _ => before.icon_at(at, colour, self.choices.line, icon),
                };
                self.accept(before.with_mark(shape).map(|(document, _)| document));
                self.grip = Some(Grip::Drawing {
                    before,
                    from: at,
                    reach,
                    is_drag: true,
                    points: None,
                });
            }
            Tool::Crop => self.grip = Some(Grip::Cropping { from: at, to: at }),
            Tool::Pen | Tool::Highlighter | Tool::Arrow | Tool::Figure | Tool::Cover => {
                self.history.begin_drag();
                let before = self.document().clone();
                let points = (self.tool == Tool::Pen).then(|| {
                    let mut points = before.stroke_builder();
                    points.push(at);
                    points
                });
                self.grip = Some(Grip::Drawing {
                    before,
                    from: at,
                    reach,
                    is_drag: false,
                    points,
                });
            }
        }
        None
    }

    /// The pointer moved with the button down. `constrain` is Shift: what points turns in steps
    /// of 45 degrees and boxes are square.
    pub fn drag(&mut self, at: PicPoint, constrain: bool) {
        let (tool, colour, line) = (self.tool, self.colour(), self.choices.line);
        let next = match &mut self.grip {
            None => return,
            Some(Grip::Cropping { to, .. }) => {
                *to = at;
                return;
            }
            Some(Grip::Holding {
                before,
                mark,
                handle,
                from,
                slack,
                moved,
            }) => {
                *moved |= at.distance(*from) > *slack;
                if !*moved {
                    return;
                }
                match handle {
                    Some(handle) => before.with_reshaped(*mark, *handle, at, constrain),
                    None => before.with_moved(*mark, at.x - from.x, at.y - from.y),
                }
            }
            Some(Grip::Drawing {
                before,
                from,
                reach,
                is_drag,
                points,
            }) => {
                if let Some(points) = points {
                    points.push(at);
                }
                *is_drag |= at.distance(*from) > *reach * SLACK;
                if !*is_drag {
                    return;
                }
                let shape = match points {
                    Some(points) => points.stroke().map(|stroke| Shape::Pen {
                        stroke,
                        colour,
                        line,
                    }),
                    None => drawn(
                        before,
                        tool,
                        (colour, &self.choices),
                        (*from, at),
                        constrain,
                    ),
                };
                shape
                    .ok_or(DocumentError::TooSmall)
                    .and_then(|shape| before.with_mark(shape))
                    .map(|(document, _)| document)
            }
        };
        match (next, &self.grip) {
            (Ok(next), _) => self.history.commit(next),
            // Dragged back to where it began: there is nothing to see yet.
            (Err(_), Some(Grip::Drawing { .. })) => {
                self.history.cancel_drag();
                self.history.begin_drag();
            }
            // As far as it goes.
            (Err(_), _) => {}
        }
    }

    /// The button came up.
    pub fn release(&mut self) -> Released {
        self.history.end_drag();
        match self.grip.take() {
            Some(Grip::Cropping { from, to }) => self.crop(from, to),
            Some(Grip::Holding {
                before,
                mark,
                moved: false,
                ..
            }) => match before.mark(mark).map(|m| &m.shape) {
                Some(Shape::Text { at, .. }) => Released::Write(Spot {
                    at: *at,
                    mark: Some(mark),
                }),
                _ => Released::Nothing,
            },
            Some(Grip::Drawing {
                before,
                from,
                reach,
                ..
            }) => {
                let drawn = self.document().marks().get(before.marks().len());
                match drawn.map(|mark| mark.id) {
                    // People draw many lines with the pen, one after the other, and do not think of each.
                    Some(_) if self.tool == Tool::Pen => {}
                    Some(id) => (self.picked, self.is_fresh) = (Picked::Mark(id), true),
                    None => self.click(from, reach),
                }
                Released::Nothing
            }
            _ => Released::Nothing,
        }
    }

    /// Esc, or another window took the mouse away: as if the press never happened. Answers whether
    /// there was anything to call off.
    pub fn call_off(&mut self) -> bool {
        self.history.cancel_drag();
        self.grip.take().is_some()
    }

    /// Something else begins while the button is still down.
    fn let_go(&mut self) {
        self.history.end_drag();
        self.grip = None;
    }

    /// What would be kept if people let go now.
    pub fn cropping(&self) -> Option<PicRect> {
        match &self.grip {
            Some(Grip::Cropping { from, to }) => Some(PicRect::between(*from, *to)),
            _ => None,
        }
    }

    fn crop(&mut self, from: PicPoint, to: PicPoint) -> Released {
        // Whole pixels, every one that the frame touches.
        let wanted = PicRect::between(from, to).pixels();
        match self.document().with_crop(Some(wanted)) {
            Ok(next) if next.crop() != self.document().crop() => {
                self.history.commit(next);
                Released::Cropped
            }
            // Too small to be meant.
            _ => Released::Nothing,
        }
    }

    // Text

    /// The words of a text mark, to go on typing.
    pub fn words(&self, id: MarkId) -> Option<&str> {
        match &self.document().mark(id)?.shape {
            Shape::Text { text, .. } => Some(text.as_str()),
            _ => None,
        }
    }

    /// People finished typing. Without words there is no text, and one that was there goes. Answers
    /// `false` when a picture full of marks has no place for the words, so that they are not lost.
    pub fn write(&mut self, spot: &Spot, words: &str) -> bool {
        let now = self.document();
        let next = match (spot.mark, Text::new(words)) {
            (Some(id), _) if self.words(id) == Some(words) && self.stands_at(id, spot.at) => {
                return true;
            }
            (Some(id), Some(_)) => reworded(now, id, spot.at, words),
            (Some(id), None) => now.without_mark(id),
            (None, Some(text)) => {
                let text = Shape::Text {
                    at: spot.at,
                    text,
                    colour: self.colour(),
                    letters: self.choices.letters.clone(),
                };
                return match now.with_mark(text) {
                    Ok((next, id)) => {
                        self.history.commit(next);
                        self.picked = Picked::Mark(id);
                        true
                    }
                    Err(_) => false,
                };
            }
            (None, None) => return true,
        };
        self.accept(next)
    }

    fn stands_at(&self, id: MarkId, at: PicPoint) -> bool {
        place_of(self.document(), id) == Some(at)
    }

    // Changes

    /// Answers whether there was room. The only way this fails is a picture that is full of marks.
    fn accept(&mut self, next: Result<Document, DocumentError>) -> bool {
        let Ok(next) = next else {
            return false;
        };
        self.history.commit(next);
        true
    }

    /// The Delete key. Answers whether something went.
    pub fn delete(&mut self) -> bool {
        self.let_go();
        let now = self.document();
        let next = match self.picked {
            Picked::Nothing => return false,
            Picked::Mark(id) => now.without_mark(id),
            Picked::Backdrop => now.with_background(None),
        };
        self.picked = Picked::Nothing;
        let Ok(next) = next else {
            return false;
        };
        self.history.commit(next);
        true
    }

    /// Answers whether anything changed.
    pub fn undo(&mut self) -> bool {
        self.step(History::undo)
    }

    pub fn redo(&mut self) -> bool {
        self.step(History::redo)
    }

    fn step(&mut self, to: fn(&mut History) -> bool) -> bool {
        self.let_go();
        let has_changed = to(&mut self.history);
        if self.document().has_steps() {
            self.first_number = self.document().first_number();
        }
        // What is still there stays picked, because people go on with it.
        match self.picked {
            Picked::Mark(id) if self.document().mark(id).is_some() => self.pick(id),
            Picked::Backdrop if self.document().background().is_some() => {}
            _ => self.picked = Picked::Nothing,
        }
        has_changed
    }
}

/// The tool that makes marks like this one.
fn maker(shape: &Shape) -> Tool {
    match shape {
        Shape::Pen { .. } => Tool::Pen,
        Shape::Highlighter { .. } => Tool::Highlighter,
        Shape::Arrow { .. } => Tool::Arrow,
        Shape::Figure { .. } => Tool::Figure,
        Shape::Icon { .. } => Tool::Icon,
        Shape::Picture { .. } => Tool::Picture,
        Shape::Text { .. } => Tool::Text,
        Shape::Step { .. } => Tool::Step,
        Shape::Cover { .. } => Tool::Cover,
    }
}

fn place_of(document: &Document, id: MarkId) -> Option<PicPoint> {
    match &document.mark(id)?.shape {
        Shape::Text { at, .. } => Some(*at),
        _ => None,
    }
}

/// The text mark with other words, which stand at `at`.
fn reworded(
    document: &Document,
    id: MarkId,
    at: PicPoint,
    words: &str,
) -> Result<Document, DocumentError> {
    let next = document.with_text(id, words)?;
    let old = place_of(&next, id).unwrap_or(at);
    next.with_moved(id, at.x - old.x, at.y - old.y)
}

/// The mark that a drag makes with any tool but the pen.
fn drawn(
    document: &Document,
    tool: Tool,
    (colour, choices): (Swatch, &Choices),
    (from, to): (PicPoint, PicPoint),
    constrain: bool,
) -> Option<Shape> {
    let line = choices.line;
    Some(match tool {
        Tool::Highlighter => Shape::Highlighter {
            rect: document.box_from_drag(from, to, constrain),
            colour,
        },
        Tool::Arrow => document.arrow_from_drag([from, to], colour, choices, constrain),
        Tool::Figure => Shape::Figure {
            rect: document.box_from_drag(from, to, constrain),
            colour,
            line,
            figure: choices.figure,
            is_filled: choices.is_filled,
        },
        Tool::Step => document.step_from_drag(from, to, colour, choices.badge, constrain),
        Tool::Icon => {
            document.icon_from_drag(from, to, colour, line, choices.icon.unwrap_or_default())
        }
        Tool::Cover => Shape::Cover {
            rect: PicRect::between(from, to),
        },
        Tool::Pen | Tool::Text | Tool::Picture | Tool::Crop => return None,
    })
}

#[cfg(test)]
mod tests {
    use domain::{
        document::{DOWN, FontName, Line, MAX_MARKS, MAX_STROKE_POINTS, TextSize},
        geometry::{PxRect, PxSize},
    };

    use super::*;

    const REACH: f32 = 4.0;

    fn pt(x: f32, y: f32) -> PicPoint {
        PicPoint::new(x, y)
    }

    fn editing() -> Editing {
        let size = PxSize::new(400, 300);
        let picture = Picture::new(size, vec![0xFF11_2233; 120_000]).unwrap();
        // A disc is right where people click.
        with_badge(Editing::new(picture, 1.0), Badge::Disc)
    }

    fn with_badge(e: Editing, badge: Badge) -> Editing {
        let choices = e.choices().clone();
        e.with_choices(Tool::Pen, Choices { badge, ..choices })
    }

    fn drag(e: &mut Editing, from: PicPoint, to: PicPoint) -> Released {
        assert_eq!(e.press(from, REACH), None);
        e.drag(pt((from.x + to.x) / 2.0, (from.y + to.y) / 2.0), false);
        e.drag(to, false);
        e.release()
    }

    fn shapes(e: &Editing) -> Vec<Shape> {
        let marks = e.document().marks();
        marks.iter().map(|m| m.shape.clone()).collect()
    }

    #[test]
    fn each_drag_is_one_mark_and_one_step_back() {
        let mut e = editing();
        for tool in [
            Tool::Pen,
            Tool::Highlighter,
            Tool::Arrow,
            Tool::Figure,
            Tool::Cover,
        ] {
            e.take(tool);
            drag(&mut e, pt(20.0, 20.0), pt(120.0, 90.0));
        }
        assert_eq!(e.document().marks().len(), 5);
        for left in (0..5).rev() {
            assert!(e.undo());
            assert_eq!(e.document().marks().len(), left);
        }
        assert!(!e.undo());
        assert!(!e.is_dirty());
        assert!(e.redo());
        assert!(e.is_dirty());
    }

    #[test]
    fn many_covers_come_and_go_in_one_step() {
        let mut e = editing();
        let place = |i: f32| PicRect::new(10.0, 30.0 * i, 90.0, 30.0 * i + 20.0);
        let sliver = PicRect::new(5.0, 5.0, 5.5, 40.0);
        let places = [place(0.0), sliver, place(1.0), place(2.0)];
        e.cover_all(&places).unwrap();
        let wanted = [0.0, 1.0, 2.0].map(|i| Shape::Cover { rect: place(i) });
        assert_eq!(shapes(&e), wanted);
        assert_eq!((e.picked(), e.tool()), (Picked::Nothing, Tool::Pen));
        assert!(e.undo());
        assert_eq!(shapes(&e), []);
        // Nothing to cover is no step.
        let before = e.revision();
        e.cover_all(&[sliver]).unwrap();
        assert_eq!(e.revision(), before);
    }

    #[test]
    fn covers_that_do_not_all_fit_do_not_come_at_all() {
        let mut e = editing();
        let place = PicRect::new(10.0, 10.0, 90.0, 30.0);
        e.cover_all(&vec![place; MAX_MARKS - 1]).unwrap();
        assert_eq!(e.cover_all(&[place; 2]), Err(DocumentError::TooManyMarks));
        assert_eq!(e.document().marks().len(), MAX_MARKS - 1);
        e.cover_all(&[place]).unwrap();
    }

    #[test]
    fn a_click_with_a_drawing_tool_leaves_nothing() {
        let mut e = editing();
        e.take(Tool::Arrow);
        e.press(pt(50.0, 50.0), REACH);
        e.drag(pt(50.5, 50.0), false);
        assert_eq!(e.release(), Released::Nothing);
        e.press(pt(50.0, 50.0), REACH);
        e.drag(pt(90.0, 50.0), false);
        e.drag(pt(50.0, 50.0), false);
        e.release();
        assert!(shapes(&e).is_empty());
        assert!(!e.can_undo());
    }

    #[test]
    fn a_tool_takes_hold_of_what_it_made_and_draws_over_the_rest() {
        let mut e = editing();
        e.take(Tool::Step);
        e.press(pt(100.0, 100.0), REACH);
        e.release();
        // The arrow starts right on the number.
        e.take(Tool::Arrow);
        assert_eq!(e.under(pt(100.0, 100.0), REACH), Under::Ground);
        drag(&mut e, pt(100.0, 100.0), pt(200.0, 100.0));
        assert_eq!(e.document().marks().len(), 2);
        // And now the arrow can be moved.
        drag(&mut e, pt(150.0, 100.0), pt(150.0, 140.0));
        assert_eq!(e.document().marks().len(), 2);
        assert!(matches!(
            shapes(&e)[1],
            Shape::Arrow { from, to, .. } if from == pt(100.0, 140.0) && to == pt(200.0, 140.0)
        ));
        assert!(e.undo());
        assert!(matches!(shapes(&e)[1], Shape::Arrow { from, .. } if from == pt(100.0, 100.0)));
    }

    #[test]
    fn a_tool_finds_its_own_mark_under_those_of_other_tools() {
        let mut e = editing();
        e.take(Tool::Step);
        e.press(pt(100.0, 100.0), REACH);
        e.release();
        e.take(Tool::Arrow);
        drag(&mut e, pt(100.0, 100.0), pt(200.0, 100.0));
        e.take(Tool::Step);
        drag(&mut e, pt(100.0, 100.0), pt(100.0, 150.0));
        assert!(matches!(
            shapes(&e)[..],
            [Shape::Step { at, .. }, Shape::Arrow { from, .. }]
                if at == pt(100.0, 150.0) && from == pt(100.0, 100.0)
        ));
        e.take(Tool::Cover);
        drag(&mut e, pt(100.0, 200.0), pt(200.0, 220.0));
        e.take(Tool::Highlighter);
        drag(&mut e, pt(90.0, 210.0), pt(210.0, 210.0));
        e.take(Tool::Cover);
        let cover = e.document().marks()[2].id;
        assert_eq!(e.under(pt(150.0, 210.0), REACH), Under::Mark(cover));
    }

    #[test]
    fn pulling_a_grip_bends_the_mark() {
        let mut e = editing();
        e.take(Tool::Arrow);
        drag(&mut e, pt(100.0, 100.0), pt(200.0, 100.0));
        assert!(matches!(
            e.under(pt(199.0, 101.0), REACH),
            Under::Grip(_, Handle::End)
        ));
        drag(&mut e, pt(200.0, 100.0), pt(200.0, 200.0));
        assert!(matches!(
            shapes(&e)[..],
            [Shape::Arrow { from, to, .. }] if from == pt(100.0, 100.0) && to == pt(200.0, 200.0)
        ));
    }

    #[test]
    fn numbers_count_up_and_close_ranks() {
        let mut e = editing();
        e.take(Tool::Step);
        for x in [50.0, 150.0, 250.0] {
            e.press(pt(x, 50.0), REACH);
            assert_eq!(e.release(), Released::Nothing);
        }
        e.press(pt(50.0, 50.0), REACH);
        e.release();
        assert!(e.delete());
        let d = e.document();
        let numbers: Vec<_> = d.marks().iter().map(|m| d.step_number(m.id)).collect();
        assert_eq!(numbers, [Some(1), Some(2)]);
        assert!(!e.delete());
    }

    #[test]
    fn a_colour_is_for_the_next_mark_unless_one_was_touched() {
        let mut e = editing();
        e.take(Tool::Figure);
        drag(&mut e, pt(50.0, 50.0), pt(150.0, 150.0));
        e.unpick();
        e.choose(Swatch::Blue);
        assert_eq!(shapes(&e)[0].colour(), Some(Swatch::Orange));
        // Now touch it.
        e.press(pt(50.0, 80.0), REACH);
        e.release();
        assert_eq!(e.colour(), Swatch::Orange);
        e.choose(Swatch::Green);
        assert_eq!(shapes(&e)[0].colour(), Some(Swatch::Green));
        // The same colour again is no change to undo.
        e.choose(Swatch::Green);
        assert!(e.undo());
        assert_eq!(shapes(&e)[0].colour(), Some(Swatch::Orange));
    }

    #[test]
    fn the_backdrop_takes_colours_until_something_else_is_touched() {
        let mut e = editing();
        e.toggle_backdrop().unwrap();
        assert_eq!(e.document().background(), Some(Swatch::Orange));
        e.choose(Swatch::Yellow);
        assert_eq!(e.document().background(), Some(Swatch::Yellow));
        e.take(Tool::Pen);
        e.choose(Swatch::Blue);
        assert_eq!(e.document().background(), Some(Swatch::Yellow));
        e.toggle_backdrop().unwrap();
        assert_eq!(e.document().background(), None);
        assert_eq!(e.picked(), Picked::Nothing);
    }

    #[test]
    fn cropping_shows_itself_first_and_ignores_slips() {
        let mut e = editing();
        e.take(Tool::Crop);
        e.press(pt(100.2, 100.2), REACH);
        e.drag(pt(199.5, 180.0), false);
        assert_eq!(e.cropping(), Some(PicRect::new(100.2, 100.2, 199.5, 180.0)));
        assert!(!e.can_undo());
        assert_eq!(e.release(), Released::Cropped);
        assert_eq!(e.document().crop(), PxRect::new(100, 100, 100, 80));
        assert_eq!(
            drag(&mut e, pt(120.0, 120.0), pt(125.0, 125.0)),
            Released::Nothing
        );
        assert!(e.undo());
        assert_eq!(e.document().crop().size(), PxSize::new(400, 300));
    }

    #[test]
    fn text_is_written_moved_and_written_again() {
        let mut e = editing();
        e.take(Tool::Text);
        let spot = e.press(pt(50.0, 100.0), REACH).unwrap();
        e.write(&spot, "  ");
        assert!(!e.can_undo());
        e.write(&spot, "สวัสดี");
        assert_eq!(e.document().marks().len(), 1);
        // A drag moves it.
        drag(&mut e, pt(60.0, 95.0), pt(80.0, 135.0));
        // A click opens it again where it is now, even if the hand shakes a little.
        e.press(pt(80.0, 135.0), REACH);
        e.drag(pt(81.0, 136.0), false);
        let id = e.document().marks()[0].id;
        let spot = Spot {
            at: pt(70.0, 140.0),
            mark: Some(id),
        };
        assert_eq!(e.release(), Released::Write(spot.clone()));
        assert_eq!(e.words(id), Some("สวัสดี"));
        let before = e.history.clone();
        e.write(&spot, "สวัสดี");
        assert_eq!(e.history.can_undo(), before.can_undo());
        e.write(&spot, "ลาก่อน");
        assert_eq!(e.words(id), Some("ลาก่อน"));
        e.write(&spot, "");
        assert!(e.document().marks().is_empty());
        assert!(e.undo());
        assert_eq!(e.words(id), Some("ลาก่อน"));
    }

    #[test]
    fn words_that_find_no_place_are_not_called_written() {
        let mut full = editing().document().clone();
        for i in 0..MAX_MARKS {
            let (at, colour) = (pt(i as f32 % 400.0, 20.0), Swatch::Blue);
            full = full
                .with_mark(Shape::Step {
                    at,
                    colour,
                    badge: Badge::Disc,
                    aim: DOWN,
                })
                .unwrap()
                .0;
        }
        let mut e = editing();
        e.history = History::new(full);
        let spot = Spot {
            at: pt(50.0, 100.0),
            mark: None,
        };
        assert!(!e.write(&spot, "long story"));
        assert!(!e.is_dirty());
        // Nothing to write is nothing lost.
        assert!(e.write(&spot, " "));
        e.take(Tool::Step);
        e.press(pt(50.0, 20.0), REACH);
        assert!(e.delete());
        assert!(e.write(&spot, "long story"));
        // Words that are there already can always change.
        let mark = e.document().marks().last().map(|m| m.id);
        assert!(e.write(&Spot { mark, ..spot }, "short"));
        assert_eq!(e.words(mark.unwrap()), Some("short"));
    }

    #[test]
    fn words_that_nobody_can_see_change_nothing() {
        let mut e = editing();
        let at = pt(50.0, 100.0);
        for words in ["\u{200B}", "\u{202E} \u{FEFF}"] {
            e.write(&Spot { at, mark: None }, words);
        }
        assert!(shapes(&e).is_empty() && !e.is_dirty());
    }

    #[test]
    fn calling_off_a_drag_leaves_everything_as_it_was() {
        let mut e = editing();
        e.press(pt(10.0, 10.0), REACH);
        e.drag(pt(90.0, 90.0), false);
        assert!(e.grip.is_some());
        assert!(e.call_off());
        assert!(!e.call_off());
        assert!(shapes(&e).is_empty());
        e.drag(pt(95.0, 95.0), false);
        assert_eq!(e.release(), Released::Nothing);
        assert!(!e.is_dirty());
    }

    #[test]
    fn a_drag_that_came_to_nothing_leaves_undo_and_redo() {
        let mut e = editing();
        e.take(Tool::Arrow);
        drag(&mut e, pt(20.0, 20.0), pt(120.0, 90.0));
        drag(&mut e, pt(220.0, 120.0), pt(320.0, 190.0));
        e.undo();
        let revision = e.revision();
        // Esc, and a click that shakes.
        e.press(pt(50.0, 200.0), REACH);
        e.drag(pt(90.0, 250.0), false);
        e.call_off();
        e.press(pt(50.0, 200.0), REACH);
        e.drag(pt(53.0, 200.0), false);
        e.drag(pt(50.0, 200.0), false);
        e.release();
        assert_eq!((e.revision(), shapes(&e).len()), (revision, 1));
        assert!(e.redo());
        assert_eq!(shapes(&e).len(), 2);
        assert!(e.undo() && e.undo() && !e.undo());
    }

    #[test]
    fn a_move_that_goes_nowhere_is_no_step() {
        let mut e = editing();
        e.take(Tool::Cover);
        // As wide as the picture, so there is no room sideways.
        drag(&mut e, pt(0.0, 100.0), pt(400.0, 140.0));
        e.mark_safe_as(e.revision());
        drag(&mut e, pt(150.0, 120.0), pt(250.0, 120.0));
        assert!(!e.is_dirty());
        // Carried away and put back.
        e.press(pt(150.0, 120.0), REACH);
        e.drag(pt(150.0, 200.0), false);
        e.drag(pt(150.0, 120.0), false);
        e.release();
        assert!(!e.is_dirty());
        assert!(e.undo() && !e.undo());
    }

    #[test]
    fn a_safe_place_is_reached_by_undo_too() {
        let mut e = editing();
        drag(&mut e, pt(10.0, 10.0), pt(90.0, 90.0));
        e.mark_safe_as(e.revision());
        assert!(!e.is_dirty());
        drag(&mut e, pt(10.0, 60.0), pt(90.0, 60.0));
        assert!(e.is_dirty());
        e.undo();
        assert!(!e.is_dirty());
    }

    #[test]
    fn a_highlight_is_a_box_that_can_be_carried_pulled_and_taken_back() {
        let mut e = editing();
        e.take(Tool::Highlighter);
        let highlight = |e: &Editing| match shapes(e)[..] {
            [Shape::Highlighter { rect, .. }] => rect,
            _ => PicRect::default(),
        };
        drag(&mut e, pt(100.0, 70.0), pt(10.0, 50.0));
        assert_eq!(highlight(&e), PicRect::new(10.0, 50.0, 100.0, 70.0));
        // By its middle, then by a corner.
        drag(&mut e, pt(55.0, 60.0), pt(65.0, 80.0));
        assert_eq!(highlight(&e), PicRect::new(20.0, 70.0, 110.0, 90.0));
        drag(&mut e, pt(110.0, 90.0), pt(150.0, 120.0));
        assert_eq!(highlight(&e), PicRect::new(20.0, 70.0, 150.0, 120.0));
        assert!(e.undo() && e.undo());
        assert_eq!(highlight(&e), PicRect::new(10.0, 50.0, 100.0, 70.0));
        // Other tools draw over it.
        e.take(Tool::Figure);
        assert_eq!(e.under(pt(55.0, 60.0), REACH), Under::Ground);
    }

    #[test]
    fn a_highlight_without_height_is_nothing_and_shift_makes_it_square() {
        let mut e = editing();
        e.take(Tool::Highlighter);
        drag(&mut e, pt(10.0, 50.0), pt(200.0, 50.0));
        assert!(shapes(&e).is_empty() && !e.can_undo());
        e.press(pt(10.0, 50.0), REACH);
        e.drag(pt(60.0, 70.0), true);
        e.release();
        assert!(matches!(
            shapes(&e)[..],
            [Shape::Highlighter { rect, .. }] if rect == PicRect::new(10.0, 50.0, 60.0, 100.0)
        ));
    }

    /// The points of the pen line that was drawn last.
    fn pen_points(e: &Editing) -> Vec<PicPoint> {
        match shapes(e).last() {
            Some(Shape::Pen { stroke, .. }) => stroke.points().to_vec(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn a_pen_line_of_fifty_thousand_events_still_ends_where_the_pointer_is() {
        let mut e = editing();
        e.press(pt(20.0, 20.0), REACH);
        for i in 0..50_000 {
            let t = i as f32;
            e.drag(
                pt(
                    200.0 + 150.0 * (t * 0.05).sin(),
                    150.0 + 100.0 * (t * 0.031).cos(),
                ),
                false,
            );
        }
        let end = pt(390.0, 290.0);
        e.drag(end, false);
        e.release();
        let line = pen_points(&e);
        assert_eq!(line.first(), Some(&pt(20.0, 20.0)));
        assert_eq!(line.last(), Some(&end));
        assert!(line.len() > 100 && line.len() <= MAX_STROKE_POINTS);
        assert!(e.undo() && shapes(&e).is_empty());
    }

    #[test]
    fn a_pen_line_that_is_too_long_for_a_stroke_goes_on_to_the_pointer() {
        let mut e = editing();
        e.press(pt(200.0, 150.0), REACH);
        // A tangle of small loops that has far more turns than a stroke may keep.
        for i in 0..30_000 {
            let (t, reach) = (i as f32 * 0.9, 20.0 + (i % 400) as f32 * 0.5);
            e.drag(
                pt(200.0 + reach * t.cos(), 150.0 + 0.7 * reach * t.sin()),
                false,
            );
        }
        let end = pt(60.0, 40.0);
        e.drag(end, false);
        assert_eq!(pen_points(&e).last(), Some(&end));
        assert!(pen_points(&e).len() <= MAX_STROKE_POINTS);
        // And the line is still drawn from there.
        e.drag(pt(300.0, 40.0), false);
        e.release();
        assert_eq!(pen_points(&e).last(), Some(&pt(300.0, 40.0)));
    }

    #[test]
    fn a_pen_dragged_far_outside_the_picture_runs_along_its_edge() {
        let mut e = editing();
        e.press(pt(350.0, 250.0), REACH);
        for i in 1..=650 {
            e.drag(pt(350.0 + i as f32, 250.0 - i as f32), false);
        }
        e.release();
        let line = pen_points(&e);
        assert_eq!(line.last(), Some(&pt(400.0, 0.0)));
        // The picture is 400 wide: from the first turn on, the line is on the right edge and does not cut
        // across the picture to the corner.
        assert!(line[1..].iter().all(|p| p.x == 400.0), "{line:?}");
        assert!(line[1].y > 150.0, "{line:?}");
    }

    fn font(name: &str) -> FontName {
        FontName::new(name).unwrap()
    }

    fn letters(font: Option<FontName>) -> Lettering {
        Lettering {
            font,
            ..Lettering::default()
        }
    }

    /// The font, the place and the words of every text.
    fn texts(e: &Editing) -> Vec<(Option<FontName>, PicPoint, String)> {
        let texts = shapes(e).into_iter().filter_map(|shape| match shape {
            Shape::Text {
                at, text, letters, ..
            } => Some((letters.font, at, text.as_str().to_owned())),
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn a_line_goes_to_what_comes_next_and_to_what_was_touched_last() {
        let mut e = editing();
        let dotted = Line {
            width: LineWidth::nearest(9.0),
            style: LineStyle::Dotted,
        };
        e.take(Tool::Arrow);
        e.choose_width(dotted.width);
        e.choose_style(dotted.style);
        drag(&mut e, pt(20.0, 20.0), pt(120.0, 20.0));
        e.take(Tool::Figure);
        e.choose_width(LineWidth::default());
        e.choose_style(LineStyle::default());
        drag(&mut e, pt(20.0, 60.0), pt(120.0, 120.0));
        let lines = |e: &Editing| shapes(e).iter().map(Shape::line).collect::<Vec<_>>();
        assert_eq!(lines(&e), [Some(dotted), Some(Line::default())]);

        // Touched again, the arrow brings its line along, and takes another one in one step.
        e.take(Tool::Arrow);
        drag(&mut e, pt(60.0, 20.0), pt(60.0, 30.0));
        assert_eq!(e.choices().line, dotted);
        e.choose_style(LineStyle::Dotted);
        let dashed = Line {
            style: LineStyle::Dashed,
            ..dotted
        };
        e.choose_style(LineStyle::Dashed);
        assert_eq!(lines(&e)[0], Some(dashed));
        assert!(e.undo());
        assert_eq!(lines(&e)[0], Some(dotted));
    }

    #[test]
    fn widths_that_are_tried_one_after_the_other_are_one_step() {
        let mut e = editing();
        e.take(Tool::Arrow);
        drag(&mut e, pt(20.0, 20.0), pt(120.0, 20.0));
        drag(&mut e, pt(20.0, 90.0), pt(120.0, 90.0));
        let widths = |e: &Editing| -> Vec<f32> {
            let lines = shapes(e).into_iter().filter_map(|shape| shape.line());
            lines.map(|line| line.width.units()).collect()
        };
        let click = |e: &mut Editing, y: f32| {
            e.press(pt(60.0, y), REACH);
            e.release();
        };
        let try_all = |e: &mut Editing, all: &[f32]| {
            for units in all {
                e.choose_width(LineWidth::nearest(*units));
            }
        };
        click(&mut e, 20.0);
        try_all(&mut e, &[5.0, 6.0, 12.0]);
        assert_eq!(widths(&e), [12.0, 4.0]);
        assert!(e.undo());
        assert_eq!(widths(&e), [4.0, 4.0]);
        assert!(e.redo());
        // Another arrow is another step, and so is the same one after something else.
        click(&mut e, 90.0);
        try_all(&mut e, &[7.0, 8.0]);
        e.choose_style(LineStyle::Wave);
        try_all(&mut e, &[9.0, 10.0]);
        assert_eq!(widths(&e), [12.0, 10.0]);
        assert!(e.undo() && widths(&e) == [12.0, 8.0]);
        assert!(e.undo() && e.undo());
        assert_eq!(widths(&e), [12.0, 4.0]);
    }

    #[test]
    fn heads_and_bends_belong_to_arrows_only() {
        let arrows = |e: &Editing| -> Vec<(Head, Bend)> {
            let all = shapes(e).into_iter().filter_map(|shape| match shape {
                Shape::Arrow { head, course, .. } => Some((head, course.bend())),
                _ => None,
            });
            all.collect()
        };
        let mut e = editing();
        e.take(Tool::Arrow);
        e.choose_head(Head::Solid);
        e.choose_bend(Bend::Curve);
        drag(&mut e, pt(20.0, 60.0), pt(220.0, 60.0));
        e.unpick();
        e.choose_head(Head::Dot);
        e.choose_bend(Bend::Straight);
        drag(&mut e, pt(20.0, 200.0), pt(220.0, 200.0));
        let both = [(Head::Solid, Bend::Curve), (Head::Dot, Bend::Straight)];
        assert_eq!(arrows(&e), both);

        // The curve is held where it runs, and its middle bends it further.
        assert_eq!(e.under(pt(120.0, 60.0), REACH), Under::Ground);
        drag(&mut e, pt(120.0, 16.0), pt(130.0, 100.0));
        assert_eq!((e.choices().head, e.choices().bend), both[0]);
        assert!(matches!(
            e.under(pt(130.0, 100.0), REACH),
            Under::Grip(_, Handle::Bend)
        ));
        e.choose_bend(Bend::Corner);
        assert_eq!(arrows(&e)[0], (Head::Solid, Bend::Corner));
        assert!(e.undo() && arrows(&e) == both);

        // Chosen while a box is in the hand, it is only for the next arrow.
        e.take(Tool::Figure);
        drag(&mut e, pt(300.0, 20.0), pt(380.0, 80.0));
        drag(&mut e, pt(300.0, 50.0), pt(290.0, 50.0));
        let revision = e.revision();
        e.choose_head(Head::Bars);
        e.choose_bend(Bend::Step);
        assert_eq!((e.revision(), e.choices().head), (revision, Head::Bars));
    }

    #[test]
    fn an_icon_is_placed_by_a_click_and_sized_by_a_drag() {
        let boxes = |e: &Editing| -> Vec<PicRect> {
            let icons = shapes(e).into_iter().filter_map(|shape| match shape {
                Shape::Icon { rect, .. } => Some(rect),
                _ => None,
            });
            icons.collect()
        };
        let mut e = editing();
        e.take(Tool::Icon);
        e.press(pt(200.0, 150.0), REACH);
        e.release();
        let usual = PicRect::new(176.0, 126.0, 224.0, 174.0);
        assert_eq!(boxes(&e), [usual]);
        // At the edge all of it stays on the picture.
        e.press(pt(398.0, 10.0), REACH);
        e.release();
        let in_the_corner = PicRect::new(352.0, 0.0, 400.0, 48.0);
        assert_eq!(boxes(&e), [usual, in_the_corner]);
        drag(&mut e, pt(20.0, 20.0), pt(120.0, 60.0));
        let large = PicRect::new(20.0, 20.0, 120.0, 120.0);
        assert_eq!(boxes(&e), [usual, in_the_corner, large]);
        // The next press takes hold of it, and another icon goes there.
        e.choose_icon(Icon::Flag);
        e.press(pt(70.0, 70.0), REACH);
        e.release();
        assert_eq!(e.choices().icon, Some(Icon::Tick));
        e.choose_icon(Icon::Bell);
        assert!(
            matches!(shapes(&e)[2], Shape::Icon { icon: Icon::Bell, rect, .. } if rect == large)
        );
        assert!(e.undo());
        assert!(matches!(
            shapes(&e)[2],
            Shape::Icon {
                icon: Icon::Tick,
                ..
            }
        ));
    }

    #[test]
    fn a_picture_lands_in_the_middle_in_the_hand_of_its_own_tool() {
        let mut e = editing();
        e.take(Tool::Pen);
        let placed = Picture::new(PxSize::new(1000, 500), vec![0x8000_0000; 500_000]).unwrap();
        let all = PicRect::new(0.0, 0.0, 400.0, 300.0);
        e.place(placed.clone(), all).unwrap();
        assert_eq!((e.tool(), e.document().marks().len()), (Tool::Picture, 1));
        let place = |e: &Editing| shapes(e)[0].extent();
        // Half as wide as the picture below.
        assert_eq!(place(&e), PicRect::new(100.0, 100.0, 300.0, 200.0));
        assert!(matches!(e.picked(), Picked::Mark(_)));
        drag(&mut e, pt(200.0, 150.0), pt(220.0, 140.0));
        assert_eq!(place(&e), PicRect::new(120.0, 90.0, 320.0, 190.0));
        drag(&mut e, pt(320.0, 190.0), pt(220.0, 190.0));
        assert_eq!(place(&e), PicRect::new(120.0, 90.0, 320.0, 190.0));
        drag(&mut e, pt(320.0, 190.0), pt(220.0, 140.0));
        assert_eq!(place(&e), PicRect::new(120.0, 90.0, 220.0, 140.0));
        // A press beside it draws nothing. Other tools work on top of it.
        drag(&mut e, pt(350.0, 250.0), pt(390.0, 290.0));
        assert_eq!(e.document().marks().len(), 1);
        e.take(Tool::Figure);
        drag(&mut e, pt(130.0, 100.0), pt(160.0, 130.0));
        assert_eq!(e.document().marks().len(), 2);
        assert!(e.undo() && e.undo() && e.undo() && e.undo());
        assert!(!e.is_dirty());
    }

    /// The number, its badge and where its tip is.
    fn pointing(e: &Editing) -> (PicPoint, Badge, Option<PicPoint>) {
        let steps = shapes(e).into_iter().find_map(|shape| match shape {
            Shape::Step { at, badge, aim, .. } => {
                let near = |p: PicPoint| pt(p.x.round(), p.y.round());
                Some((near(at), badge, badge.tip(at, aim, 1.0).map(near)))
            }
            _ => None,
        });
        steps.unwrap()
    }

    #[test]
    fn a_number_with_a_tip_points_at_the_click_and_turns_around_it_while_people_drag() {
        let mut e = with_badge(editing(), Badge::Drop);
        e.take(Tool::Step);
        assert_eq!(e.press(pt(200.0, 150.0), REACH), None);
        let click = (pt(200.0, 120.0), Badge::Drop, Some(pt(200.0, 150.0)));
        assert_eq!(pointing(&e), click);
        // A hand that shakes turns nothing.
        e.drag(pt(203.0, 152.0), false);
        assert_eq!(pointing(&e), click);
        e.drag(pt(300.0, 160.0), true);
        assert_eq!(pointing(&e).0, pt(230.0, 150.0));
        assert_eq!(pointing(&e).2, Some(pt(200.0, 150.0)));
        assert_eq!(e.release(), Released::Nothing);
        // All of that is one step.
        assert!(e.undo());
        assert!(shapes(&e).is_empty());
        // Esc takes a number back that has just appeared.
        e.press(pt(200.0, 150.0), REACH);
        assert!(e.call_off());
        assert!(shapes(&e).is_empty());
    }

    #[test]
    fn a_tip_is_turned_later_and_another_badge_goes_to_the_number_touched_last() {
        let mut e = with_badge(editing(), Badge::Pin);
        e.take(Tool::Step);
        e.press(pt(200.0, 150.0), REACH);
        e.release();
        // By the tip it turns, by the number it moves.
        let tip = pt(200.0, 150.0);
        assert!(matches!(e.under(tip, REACH), Under::Grip(_, Handle::End)));
        drag(&mut e, tip, pt(100.0, 120.0));
        assert_eq!(pointing(&e).2, Some(pt(170.0, 120.0)));
        drag(&mut e, pt(200.0, 120.0), pt(220.0, 140.0));
        assert_eq!(pointing(&e).0, pt(220.0, 140.0));
        e.choose_badge(Badge::Disc);
        assert_eq!(pointing(&e), (pt(220.0, 140.0), Badge::Disc, None));
        assert!(e.undo());
        assert_eq!(pointing(&e).1, Badge::Pin);
        // It is still picked after a step back. With nothing picked, this is only for the next one.
        e.unpick();
        e.choose_badge(Badge::Sign);
        assert_eq!(pointing(&e).1, Badge::Pin);
        // Touching a number takes its badge into the hand.
        e.press(pt(220.0, 140.0), REACH);
        e.release();
        assert_eq!(e.choices().badge, Badge::Pin);
    }

    #[test]
    fn a_font_goes_to_the_next_text_and_to_the_one_touched_last_in_one_step() {
        let mut e = editing().with_choices(
            Tool::Text,
            Choices {
                letters: letters(Some(font("Tahoma"))),
                ..Choices::default()
            },
        );
        e.take(Tool::Text);
        let spot = e.press(pt(50.0, 60.0), REACH).unwrap();
        assert!(e.write(&spot, "สวัสดี"));
        assert_eq!(
            texts(&e),
            [(Some(font("Tahoma")), pt(50.0, 60.0), "สวัสดี".into())]
        );
        // With nothing picked, only what comes next gets it.
        let seat = |_: &Document, at: PicPoint, words: &str| (at, words.to_owned());
        assert!(e.unpick() && e.in_letters(&letters(None), seat).is_none());
        e.choose_letters(letters(None), None);
        assert_eq!(texts(&e)[0].0, Some(font("Tahoma")));

        drag(&mut e, pt(55.0, 55.0), pt(75.0, 55.0));
        assert_eq!(e.choices().letters.font, Some(font("Tahoma")));
        assert!(e.in_letters(&letters(Some(font("Tahoma"))), seat).is_none());
        let wide = |document: &Document, at: PicPoint, words: &str| {
            // The place is worked out with the new letters.
            assert!(matches!(
                &document.marks()[0].shape,
                Shape::Text {
                    letters: Lettering { font: None, .. },
                    ..
                }
            ));
            (pt(at.x - 30.0, at.y), format!("{words}!"))
        };
        let next = e.in_letters(&letters(None), wide);
        e.choose_letters(letters(None), next);
        assert_eq!(texts(&e), [(None, pt(40.0, 60.0), "สวัสดี!".into())]);
        assert!(e.undo());
        assert_eq!(
            texts(&e),
            [(Some(font("Tahoma")), pt(70.0, 60.0), "สวัสดี".into())]
        );
    }

    #[test]
    fn sizes_that_are_tried_one_after_the_other_are_one_step() {
        let mut e = editing();
        e.take(Tool::Text);
        let spot = e.press(pt(50.0, 60.0), REACH).unwrap();
        assert!(e.write(&spot, "สวัสดี"));
        let seat = |_: &Document, at: PicPoint, words: &str| (at, words.to_owned());
        let size = |e: &Editing| match &shapes(e)[0] {
            Shape::Text { letters, .. } => letters.size.number(),
            _ => 0,
        };
        for number in [28, 32, 36] {
            let mut letters = e.choices().letters.clone();
            letters.size = TextSize::from_number(number).unwrap();
            let next = e.in_letters(&letters, seat);
            e.choose_letters(letters, next);
            assert_eq!(u64::from(size(&e)), number);
        }
        assert!(e.undo());
        assert_eq!((size(&e), e.choices().letters.size.number()), (24, 24));
        assert!(e.undo() && !e.can_undo());
    }

    #[test]
    fn a_try_that_changed_nothing_does_not_take_the_step_before_it_along() {
        let mut e = editing();
        e.take(Tool::Step);
        e.press(pt(50.0, 50.0), REACH);
        e.release();
        assert!(e.unpick());
        // The first number cannot be lower than one.
        e.choose_first_number(0);
        e.choose_first_number(1);
        e.choose_first_number(2);
        assert!(e.undo());
        assert_eq!((shapes(&e).len(), e.first_number()), (1, 1));
        // There and back again is no step either.
        e.choose_first_number(2);
        e.choose_first_number(1);
        e.choose_first_number(5);
        assert!(e.undo());
        assert_eq!((shapes(&e).len(), e.first_number()), (1, 1));
        assert!(e.undo() && !e.can_undo());
        // What was taken back does not come back with the next number.
        assert_eq!(e.first_number(), 1);
    }

    #[test]
    fn what_was_just_drawn_takes_colours_until_esc_or_the_next_press() {
        let mut e = editing();
        e.take(Tool::Arrow);
        drag(&mut e, pt(50.0, 50.0), pt(150.0, 50.0));
        e.choose(Swatch::Blue);
        e.choose_head(Head::Sharp);
        let colour = |e: &Editing, i: usize| shapes(e)[i].colour();
        assert_eq!(colour(&e, 0), Some(Swatch::Blue));
        assert!(e.unpick() && !e.unpick());
        e.choose(Swatch::Green);
        assert_eq!(colour(&e, 0), Some(Swatch::Blue));
        drag(&mut e, pt(50.0, 90.0), pt(150.0, 90.0));
        assert_eq!(colour(&e, 1), Some(Swatch::Green));
        assert!(matches!(
            shapes(&e)[1],
            Shape::Arrow {
                head: Head::Sharp,
                ..
            }
        ));
        assert!(e.delete());
        assert_eq!(shapes(&e).len(), 1);
        // One line of the pen is hardly ever the whole drawing.
        e.take(Tool::Pen);
        drag(&mut e, pt(50.0, 150.0), pt(150.0, 150.0));
        assert_eq!(e.picked(), Picked::Nothing);
    }

    #[test]
    fn a_click_that_draws_nothing_takes_up_the_tool_of_what_is_there() {
        let mut e = editing();
        drag(&mut e, pt(50.0, 50.0), pt(150.0, 50.0));
        e.take(Tool::Cover);
        drag(&mut e, pt(200.0, 100.0), pt(260.0, 140.0));
        for tool in [Tool::Highlighter, Tool::Figure, Tool::Arrow, Tool::Picture] {
            for (at, made_by) in [
                (pt(100.0, 50.0), Tool::Pen),
                (pt(230.0, 120.0), Tool::Cover),
            ] {
                e.take(tool);
                e.press(at, REACH);
                // A hand shakes.
                e.drag(at.offset(1.0, 0.0), false);
                assert_eq!(e.release(), Released::Nothing);
                assert_eq!(e.tool(), made_by);
                assert!(matches!(e.picked(), Picked::Mark(_)));
            }
        }
        e.take(Tool::Pen);
        e.press(pt(100.0, 50.0), REACH);
        e.release();
        e.choose(Swatch::Green);
        assert_eq!(shapes(&e)[0].colour(), Some(Swatch::Green));
        // Now the pen can carry it, and draws over it again after Esc.
        drag(&mut e, pt(80.0, 50.0), pt(80.0, 70.0));
        assert_eq!((shapes(&e).len(), shapes(&e)[0].extent().top), (2, 70.0));
        e.unpick();
        drag(&mut e, pt(80.0, 70.0), pt(120.0, 90.0));
        assert_eq!((shapes(&e).len(), e.can_undo()), (3, true));
        // These put something there with a click.
        for tool in [Tool::Step, Tool::Icon] {
            e.take(tool);
            e.press(pt(230.0, 120.0), REACH);
            e.release();
            assert_eq!(e.tool(), tool);
        }
        assert_eq!(shapes(&e).len(), 5);
    }

    #[test]
    fn the_arrow_keys_move_what_was_touched_last_in_one_step() {
        let mut e = editing();
        assert!(!e.nudge(1.0, 0.0));
        e.take(Tool::Cover);
        drag(&mut e, pt(200.0, 100.0), pt(260.0, 140.0));
        let left = |e: &Editing| shapes(e)[0].extent().left;
        assert!(e.nudge(1.0, 0.0) && e.nudge(10.0, 0.0));
        assert_eq!(left(&e), 211.0);
        assert!(e.nudge(-999.0, 0.0));
        assert_eq!(left(&e), 0.0);
        assert!(e.undo());
        assert_eq!(left(&e), 200.0);
    }

    #[test]
    fn numbers_begin_where_people_say() {
        let mut e = editing();
        e.take(Tool::Step);
        e.choose_first_number(3);
        // There is nothing to see yet, and so nothing to lose.
        assert!(!e.is_dirty() && e.first_number() == 3);
        let press = |e: &mut Editing, x: f32| {
            e.press(pt(x, 100.0), REACH);
            e.release();
        };
        press(&mut e, 50.0);
        press(&mut e, 120.0);
        let numbers = |e: &Editing| -> Vec<_> {
            let d = e.document();
            d.marks().iter().map(|m| d.step_number(m.id)).collect()
        };
        assert_eq!(numbers(&e), [Some(3), Some(4)]);
        e.choose_first_number(4);
        e.choose_first_number(5);
        assert_eq!(numbers(&e), [Some(5), Some(6)]);
        assert!(e.undo());
        assert_eq!((numbers(&e), e.first_number()), (vec![Some(3), Some(4)], 3));
    }

    #[test]
    fn the_next_picture_begins_with_the_same_tool_and_colours() {
        let mut e = editing();
        e.take(Tool::Highlighter);
        assert_eq!(e.colour(), Swatch::Yellow);
        e.choose(Swatch::Green);
        e.take(Tool::Arrow);
        assert_eq!(e.colour(), Swatch::Orange);
        e.choose(Swatch::Blue);
        let next = editing().with_choices(e.tool(), e.choices().clone());
        assert_eq!((next.tool(), next.colour()), (Tool::Arrow, Swatch::Blue));
        let mut next = editing().with_choices(Tool::Highlighter, e.choices().clone());
        assert_eq!(next.colour(), Swatch::Green);
        // The backdrop does not change the colour of the highlighter.
        next.toggle_backdrop().unwrap();
        next.choose(Swatch::White);
        assert_eq!(next.document().background(), Some(Swatch::White));
        next.take(Tool::Highlighter);
        assert_eq!(next.colour(), Swatch::Green);
        for tool in [Tool::Crop, Tool::Picture] {
            let next = editing().with_choices(tool, Choices::default());
            assert_eq!(next.tool(), Tool::Pen);
        }
    }

    #[test]
    fn a_picture_lands_where_people_look() {
        let tall = Picture::new(PxSize::new(100, 3000), vec![0xFF11_2233; 300_000]).unwrap();
        let mut e = Editing::new(tall, 1.0);
        let placed = Picture::new(PxSize::new(40, 40), vec![0xFF00_0000; 1600]).unwrap();
        e.place(placed, PicRect::new(0.0, 2000.0, 100.0, 2200.0))
            .unwrap();
        assert_eq!(
            shapes(&e)[0].extent(),
            PicRect::new(30.0, 2080.0, 70.0, 2120.0)
        );
    }

    #[test]
    fn only_the_pen_collects_the_points_of_a_drag() {
        for (tool, collects) in [
            (Tool::Pen, true),
            (Tool::Highlighter, false),
            (Tool::Arrow, false),
            (Tool::Figure, false),
            (Tool::Cover, false),
        ] {
            let mut e = editing();
            e.take(tool);
            e.press(pt(20.0, 20.0), REACH);
            for i in 0..1_000 {
                e.drag(pt(20.0 + i as f32 * 0.3, 20.0 + i as f32 * 0.2), false);
            }
            let drawing = matches!(e.grip, Some(Grip::Drawing { .. }));
            let collected = matches!(
                e.grip,
                Some(Grip::Drawing {
                    points: Some(_),
                    ..
                })
            );
            assert!(drawing, "{tool:?}");
            assert_eq!(collected, collects, "{tool:?}");
            e.release();
            assert_eq!(e.document().marks().len(), 1, "{tool:?}");
        }
    }
}
