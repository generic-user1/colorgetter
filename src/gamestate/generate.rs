//! Utilities for generating randomized gamestates

use std::{num::NonZeroUsize, ops::RangeInclusive};

use rand::{seq::SliceRandom, RngExt};

use crate::{
    bottle::{Bottle, KnownBottle},
    colored_water::ColoredWaterIter,
    gamestate::KnownGameState,
    solution::Solution
};

/// Parameters for gamestate generation
#[derive(Debug, Clone)]
pub struct GenerationParams {
    /// The range to pick from when deciding how many initially full bottles there will be
    ///
    /// During generation, the number of initially empty bottles is picked first, and then the number
    /// of initially full bottles is picked such that it falls within this range but, when summed with the initially empty count,
    /// does not exceed `MAX_BCOUNT`. In practice, this means that the upper bound to how many initially full bottles can be generated
    /// *may* be less than the upper bound of this range. Generation will panic if the lower bound of this range is still too high
    /// to fit within `MAX_BCOUNT` after adding the selected initially empty count.
    ///
    /// Additionally, generation refuses to have multiple bottles' worth of any individual color, and there are only 12 distinct colors.
    /// This means generation will never pick an initially full bottle count greater than 12 - if the upper bound of this range
    /// is greater than 12, it's effectively clamped down to 12. This will lead generation to panic if the minimum bound is greater than 12.
    ///
    /// Defaults to `4..=12`
    pub initially_full_bottle_count_range: RangeInclusive<usize>,

    /// The range to pick from when deciding how many initially empty bottles there will be
    ///
    /// Keep in mind that the number of initially empty bottles being too large will cause the number of initially
    /// full bottles to be reduced below the desired range. You probably want this to be a relatively small range.
    ///
    /// Defaults to `2..=2`
    pub initially_empty_bottle_count_range: RangeInclusive<usize>,

    /// The range to pick from when deciding how large each bottle should be
    ///
    /// Note that generation will pick one size, then make every bottle that size;
    /// it's not possible for different bottles in the same state to have different sizes.
    ///
    /// Generation will never select a bottle size that exceeds `B_MAX_CAP`; if the maximum bound
    /// of this range exeeds `B_MAX_CAP`, then `B_MAX_CAP` is used as the upper bound instead.
    /// If the minimum bound of this range is greater than `B_MAX_CAP`, generation will panic.
    ///
    /// Defaults to `4..=4`
    pub bottle_size_range: RangeInclusive<NonZeroUsize>
}
impl Default for GenerationParams {
    fn default() -> Self {
        Self {
            initially_full_bottle_count_range: 4..=12,
            initially_empty_bottle_count_range: 2..=2,
            bottle_size_range: NonZeroUsize::new(4).unwrap()..=NonZeroUsize::new(4).unwrap()
        }
    }
}

/// Generates several [KnownGameState]s according to the given [GenerationParams]
///
/// See [GenerationParams] for details on the options available and how they interact with each other.
///
/// This guarantees every output state is solvable by first generating `state_count` states, then checking each
/// to see if a solution can be found. Any unsolvable states are removed before being returned.
///
/// This means that it's possible for the return value to be arbitrarily shorter than `state_count`, and even possible
/// for the return value to be entirely empty if every generated state was unsolvable. However, if the [GenerationParams]
/// allow for solvable states, it's likely that the returned number of states will be close to `state_count`.
/// The returned number of states will never exceed `state_count`.
///
/// Note that this tests generated states for solvability in parallel, making it faster for higher numbers of states
/// than calling [generate_state] in a loop, but potentially slower for generating lower numbers of states (and with higher memory usage)
///
/// Each item in the return value is a 2-tuple `(generated_state, solution_length)`
pub fn generate_several_states<const MAX_BCOUNT: usize, const B_MAX_CAP: usize, RngT: RngExt>(
    rng: &mut RngT,
    gen_params: GenerationParams,
    state_count: usize
) -> Vec<(KnownGameState<MAX_BCOUNT, B_MAX_CAP>, usize)> {
    // thread count is number of available hardware threads (defaulting to 4 if it can't be queried) or the number
    // of states, whichever is smaller
    let thread_count = std::thread::available_parallelism()
        .map(|c| c.get())
        .unwrap_or(4)
        .min(state_count);

    let mut unverified_states = Vec::with_capacity(state_count);
    for _ in 0..state_count {
        unverified_states.push(generate_state_unverified(rng, gen_params.clone()));
    }

    // create a work channel and a result channel
    let (work_send, work_recv) = crossbeam_channel::unbounded();
    let (results_send, results_recv) = crossbeam_channel::unbounded();

    std::thread::scope(|s| {
        //spawn threads
        for _ in 0..thread_count {
            let work_recv = work_recv.clone();
            let results_send = results_send.clone();
            s.spawn(move || {
                //keep looping until the main thread hangs up; for each loop, try to find a solution to the given state.
                //if one is found, send the index of that state and the solution length back; if no solution is found, send nothing
                while let Ok((state_idx, state)) = work_recv.recv() {
                    if let Some(s) = Solution::try_new(state, 0) {
                        results_send
                            .send((state_idx, s.take_pours().len()))
                            .expect("main thread hung up before expected");
                    }
                }
            });
        }

        //drop the main thread's copy of results_send
        drop(results_send);

        //send all the states with their indexes to the workers
        for (state_idx, state) in unverified_states.iter().enumerate() {
            work_send
                .send((state_idx, state))
                .expect("worker threads hung up before expected");
        }
        //drop the main thread's sender to indicate to the workers that there's no more work to do
        drop(work_send);

        //collect the results of the workers; for each solvable state idx they send back,
        //put that state along with its solution length into this verified states vec
        let mut verified_states = Vec::with_capacity(state_count);
        while let Ok((idx, solution_length)) = results_recv.recv() {
            let verified_state = unverified_states.get(idx).unwrap().clone();
            verified_states.push((verified_state, solution_length));
        }
        verified_states
    })
}

/// Generates a single [KnownGameState] according to the given [GenerationParams]
///
/// See [GenerationParams] for details on the options available and how they interact with each other.
///
/// This guarantees the output is solvable by first generating an unverified state and then checking to find a solution.
/// If no solution can be found, tries again with the same generation params.
///
/// `attempt_limit` sets the maximum number of attempts before giving up and returning [None]. If set to 0,
/// will continue attempting to generate a solvable state with no limit, potentially trying forever.
///
/// If a solution can be found, returns a 2-tuple `(generated_state, solution_length)`
pub fn generate_state<const MAX_BCOUNT: usize, const B_MAX_CAP: usize, RngT: RngExt>(
    rng: &mut RngT,
    gen_params: GenerationParams,
    attempt_limit: usize
) -> Option<(KnownGameState<MAX_BCOUNT, B_MAX_CAP>, usize)> {
    match attempt_limit {
        0 => loop {
            let state = generate_state_unverified(rng, gen_params.clone());
            if let Some(s) = Solution::try_new(&state, 0) {
                let solution_len = s.take_pours().len();
                break Some((state, solution_len));
            }
        },
        1 => {
            //no need to clone gen_params since we're only trying once
            let state = generate_state_unverified(rng, gen_params);
            Solution::try_new(&state, 0)
                .map(|s| s.take_pours().len())
                .map(|s_len| (state, s_len))
        }
        attempt_limit => {
            for _ in 0..attempt_limit {
                let state = generate_state_unverified(rng, gen_params.clone());
                if let Some(s) = Solution::try_new(&state, 0) {
                    let solution_len = s.take_pours().len();
                    return Some((state, solution_len));
                }
            }
            None
        }
    }
}

/// Generates a single [KnownGameState] according to the given [GenerationParams]
///
/// See [GenerationParams] for details on the options available and how they interact with each other.
///
/// This will generate a state relatively quickly but its output is not guaranteed to be solvable.
/// See [generate_state] for an alternative that ensures its output is solvable.
pub fn generate_state_unverified<const MAX_BCOUNT: usize, const B_MAX_CAP: usize, RngT: RngExt>(
    rng: &mut RngT,
    gen_params: GenerationParams
) -> KnownGameState<MAX_BCOUNT, B_MAX_CAP> {
    //decide what our counts should be
    let (initially_empty_count, initially_full_count, bottle_size) =
        decide_numbers::<MAX_BCOUNT, B_MAX_CAP, RngT>(rng, gen_params);

    //create a vec of all the initial units
    let mut units = Vec::with_capacity(initially_full_count * bottle_size);
    let mut color_iter = ColoredWaterIter(None);
    for _ in 0..initially_full_count {
        let color = color_iter
            .next()
            .expect("ran out of unique colors when generating full bottles");
        for _ in 0..bottle_size {
            units.push(color);
        }
    }
    //randomize the order of units
    units.shuffle(rng);

    let mut bottles = heapless::Vec::new();

    //add the initially full bottles by, for each bottle, picking the last `bottle_size` units off
    //the end of the vec of initial units
    for _ in 0..initially_full_count {
        let mut bottle =
            KnownBottle::try_new(bottle_size).expect("bottle size was greater than B_MAX_CAP");
        for idx in 0..bottle_size {
            let color = units
                .pop()
                .expect("ran out of units while adding initially full bottles");
            bottle
                .try_set_color(idx, Some(color.into()))
                .expect("failed to set color in initally full bottle")
        }
        bottles
            .push(bottle)
            .expect("ran out of capacity when adding initially full bottles");
    }

    //add the initially empty bottles
    for _ in 0..initially_empty_count {
        let bottle =
            KnownBottle::try_new(bottle_size).expect("bottle size was greater than B_MAX_CAP");
        bottles
            .push(bottle)
            .expect("ran out of capacity when adding initially empty bottles");
    }

    KnownGameState { bottles }
}

/// Decides what the initially full count, initially empty count, and bottle size should be.
///
/// Return value is `(init_full, init_empty, bottle_size)`
///
/// This function is responsible not only for selecting these values, but also for ensuring they're a valid combination
/// for the given `MAX_BCOUNT` and `B_MAX_CAP`, and giving decent panic messages if the generation parameters weren't valid in some way.
fn decide_numbers<const MAX_BCOUNT: usize, const B_MAX_CAP: usize, RngT: RngExt>(
    rng: &mut RngT,
    gen_params: GenerationParams
) -> (usize, usize, usize) {
    const MAX_NUMBER_OF_COLORS: usize = 12;

    //we don't *need* to check this seperately as we'd end up panicking later due to the check that max_initially_full_count isn't less than the
    //range start, but we do it seperately anyway so that the error message is more helpful
    if *gen_params.initially_full_bottle_count_range.start() > MAX_NUMBER_OF_COLORS {
        panic!("minimum number of initially full bottles exceeds {}, the absolute maximum number of initially full bottles allowed",MAX_NUMBER_OF_COLORS);
    }

    let initially_empty_count = rng.random_range(gen_params.initially_empty_bottle_count_range);

    let max_initially_full_count = MAX_BCOUNT
        .checked_sub(initially_empty_count)
        .expect(
            "number of bottles required exceeds MAX_BCOUNT (initially_empty_count > MAX_BCOUNT)"
        )
        .min(MAX_NUMBER_OF_COLORS);

    //if needed, cap the full bottle range so that the total number of bottles doesn't exceed MAX_BCOUNT or the absolute maximum of 12.
    let initially_full_count_range = if *gen_params.initially_full_bottle_count_range.end()
        <= max_initially_full_count
    {
        gen_params.initially_full_bottle_count_range
    } else {
        //ensure that our computed max count is not less than the given min count
        if max_initially_full_count < *gen_params.initially_full_bottle_count_range.start() {
            panic!("number of bottles required exceeds MAX_BCOUNT (initially_empty_count + initially_full_count_range.start() > MAX_BCOUNT)");
        } else {
            *gen_params.initially_full_bottle_count_range.start()..=max_initially_full_count
        }
    };
    let initially_full_count = rng.random_range(initially_full_count_range);

    //convert bottle size range from a range of NonZeroUsize (which we want to take as input to ensure the range doesn't contain zero)
    //to a range of plain usize (which we need in order to use it with RngExt::random_range, since random_range doesn't work with NonZeroUsize)
    let bottle_size_range: RangeInclusive<usize> = (*gen_params.bottle_size_range.start()).into()
        ..=(*gen_params.bottle_size_range.end()).into();

    //if needed, cap bottle size range so it doesn't exceed B_MAX_CAP
    let bottle_size_range = if *bottle_size_range.end() < B_MAX_CAP {
        bottle_size_range
    } else {
        if B_MAX_CAP < *bottle_size_range.start() {
            panic!("minimum bottle size exceeded B_MAX_CAP");
        } else {
            *bottle_size_range.start()..=B_MAX_CAP
        }
    };
    let bottle_size = rng.random_range(bottle_size_range);

    (initially_empty_count, initially_full_count, bottle_size)
}
