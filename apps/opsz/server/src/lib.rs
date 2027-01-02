pub mod bots;
pub mod duel;
pub mod horde;
pub mod noise;
pub mod solo;
pub mod world;

#[cfg(test)]
pub(crate) mod tests {
    use bevy::prelude::*;
    use simgrid::proto::{Input, PlayerSlot, ServerEvent, Tile};
    use simgrid::{FloatMove, GridPos, Health, PetRoster, PlayerSlotTag, ServerState};
    use tokio::sync::mpsc;

    use super::*;

    pub struct Town {
        pub app: App,
        inputs: mpsc::UnboundedSender<simgrid::SlotInput>,
        _heard: mpsc::UnboundedReceiver<ServerEvent>,
    }

    pub fn town(zombies: usize) -> Town {
        let (out, heard) = mpsc::unbounded_channel();
        let (inputs, rx) = mpsc::unbounded_channel();
        let state = ServerState::new(inputs.clone(), 7, Vec::new(), true, 4);
        let mut app = simgrid::build_app(
            out,
            rx,
            state.roster,
            7,
            world::config(),
            world::map(),
            world::registry(),
        );
        world::plugin(&mut app, zombies);
        Town {
            app,
            inputs,
            _heard: heard,
        }
    }

    impl Town {
        pub fn player(&mut self, x: i32, y: i32) -> Entity {
            let tile = Tile::new(x, y);
            self.app
                .world_mut()
                .spawn((
                    PlayerSlotTag(PlayerSlot(0)),
                    GridPos::at(tile),
                    FloatMove::at(tile),
                    simgrid::IntentBuffer::default(),
                    Health {
                        hp: 100,
                        max_hp: 100,
                    },
                    PetRoster::default(),
                ))
                .insert((
                    simgrid::Inventory::default(),
                    simgrid::Equipped::default(),
                    simgrid::CombatStats { attack: 7 },
                    simgrid::Defense(0),
                    simgrid::XpState { level: 1, xp: 0 },
                    simgrid::StatusEffects::default(),
                ))
                .id()
        }

        pub fn hp(&self, who: Entity) -> i32 {
            self.app.world().get::<Health>(who).unwrap().hp
        }

        pub fn send(&self, input: Input) {
            self.inputs.send((PlayerSlot(0), input)).unwrap();
        }

        pub fn run(&mut self, ticks: u32) {
            for _ in 0..ticks {
                self.app.update();
            }
        }
    }
}
