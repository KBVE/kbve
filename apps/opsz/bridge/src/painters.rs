use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use opsz_figure::actor::Actor;
use opsz_figure::draw::Cell;

const MOST: usize = if cfg!(target_family = "wasm") { 2 } else { 4 };

pub struct Sitting {
    pub layer: usize,
    pub id: u64,
    pub actor: Actor,
}

pub struct Picture {
    pub layer: usize,
    pub id: u64,
    pub cell: Cell,
}

pub struct Painters {
    sittings: Option<Sender<Sitting>>,
    pictures: Receiver<Picture>,
    hands: Vec<JoinHandle<()>>,
    proven: bool,
}

impl Painters {
    pub fn hire() -> Self {
        let spare = thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2));
        let (sittings, waiting) = channel::<Sitting>();
        let (done, pictures) = channel();
        let waiting = Arc::new(Mutex::new(waiting));
        let hands = (0..spare.clamp(1, MOST))
            .map_while(|_| {
                let (waiting, done) = (waiting.clone(), done.clone());
                let work = move || {
                    while let Some(Sitting { layer, id, actor }) = next(&waiting) {
                        let cell = actor.draw();
                        if done.send(Picture { layer, id, cell }).is_err() {
                            return;
                        }
                    }
                };
                thread::Builder::new()
                    .name("opsz-painter".into())
                    .spawn(work)
                    .ok()
            })
            .collect();
        Self {
            sittings: Some(sittings),
            pictures,
            hands,
            proven: false,
        }
    }

    pub fn proven(&self) -> bool {
        self.proven
    }

    pub fn ask(&self, sitting: Sitting) -> bool {
        self.sittings
            .as_ref()
            .is_some_and(|to| to.send(sitting).is_ok())
    }

    pub fn done(&mut self) -> Option<Picture> {
        let picture = self.pictures.try_recv().ok()?;
        self.proven = true;
        Some(picture)
    }
}

fn next(waiting: &Mutex<Receiver<Sitting>>) -> Option<Sitting> {
    waiting.lock().ok()?.recv().ok()
}

impl Drop for Painters {
    fn drop(&mut self) {
        self.sittings = None;
        if cfg!(not(target_family = "wasm")) {
            for hand in self.hands.drain(..) {
                let _ = hand.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use opsz_figure::looks::Look;

    use super::*;

    #[test]
    fn a_picture_from_a_painter_is_the_one_drawn_on_the_spot() {
        let mut painters = Painters::hire();
        let actor = Actor::new(Look::Zombie, 7);
        assert!(!painters.proven());
        assert!(painters.ask(Sitting {
            layer: 3,
            id: 9,
            actor: actor.clone(),
        }));
        let picture = (0..500).find_map(|_| {
            thread::sleep(Duration::from_millis(10));
            painters.done()
        });
        let picture = picture.expect("a painter answers");
        assert_eq!((picture.layer, picture.id), (3, 9));
        assert!(picture.cell == actor.draw());
        assert!(painters.proven());
    }
}
