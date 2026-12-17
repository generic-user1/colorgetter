//! Implementation for the state of an entire game and operations that can be performed on it

mod known_gamestate;
pub use known_gamestate::KnownGameState;

mod partial_gamestate;
pub use partial_gamestate::{
    PartialGameState, PseudoPartialGameState, PseudoPartialGameStateError
};

mod gamestate_trait;
pub use gamestate_trait::{GameState, SolvableGameState};

mod pour_def;
pub use pour_def::{Pour, PourError, ValidPour, ValidPourIter};

mod load_gamestate;
pub use load_gamestate::{
    load_gamestate_from_file, load_partial_gamestate_from_file, GameStateLoadError
};

#[cfg(feature = "generation")]
mod generate;
#[cfg(feature = "generation")]
pub use generate::{
    generate_several_states, generate_state, generate_state_unverified, GenerationParams
};

#[cfg(test)]
mod pour_tests;
