//! A row of tiles that slides under the player, who is always at its start.

use super::*;

/// Where a row of tiles is.
#[derive(Default)]
pub struct Strip {
    pub at: usize,
    /// `at`, catching up smoothly.
    pos: f32,
}

/// What was clicked: the tile, and whether with the right button.
pub type Clicked = Option<(usize, bool)>;

impl Strip {
    /// Moves among `n` tiles. Returns whether it was for that.
    pub fn act(&mut self, a: Act, n: usize) -> bool {
        let last = n.saturating_sub(1);
        self.at = match a {
            Act::Left => self.at.saturating_sub(1),
            Act::Right => self.at + 1,
            Act::JumpBack => self.at.saturating_sub(4),
            Act::JumpAhead => self.at + 4,
            _ => return false,
        }
        .min(last);
        true
    }

    /// Lets each visible tile draw itself, from `start` to the window's edge.
    pub fn show(&mut self, ui: &mut Ui, start: Pos2, side: f32, n: usize, here: bool, mut tile: impl FnMut(&Ui, usize, Rect) -> String) -> Clicked {
        self.at = self.at.min(n.saturating_sub(1));
        let to = self.at as f32;
        self.pos = self.pos.clamp(to - 5.0, to + 5.0);
        glide(ui.ctx(), &mut self.pos, to, 0.003);
        let screen = ui.max_rect();
        let step = side + 22.0 * (side / 312.0).max(0.8);
        let mut clicked = None;
        for i in 0..n {
            let x = start.x + (i as f32 - self.pos) * step;
            let r = Rect::from_min_size(pos2(x, start.y), Vec2::splat(side));
            if r.right() < screen.left() - 20.0 || r.left() > screen.right() + 20.0 {
                continue;
            }
            // Those already passed step back.
            let left = (self.pos - i as f32).clamp(0.0, 1.0);
            let mut one = ui.new_child(UiBuilder::new().max_rect(screen));
            one.multiply_opacity(1.0 - 0.65 * left);
            let name = tile(&one, i, r);
            let resp = press(ui, r, ("tile", i), &name);
            if i == self.at && here {
                resp.request_focus();
                ring(ui.painter(), r, round(side));
            }
            if resp.clicked() || resp.secondary_clicked() {
                clicked = Some((i, resp.secondary_clicked()));
            }
        }
        // One click chooses; the next one opens.
        match clicked {
            Some((i, right)) if i != self.at => {
                self.at = i;
                ui.ctx().request_repaint();
                right.then_some((i, true))
            }
            c => c,
        }
    }
}
