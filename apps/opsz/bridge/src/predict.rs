//! Where the player is, ahead of the server's word for it.

use std::collections::VecDeque;

use simgrid::float_move::{
    FloatBody, MOVE_ACCEL, MOVE_FRICTION, RUN_SPEED, WALK_SPEED, intent_from_axes, step_float,
};
use simgrid::proto::Input;

pub const TICK: f64 = 1.0 / simgrid::SIM_TICK_HZ as f64;
/// Ticks one frame may owe; the rest of a stall is dropped.
const MOST: u32 = 5;
/// Steps kept for replay, past which the server has stopped answering.
const KEPT: usize = 100;
/// The wire rounds a place to 1/32, so less than this is no disagreement.
const SLACK: f32 = 0.08;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wish {
    pub x: i8,
    pub y: i8,
    pub run: bool,
}

impl Wish {
    fn still(self) -> bool {
        self.x == 0 && self.y == 0
    }
}

#[derive(Default)]
pub struct Predictor {
    body: Option<FloatBody>,
    was: FloatBody,
    seq: u32,
    waiting: VecDeque<(u32, Wish)>,
    owed: f64,
    corrections: u32,
    floor: i32,
}

impl Predictor {
    /// Steps due after `dt` seconds, to send.
    pub fn go(&mut self, dt: f64, wish: Wish) -> Vec<Input> {
        self.owed += dt.max(0.0) / TICK;
        let due = (self.owed.floor() as u32).min(MOST);
        self.owed -= self.owed.floor();
        (0..due).filter_map(|_| self.step(wish)).collect()
    }

    fn step(&mut self, wish: Wish) -> Option<Input> {
        let floor = self.floor;
        let body = self.body.as_mut()?;
        self.was = *body;
        // At rest nothing is sent, which lets the server work off what it has queued.
        if wish.still() && body.speed() == 0.0 {
            return None;
        }
        advance(body, wish, floor);
        self.seq += 1;
        self.waiting.push_back((self.seq, wish));
        if self.waiting.len() > KEPT {
            self.waiting.pop_front();
        }
        Some(Input::Move {
            seq: self.seq,
            mx: wish.x,
            my: wish.y,
            run: wish.run,
            tick: self.seq,
        })
    }

    /// The server's word on where the player was after step `ack`.
    pub fn settle(&mut self, truth: FloatBody, ack: u32, floor: i32) {
        if self.floor != floor {
            self.transition(truth, floor);
            return;
        }
        self.waiting.retain(|(seq, _)| *seq > ack);
        let mut now = truth;
        for (_, wish) in &self.waiting {
            advance(&mut now, *wish, floor);
        }
        match &mut self.body {
            Some(body) if (body.x - now.x).hypot(body.y - now.y) <= SLACK => {}
            Some(body) => {
                *body = now;
                self.corrections += 1;
            }
            None => {
                self.was = now;
                self.body = Some(now);
            }
        }
    }

    pub fn transition(&mut self, at: FloatBody, floor: i32) {
        self.floor = floor;
        self.body = Some(at);
        self.was = at;
        self.waiting.clear();
        self.owed = 0.0;
    }

    pub fn floor(&self) -> i32 {
        self.floor
    }

    /// Where to draw the player, between the last two steps.
    pub fn place(&self) -> Option<(f32, f32)> {
        let now = self.body?;
        let part = self.owed.clamp(0.0, 1.0) as f32;
        Some((
            self.was.x + (now.x - self.was.x) * part,
            self.was.y + (now.y - self.was.y) * part,
        ))
    }

    pub fn corrections(&self) -> u32 {
        self.corrections
    }
}

fn advance(body: &mut FloatBody, wish: Wish, floor: i32) {
    let (x, y) = intent_from_axes(wish.x, wish.y);
    let speed = if wish.run { RUN_SPEED } else { WALK_SPEED };
    step_float(
        body,
        x,
        y,
        speed,
        MOVE_ACCEL,
        MOVE_FRICTION,
        &|x, y| opsz_town::blocked_floor(floor, x, y),
        (TICK * 1000.0) as f32,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const EAST: Wish = Wish {
        x: 127,
        y: 0,
        run: false,
    };

    fn placed() -> Predictor {
        let mut p = Predictor::default();
        p.settle(FloatBody::at(20.0, 15.0), 0, 0);
        p
    }

    #[test]
    fn a_right_guess_is_left_alone() {
        let mut p = placed();
        let mut server = FloatBody::at(20.0, 15.0);
        for tick in 1..=40u32 {
            assert_eq!(p.go(TICK, EAST).len(), 1);
            if tick > 3 {
                advance(&mut server, EAST, 0);
                p.settle(server, tick - 3, 0);
            }
        }
        assert_eq!(p.corrections(), 0);
        assert!(p.place().unwrap().0 > 25.0);
    }

    #[test]
    fn a_wrong_guess_is_put_right() {
        let mut p = placed();
        p.go(TICK, EAST);
        p.settle(FloatBody::at(5.0, 15.0), 1, 0);
        assert_eq!(p.corrections(), 1);
        assert!(p.body.unwrap().x < 6.0);
    }

    #[test]
    fn one_at_rest_sends_nothing() {
        let mut p = placed();
        assert!(p.go(TICK * 4.0, Wish::default()).is_empty());
        assert!(!p.go(TICK, EAST).is_empty());
        while !p.go(TICK, Wish::default()).is_empty() {}
        assert_eq!(p.body.unwrap().speed(), 0.0);
    }

    #[test]
    fn walls_stop_the_guess_too() {
        let mut p = placed();
        for _ in 0..400 {
            p.go(TICK, EAST);
        }
        assert!(p.place().unwrap().0 < opsz_town::WIDTH as f32);
    }

    #[test]
    fn a_stair_changes_the_floor_and_its_collision() {
        let mut p = placed();
        p.transition(FloatBody::at(37.0, 5.0), 1);
        for _ in 0..100 {
            p.go(TICK, EAST);
        }
        assert_eq!(p.floor(), 1);
        assert!(p.place().unwrap().0 < 39.0);
    }
}
