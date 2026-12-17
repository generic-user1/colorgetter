use std::path::PathBuf;

use clap::{Parser, Subcommand};
#[cfg(feature = "generation")]
use colorgetter::gamestate::{generate_several_states, GenerationParams};
use colorgetter::{
    gamestate::{load_partial_gamestate_from_file, GameStateLoadError},
    ui::{Ui, UiCreationError, UiRunError}
};

mod demystification_test;
use demystification_test::demystification_test;
use glob::glob;

fn main() -> Result<(), AppError> {
    let args = Args::parse();
    match args.action.unwrap_or_default() {
        Action::Solve {
            gamestate_file,
            save_demystified
        } => solve(gamestate_file, save_demystified),
        Action::TestDemystification {
            gamestate_file,
            verbose,
            num_repeats
        } => test_demystification(gamestate_file, num_repeats, verbose),
        #[cfg(feature = "generation")]
        Action::Generate {
            out_directory,
            num_states,
            verbose
        } => generate_gamestates(out_directory, num_states, verbose)
    }
}

/// Run the solver Ui
fn solve(gamestate_file_path: Option<PathBuf>, save_demystified: bool) -> Result<(), AppError> {
    let ui = Ui::try_new()?;

    let initial_game_state = if let Some(game_state_file_path) = gamestate_file_path {
        Some(load_partial_gamestate_from_file(&game_state_file_path)?)
    } else {
        None
    };

    let pgs = ui.setup_menu_loop::<15, 15>(initial_game_state)?;

    if let Ok(gs) = pgs.clone().try_into() {
        //if the gamestate can directly convert to known, use the solution finding loop with messages for known gamestates
        if let Some(solution) = ui.solution_finding_loop(&gs)? {
            ui.solution_viewer_loop(&solution)?;
        }
    } else {
        //if the gamestate can't convert to known, demystify it first, then use solution finding loop with messages for demystified gamestates
        let demystified = ui.demystifier_loop(pgs)?;
        if save_demystified {
            ui.save_demystified(&demystified)?;
        }
        let solution = ui.demystified_result_solution_finding_loop(&demystified)?;
        if let Some(solution) = solution {
            ui.solution_viewer_loop(&solution)?;
        }
    }
    Ok(())
}

/// Run the demystification test
fn test_demystification(
    gamestate_paths: Vec<PathBuf>,
    num_repeats: usize,
    verbose: bool
) -> Result<(), AppError> {
    //for all paths, check if they contain the glob operator and expand them if they do
    let mut expanded_gamestate_files = Vec::new();
    for unprocessed_path in gamestate_paths {
        if let Some(as_str) = unprocessed_path.to_str() {
            for processed_path in glob(as_str).unwrap().filter_map(Result::ok) {
                expanded_gamestate_files.push(processed_path);
            }
        } else {
            expanded_gamestate_files.push(unprocessed_path);
        }
    }
    demystification_test(&expanded_gamestate_files, num_repeats, verbose)
}

/// Reasons generation of gamestates may fail
#[derive(Debug)]
enum GenerationError {
    /// Couldn't write file/other IO error related to file interaction
    /// Note that this does not include IO errors related to console interaction
    #[allow(dead_code)]
    IOError(std::io::Error),

    /// Couldn't serialize to json
    #[allow(dead_code)]
    SerializationError(serde_json::Error)
}

/// Generate a series of gamestates
#[cfg(feature = "generation")]
fn generate_gamestates(
    out_directory: PathBuf,
    num_states: usize,
    verbose: bool
) -> Result<(), AppError> {
    let mut rng = rand::rng();

    let states =
        generate_several_states::<15, 15, _>(&mut rng, GenerationParams::default(), num_states);
    println!(
        "Generated {} state(s) ({} less than desired)",
        states.len(),
        num_states - states.len()
    );
    let actual_num_states = states.len();
    let mut total_solution_len = 0;
    for (state_idx, (state, solution_len)) in states.into_iter().enumerate() {
        let state_num = state_idx + 1;
        if verbose {
            println!(
                "State number {:04}: solved in {} pour(s)",
                state_num, solution_len
            );
        }
        total_solution_len += solution_len;
        let state_file_name = format!("generated_gamestate_{:04}.json", state_num);
        let state_file_path = out_directory.join(state_file_name);
        let outfile = std::fs::File::create(&state_file_path).map_err(GenerationError::IOError)?;
        serde_json::to_writer(outfile, &state).map_err(GenerationError::SerializationError)?;
    }
    if verbose {
        println!(
            "Average solution length: {:.2} pour(s)",
            (total_solution_len as f64) / (actual_num_states as f64)
        )
    }
    Ok(())
}

#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[command(subcommand)]
    action: Option<Action>
}

#[derive(Subcommand, Clone)]
enum Action {
    /// Solve a given game state
    Solve {
        /// Path to a saved game state to solve. The game state may have a mix of known and unknown colors.
        /// The game state editor will be initialized to this state if it is provided. If not provided,
        /// the editor will be initialized to an empty state.
        #[arg(short, long, value_name = "FILE_PATH")]
        gamestate_file: Option<PathBuf>,

        /// Whether to save a copy of the initial gamestate after demystifying.
        /// If this is present, a save dialog will be shown immediately after demystifying,
        /// but before the actual solution is found and run.
        ///
        /// This will likely be removed as an option in the future.
        #[arg(short, long)]
        save_demystified: bool
    },

    /// Test and print statistics about demystification
    TestDemystification {
        /// Path to a saved game state to test demystification with.
        /// The game state must only have known colors.
        /// The state that gets demystified will be this state with all colors
        /// not on top of their respective bottles set to unknown.
        ///
        /// You can specify multiple saved game states to test in sequence if desired, but
        /// at least one game state is required
        ///
        /// As a convinience, you can also specify multiple game states to test in sequence using the glob operator '*'.
        #[arg(short, long, value_name = "FILE_PATH", required = true)]
        gamestate_file: Vec<PathBuf>,

        /// Whether to print information about demystification test as each test is running
        /// or only the summary after each test finishes.
        #[arg(short, long)]
        verbose: bool,

        /// Number of times to repeat the demystification test with the same state.
        /// If less than 1, will be interpreted as 1.
        #[arg(short, long, default_value_t = 1)]
        num_repeats: usize
    },

    /// Generate and save some number of gamestates
    #[cfg(feature = "generation")]
    Generate {
        /// Path to a directory where generated states will be saved.
        #[arg(short, long, required = true)]
        out_directory: PathBuf,

        /// Number of states to generate
        #[arg(short, long, default_value_t = 10)]
        num_states: usize,

        /// Whether to print extra information about generated states
        #[arg(short, long)]
        verbose: bool
    }
}
impl Default for Action {
    fn default() -> Self {
        Action::Solve {
            gamestate_file: None,
            save_demystified: false
        }
    }
}

/// Reasons the application may fail with an error
#[derive(Debug)]
enum AppError {
    /// Demystification testing was requested, but provided file had a [PartialGameState](colorgetter::gamestate::PartialGameState)
    #[allow(dead_code)]
    GameStateHadUnknownUnits,

    /// An initial [PartialGameState](colorgetter::gamestate::PartialGameState) file was provided, but couldn't be loaded
    #[allow(dead_code)]
    GameStateLoad(GameStateLoadError),

    /// Encountered a [UiCreationError] while creating the [Ui]
    #[allow(dead_code)]
    UiCreation(UiCreationError),

    /// Encountered a [UiRunError] while running some portion of the [Ui]
    #[allow(dead_code)]
    UiRun(UiRunError),

    /// Encountered a [GenerationError] while generating gamestates
    #[allow(dead_code)]
    GenerationError(GenerationError)
}

impl From<GameStateLoadError> for AppError {
    fn from(value: GameStateLoadError) -> Self {
        Self::GameStateLoad(value)
    }
}
impl From<UiCreationError> for AppError {
    fn from(value: UiCreationError) -> Self {
        Self::UiCreation(value)
    }
}
impl From<UiRunError> for AppError {
    fn from(value: UiRunError) -> Self {
        Self::UiRun(value)
    }
}
impl From<GenerationError> for AppError {
    fn from(value: GenerationError) -> Self {
        Self::GenerationError(value)
    }
}
