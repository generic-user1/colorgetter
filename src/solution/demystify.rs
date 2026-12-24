//! utilities for demystification of [PartialGameState]s into [KnownGameState](crate::gamestate::KnownGameState)s

use std::thread::{self, available_parallelism};

use crossbeam_channel::{self, Receiver};

use super::*;
use crate::{
    bottle::{Bottle, PartialBottle},
    colored_water::{ColoredWaterUnit, PartialColoredWaterUnit},
    gamestate::{GameState, PartialGameState}
};

/// Statistics regarding confidence in [try_demystify_next_step]'s result
#[derive(Default)]
pub struct DemystifyNextStepStats {
    /// The number of possible [Solution]s that were evaluated
    pub solutions_checked: usize,

    /// The smallest score found from any of the [Solution]s checked; i.e., the
    /// score of the returned [Solution]. Score is a somewhat arbitrary number
    /// that represents both the `pours_to_finish_estimate` of a [Solution] and how
    /// likely that [Solution] is to lead to a dead-end, and the lowest score is considered best.
    pub min_score: usize,

    /// An estimation of how likely it is that this [Solution] will lead to a dead-end
    /// as a number in the range 0.0 - 1.0 inclusive. A value of 0.0 indicates a 0% chance of
    /// an immediate dead-end, and a value of 1.0 indicates a 100% chance of an immediate dead-end.
    pub dead_end_chance: f64
}

struct RatedSolution<'a, const MAX_BCOUNT: usize, const B_MAX_CAP: usize> {
    pub solution_idx: usize,
    pub possible_solution: Solution<'a, PartialGameState<MAX_BCOUNT, B_MAX_CAP, false>>,
    pub score: usize,
    pub dead_end_chance: f64,
    pub resulting_state: PartialGameState<MAX_BCOUNT, B_MAX_CAP, true>
}

/// Try to find a [Solution] for the given [PartialGameState] that leads to revealing a new unknown color unit
/// while using a prediction technique to try and prevent dead-ends. Similar to [Solution::try_new], will return [None]
/// if no [Solution] can be found.
///
/// This returns the found [Solution] along with an instance of [DemystifyNextStepStats] so the level of confidence
/// in the answer can be communicated
pub fn try_demystify_next_step<'a, const MAX_BCOUNT: usize, const B_MAX_CAP: usize>(
    gamestate_to_solve: &'a PartialGameState<MAX_BCOUNT, B_MAX_CAP>
) -> Option<(
    Solution<'a, PartialGameState<MAX_BCOUNT, B_MAX_CAP>>,
    DemystifyNextStepStats
)> {
    const MAX_ORDERED_SOLUTIONS: usize = 100;
    const MAX_ORDERLESS_SOLUTIONS: usize = 1000;

    // generate up to `MAX_SOLUTIONS` solutions
    let possible_solutions = find_many_solutions(
        gamestate_to_solve,
        0,
        MAX_ORDERED_SOLUTIONS,
        MAX_ORDERLESS_SOLUTIONS
    );
    let solutions_checked = possible_solutions.len();

    // thread count is number of available hardware threads (defaulting to 4 if it can't be queried) or the number
    // of possible solutions, whichever is smaller.
    let thread_count = available_parallelism()
        .map(|c| c.get())
        .unwrap_or(4)
        .min(solutions_checked);

    // create a work channel (will send possible solutions to workers for evaluation)
    // and a result channel (will send scores for each solution from workers back to main thread)
    let (work_send, work_recv) = crossbeam_channel::unbounded();
    let (results_send, results_recv) = crossbeam_channel::unbounded();

    thread::scope(|s| {
        //spawn threads
        for _ in 0..thread_count {
            //type inference fails here for some reason so we have to specify the type of the
            //cloned work_recv explicitly
            let work_recv: Receiver<(usize, Solution<'_, PartialGameState<_, _, _>>)> =
                work_recv.clone();
            let results_send = results_send.clone();
            s.spawn(move || {
                //keep looping until the main thread hangs up; for each loop, evaluate the solution to assign it a score,
                //then send (idx, solution, score) back to the main thread
                while let Ok((solution_idx, possible_solution)) = work_recv.recv() {
                    let mut working_gs: PartialGameState<MAX_BCOUNT, B_MAX_CAP, true> =
                        gamestate_to_solve.clone().into();
                    for pour in possible_solution.get_pours() {
                        working_gs = pour.try_apply(&working_gs).unwrap()
                    }
                    let base_score = working_gs.pours_to_finish_estimate();

                    //increase the score by some amount proportional to how likely this state is to be a dead end
                    //the penalty is 0 if the success chance is 1.0, 1000 if the success chance is 0.0
                    let dead_end_chance = 1.0 - rate_success_chance(&working_gs, 4);
                    let penalty_score = base_score + ((1000.0 * dead_end_chance) as usize);

                    //apply a small bonus for solutions whose last poured color is also on top of one or more other bottles
                    //this is intended to be a tiebreaker for cases when multiple solutions would otherwise have equal scores
                    let last_poured_color =
                        possible_solution.get_pours().back().and_then(|last_pour| {
                            working_gs
                                .get_bottles()
                                .get(last_pour.dest_bottle_index)
                                .and_then(|b| b.get_top_color())
                                .filter(|p| *p != PartialColoredWaterUnit::UnknownColor)
                        });
                    let final_score = if last_poured_color.is_some() {
                        let mut matching_bottle_count = 0;
                        for bottle in working_gs.get_bottles() {
                            if bottle.get_top_color() == last_poured_color {
                                matching_bottle_count += 1;
                            }
                        }
                        //has to be 2 or more since it'll always be at least one;
                        //we determined what color to look at by looking at a bottle's top color
                        //and then didn't exclude that bottle when searching for matching colors
                        if matching_bottle_count >= 2 {
                            penalty_score.saturating_sub(matching_bottle_count - 1)
                        } else {
                            penalty_score
                        }
                    } else {
                        penalty_score
                    };

                    results_send
                        .send(RatedSolution {
                            solution_idx,
                            possible_solution,
                            score: final_score,
                            dead_end_chance,
                            resulting_state: working_gs
                        })
                        .expect("main thread hung up before expected");
                }
            });
        }

        //drop the main thread's copy of results_send; we only needed it for making
        //copies to give to the worker threads, so we don't need it anymore
        drop(results_send);

        //send all the possible solutions to the workers
        //include each solution's index so the workers can include the index when sending results back to us
        for (solution_idx, possible_solution) in possible_solutions.into_iter().enumerate() {
            work_send
                .send((solution_idx, possible_solution))
                .expect("worker threads hung up before expected");
        }
        //drop the main thread's sender to indicate to the workers that there's no more work to do
        drop(work_send);

        //collect results sent back by the workers
        let mut rated_solutions = Vec::with_capacity(solutions_checked);
        while let Ok(rated_solution) = results_recv.recv() {
            rated_solutions.push(rated_solution);
        }
        //sort results by solution index so their order is deterministic; if we didn't do this,
        //the precise order would be affected by thread timing variance and could be different from run to run
        rated_solutions.sort_by_key(|r| r.solution_idx);
        let solutions_checked = rated_solutions.len();
        let solution_to_use = shortest_with_path_to_best(rated_solutions);
        solution_to_use.map(|(solution, min_score)| {
            (
                solution.possible_solution,
                DemystifyNextStepStats {
                    solutions_checked,
                    min_score,
                    dead_end_chance: solution.dead_end_chance
                }
            )
        })
    })
}

/// Find the best scoring state out of all the solutions' resulting states, then pick the shortest solution
/// whose resulting state either _is_ that best scoring state, or has a path to that best scoring state.
/// Returns a 2-tuple `(picked_solution, best_seen_score)`
fn shortest_with_path_to_best<'a, const MAX_BCOUNT: usize, const B_MAX_CAP: usize>(
    mut solutions: Vec<RatedSolution<'a, MAX_BCOUNT, B_MAX_CAP>>
) -> Option<(RatedSolution<'a, MAX_BCOUNT, B_MAX_CAP>, usize)> {
    //find the best scoring solution
    let mut best_scoring_solution_idx = 0;
    for (idx, solution) in solutions.iter().enumerate() {
        match solutions.get(best_scoring_solution_idx) {
            Some(b) => {
                if solution.score < b.score {
                    best_scoring_solution_idx = idx;
                }
            }
            None => best_scoring_solution_idx = idx
        }
    }

    if best_scoring_solution_idx >= solutions.len() {
        //no best_scoring_solution found
        return None;
    }
    let best_scoring_solution = solutions.swap_remove(best_scoring_solution_idx);
    let best_score = best_scoring_solution.score;
    let best_resulting_state = best_scoring_solution.resulting_state.clone();
    let best_revealed_bottle_idx = revealed_bottle(&best_resulting_state).map(|(idx, _)| idx);

    //look through other solutions to see if we can find a shorter one where there still exists a path
    //from its resulting state to the best scoring solution's resulting state
    let mut solution_to_use = best_scoring_solution;
    for other_solution in solutions {
        //if this solution is longer than the current solution's length, we can skip it
        if other_solution.possible_solution.pours.len()
            >= solution_to_use.possible_solution.pours.len()
        {
            continue;
        }

        //If this solution does not reveal the same bottle as the current solution, we know up front
        //that there can't be a path from its state to the best state, so we can skip it.
        //Logically, all solutions should have a revealed bottle index but if they somehow don't, we skip it.
        let this_revealed_bottle_idx =
            revealed_bottle(&other_solution.resulting_state).map(|(idx, _)| idx);
        if this_revealed_bottle_idx.is_none()
            || this_revealed_bottle_idx != best_revealed_bottle_idx
        {
            continue;
        }

        //check if we can get from this solution's state to the best scoring solution's state
        if find_path_to_specific(&other_solution.resulting_state, &best_resulting_state, 0)
            .is_some()
        {
            solution_to_use = other_solution;
        }
    }
    Some((solution_to_use, best_score))
}

/// Returns the index of a bottle with a revealed unknown color, along with a reference to that bottle. If there are multiple, returns the lowest index. If there are no revealed unknown units, returns None.
fn revealed_bottle<const MAX_BCOUNT: usize, const B_MAX_CAP: usize, const ORDERLESS: bool>(
    gs: &PartialGameState<MAX_BCOUNT, B_MAX_CAP, ORDERLESS>
) -> Option<(usize, &PartialBottle<B_MAX_CAP>)> {
    for (idx, bottle) in gs.bottles.iter().enumerate() {
        if bottle.get_top_color() == Some(PartialColoredWaterUnit::UnknownColor) {
            return Some((idx, bottle));
        }
    }
    None
}

/// Rate how likely it is for some partial gamestate to be possible to progress from by replacing the top unknown unit with each color,
/// trying to find a solution, and counting how many possibilities resulted in a solvable state.
///
/// A return value of 1.0 indicates a 100% chance of progression from the given state, and a return value of 0.0 returns a 0% chance of progression
/// (i.e. a 100% chance for a dead-end)
/// Returns 1.0 for gamestates with no top unit that is unknown.
///
/// Does consider how likely each color is to appear
///
/// If, somehow, there are multiple bottles whose topmost units are unknown, only tests with the first occurring unit.
fn rate_success_chance<const MAX_BCOUNT: usize, const B_MAX_CAP: usize>(
    gamestate_to_rate: &PartialGameState<MAX_BCOUNT, B_MAX_CAP, true>,
    remaining_depth: usize
) -> f64 {
    let remaining_depth = remaining_depth.saturating_sub(1);
    //find the bottle with an unknown unit on top
    if let Some((bottle_idx, bottle)) = revealed_bottle(gamestate_to_rate) {
        //first, try to find a solution that doesn't involve the revealed bottle, since if one exists we can
        //just use that rather than finding a different solution for each possible color
        let mut without_revealed_gs = gamestate_to_rate.clone();
        let revealed_bottle = without_revealed_gs.bottles.remove(bottle_idx);
        let (found_without_revealed, mut sim_state) =
            if let Some(solution) = Solution::try_new(&without_revealed_gs, 0) {
                for pour in solution.take_pours() {
                    without_revealed_gs = pour
                        .try_apply(&without_revealed_gs)
                        .expect("invalid pour from solution");
                }
                without_revealed_gs
                    .bottles
                    .insert(bottle_idx, revealed_bottle)
                    .expect("failed to re-insert revealed bottle");
                (true, without_revealed_gs)
            } else {
                (false, gamestate_to_rate.clone())
            };

        //if there's no more depth and we've already found a solution, we can skip
        //simulating different color posibilities altogether
        if found_without_revealed && remaining_depth == 0 {
            return 1.0;
        }

        //calculate unknown counts, then start trying colors
        let unknown_counts = unknown_counts(gamestate_to_rate);
        let top_idx = bottle.get_top_content_idx().unwrap();

        //this will be the sum of the probabilities of any successful outcome
        let mut success_chance = 0.0;
        for (color, probability) in unknown_counts.iter_probabilities() {
            sim_state.bottles[bottle_idx]
                .try_set_color(top_idx, Some(PartialColoredWaterUnit::Color(color)))
                .unwrap();
            if found_without_revealed {
                //we don't need to find a different solution for each color because we already found one that doesn't involve
                //the revealed bottle and is therefore the same regardless of what color the revealed unit is.
                success_chance += probability * rate_success_chance(&sim_state, remaining_depth);
            } else {
                if let Some(solution) = Solution::try_new(&sim_state, 0) {
                    if remaining_depth == 0 {
                        success_chance += probability
                    } else {
                        let mut next_state = sim_state.clone();
                        for pour in solution.take_pours() {
                            next_state = pour
                                .try_apply(&next_state)
                                .expect("invalid pour from solution");
                        }
                        success_chance +=
                            probability * rate_success_chance(&next_state, remaining_depth);
                    }
                }
            }
        }

        //our result should be a number between 0.0 and 1.0, but imprecision may mean it's slightly out of bounds, so we clamp before returning
        success_chance.clamp(0.0, 1.0)
    } else {
        //we reach here if there was no bottle with an unknown unit on top, return 1.0 by default
        1.0
    }
}

/// A struct for tracking counts of different colors
struct ColorCounts([Option<usize>; ColoredWaterUnit::count()]);
impl ColorCounts {
    pub const fn new() -> Self {
        ColorCounts([None; ColoredWaterUnit::count()])
    }
    pub const fn get(&self, color: ColoredWaterUnit) -> Option<usize> {
        self.0[color as usize]
    }
    pub const fn contains(&self, color: ColoredWaterUnit) -> bool {
        self.get(color).is_some()
    }
    pub const fn set(&mut self, color: ColoredWaterUnit, new_count: usize) {
        self.0[color as usize] = Some(new_count)
    }
    /// Adds 1 to the color count of the specified `color` and returns the new count
    ///
    /// If the color was previously not present, its count is set to 1.
    pub const fn inc(&mut self, color: ColoredWaterUnit) -> usize {
        let new = match self.0[color as usize] {
            Some(prev) => prev + 1,
            None => 1
        };
        self.0[color as usize] = Some(new);
        new
    }
    /// Gets the total number of units
    pub const fn total(&self) -> usize {
        let mut idx = 0;
        let mut sum = 0;
        while idx < self.0.len() {
            sum += match self.0[idx] {
                Some(c) => c,
                None => 0
            };
            idx += 1;
        }
        sum
    }
    /// Iterator over all present counts as 2-tuples `(color, count)`
    pub fn iter_present(&self) -> impl Iterator<Item = (ColoredWaterUnit, usize)> {
        self.0.into_iter().enumerate().filter_map(|(idx, count)| {
            count.map(|c| (ColoredWaterUnit::try_from_index(idx).unwrap(), c))
        })
    }

    /// Iterator over all color probabilities, assuming that this ColorCounts represents the number of unknown units of each color
    ///
    /// If [ColorCounts::total] for this ColorCounts is zero, division by zero will occur.
    ///
    /// Returns probabilities only for present units with a nonzero count; probabilities will always be greater than 0.0
    ///
    /// Mathematically, all the values yielded by this iterator should add up to precisely 1.0, though floating-point imprecision
    /// means they may add up to slightly more or less than this.
    pub fn iter_probabilities(&self) -> impl Iterator<Item = (ColoredWaterUnit, f64)> {
        let total_units = self.total() as f64;
        self.iter_present().filter_map(move |(color, count)| {
            if count > 0 {
                Some((color, (count as f64) / total_units))
            } else {
                None
            }
        })
    }

    /// Iterator over all colors that are not present
    pub fn iter_absent(&self) -> impl Iterator<Item = ColoredWaterUnit> {
        self.0.into_iter().enumerate().filter_map(|(idx, count)| {
            if count.is_none() {
                Some(ColoredWaterUnit::try_from_index(idx).unwrap())
            } else {
                None
            }
        })
    }
}

/// Given a gamestate, determine what actual colors its unknown units must be based on
/// the number of known units of each color and the number of unknown units
///
/// Return value is a [HashMap] of [ColoredWaterUnit] keys to usize values where each value represents the number of unknown units that
/// must be that color.
///
/// Makes some assumptions about the gamestate:
///
/// - The maximum number of units for any given color is the same as the capacity of the largest bottle.
///   If bottles are of varying capacity, this means the estimations returned by this function will be incorrect in some way.
///   This could lead to panicking - this issue may be resolved in the future
///
/// - If there are enough unknown units that all units of any particular color are unknown, this function will make a guess
///   as to which color/colors are entirely unknown. This guess will probably be wrong, but the counts should still make sense.
fn unknown_counts<const MAX_BCOUNT: usize, const B_MAX_CAP: usize, const ORDERLESS: bool>(
    gs: &PartialGameState<MAX_BCOUNT, B_MAX_CAP, ORDERLESS>
) -> ColorCounts {
    //first, get color counts for known units, max capacity of the largest bottle,
    //and total number of unknown units
    let mut known_color_counts = ColorCounts::new();
    let mut largest_cap_seen = 0;
    let mut unknown_unit_count = 0_usize;
    for bottle in gs.bottles.iter() {
        if bottle.capacity() > largest_cap_seen {
            largest_cap_seen = bottle.capacity();
        }
        if let Some(top_idx) = bottle.get_top_content_idx() {
            for idx in 0..=top_idx {
                match bottle.sample_content_at(idx) {
                    Some(PartialColoredWaterUnit::Color(color)) => {
                        known_color_counts.inc(color);
                    }
                    Some(PartialColoredWaterUnit::UnknownColor) => {
                        unknown_unit_count += 1;
                    }
                    None => ()
                }
            }
        }
    }

    //now we will find the number of missing units for each color, assuming
    //that there should be `largest_cap_seen` units of each color
    let mut assumed_unknown_counts = ColorCounts::new();
    for (color, known_count) in known_color_counts.iter_present() {
        if known_count >= largest_cap_seen {
            assumed_unknown_counts.set(color, 0);
        } else {
            assumed_unknown_counts.set(color, largest_cap_seen - known_count);
        }
    }
    //it's possible there are colors entirely hidden - we check for this by comparing the sum of assumed_unknown_counts' values
    //to the total number of unknown units observed, and adding new colors until we meet the number of unknown units
    for possible_color in known_color_counts.iter_absent() {
        if assumed_unknown_counts.total() >= unknown_unit_count {
            break;
        } else if !assumed_unknown_counts.contains(possible_color) {
            assumed_unknown_counts.set(possible_color, largest_cap_seen);
        }
    }

    //double check that our values line up
    assert_eq!(
        assumed_unknown_counts.total(),
        unknown_unit_count,
        "assumed unknown counts didn't sum to actual unknown count"
    );
    assumed_unknown_counts
}
