use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use terri_core::clock::SimClock;
use terri_core::{
    Agent, Blocked, Eating, Habituation, IntentQueue, NeedId, Needs, ObjectFacing, Path,
    Personality, Position, Relationships, Reserved, Restless, SimId, SimRng, SmartObject,
    Socialising, Target, TileDistanceField, TileGrid,
};

#[cfg(test)]
use super::advertise::score_advertisement;
use super::advertise::{benefit_scale, scaled_delta};

#[cfg(test)]
thread_local! {
    static PATH_SEARCH_COUNTS: std::cell::Cell<(usize, usize)> = const {
        std::cell::Cell::new((0, 0))
    };
}

fn build_distance_field(grid: &TileGrid, from: (i32, i32)) -> Option<TileDistanceField> {
    #[cfg(test)]
    PATH_SEARCH_COUNTS.with(|counts| {
        let (fields, paths) = counts.get();
        counts.set((fields + 1, paths));
    });
    grid.distance_field(from)
}

fn chain_travel(chain: &terri_data::CompiledChain, role_positions: &[Vec<(f32, f32)>]) -> f32 {
    chain
        .steps
        .windows(2)
        .map(|pair| {
            role_positions[pair[0].role as usize]
                .iter()
                .flat_map(|(ax, ay)| {
                    role_positions[pair[1].role as usize]
                        .iter()
                        .map(move |(bx, by)| (ax - bx).abs() + (ay - by).abs())
                })
                .fold(f32::INFINITY, f32::min)
        })
        .filter(|distance| distance.is_finite())
        .sum()
}

fn reconstruct_winning_path(
    grid: &TileGrid,
    from: (i32, i32),
    route: Route,
) -> Option<Vec<(i32, i32)>> {
    #[cfg(test)]
    PATH_SEARCH_COUNTS.with(|counts| {
        let (fields, paths) = counts.get();
        counts.set((fields, paths + 1));
    });
    route.path(grid, from)
}

#[cfg(test)]
fn reset_path_search_counts() {
    PATH_SEARCH_COUNTS.with(|counts| counts.set((0, 0)));
}

#[cfg(test)]
fn path_search_counts() -> (usize, usize) {
    PATH_SEARCH_COUNTS.with(std::cell::Cell::get)
}
use crate::beds::navigation::{Access, Route};
use crate::Content;

/// Both admission systems read the same ownership inputs before recording local claims.
#[derive(SystemParam)]
pub struct BedState<'w, 's> {
    pub(super) assignments: Res<'w, crate::beds::BedAssignments>,
    content: Res<'w, Content>,
    episodes: Res<'w, crate::social_episode::SocialEpisodes>,
    pub(super) requests: Res<'w, crate::social_episode::requests::ConversationRequests>,
    family: Option<Res<'w, terri_core::layout::FamilyTies>>,
    seat_claims: Query<'w, 's, (Entity, &'static crate::seating::PhysicalClaim)>,
    definitions: Query<'w, 's, &'static SmartObject>,
    recipe_orders: Query<'w, 's, &'static crate::recipe_actions::RecipeOrder>,
    journeys: Query<'w, 's, (Entity, &'static crate::reading::ReadingJourney)>,
    places: Option<Res<'w, terri_core::save::SavedDining>>,
    objects: Query<'w, 's, Entity, With<SmartObject>>,
    targets: Query<
        'w,
        's,
        (
            Entity,
            &'static Target,
            Option<&'static terri_core::SleepPlace>,
            Has<Agent>,
        ),
    >,
    reservations: Query<'w, 's, Entity, With<Reserved>>,
    identities: Query<'w, 's, &'static SimId>,
    served_orders: Query<'w, 's, &'static crate::player_actions::ServedOrder>,
    pub(super) pools: Query<'w, 's, (Entity, &'static crate::pool::PoolEpisode)>,
    front_orders: Query<'w, 's, &'static crate::player_actions::FrontOrder>,
    talks: Query<'w, 's, &'static Socialising>,
    meal_orders: Query<'w, 's, &'static crate::player_actions::DirectedMealOrder>,
    card_games: Option<Res<'w, crate::card_games::CardGames>>,
    gatherings: Option<Res<'w, crate::gatherings::Gatherings>>,
    agent_sims: Query<'w, 's, (Entity, &'static SimId), With<Agent>>,
}

impl BedState<'_, '_> {
    pub(super) fn owns_incoming(&self, owner: Entity, recipient: Entity) -> bool {
        self.episodes.rendezvous.get(&recipient) == Some(&owner)
    }
    pub(super) fn social_admission(&self, owner: Entity) -> Option<bool> {
        self.episodes.executions.get(&owner).map(|e| e.admitted)
    }
    fn protected_incoming(&self, recipient: Entity) -> bool {
        self.episodes
            .incoming
            .get(&recipient)
            .is_some_and(|owner| self.episodes.executions.contains_key(owner))
    }
    pub(super) fn occupancy(&self) -> crate::beds::Occupancy {
        let mut result = crate::beds::Occupancy::new(
            self.targets.iter().map(|(owner, target, place, agent)| {
                (owner, *target, place.copied().filter(|_| agent))
            }),
            self.reservations.iter(),
        );
        result.historical_endpoints(terri_data::is_pre_books_pack(self.content.0));
        for (owner, episode) in self.pools.iter() {
            if !episode.uses_ladder() {
                continue;
            }
            result.claim_endpoint(crate::seating::EndpointUse {
                owner,
                endpoint: episode.approach,
                kind: crate::seating::UseKind::Standing,
            });
        }
        for (owner, claim) in self.seat_claims.iter() {
            if let Ok(definition) = self.definitions.get(claim.furniture) {
                if let Some(ordinal) = self
                    .content
                    .0
                    .object(definition.0)
                    .seats
                    .iter()
                    .position(|s| s.id == claim.seat)
                {
                    result.physical_seat_claim(owner, claim.furniture, ordinal as u16, claim.all);
                }
            }
        }
        for (owner, j) in self.journeys.iter() {
            for endpoint in crate::reading::endpoints(owner, j) {
                result.claim_endpoint(endpoint);
            }
        }
        for place in self
            .places
            .as_ref()
            .map_or_else(Vec::new, |state| state.diners.clone())
        {
            if let Some((owner, target, _, _)) =
                self.targets.iter().find(|(owner, target, _, agent)| {
                    *agent
                        && owner.index_u32() == place.person
                        && target.object.index_u32() == place.station
                })
            {
                let kind = if target.interaction == crate::systems::chain::CHAIN_STEP {
                    Some(crate::seating::UseKind::Meal)
                } else {
                    self.definitions
                        .get(target.object)
                        .ok()
                        .and_then(|object| {
                            crate::seating::seated_activity(
                                self.content.0,
                                object.0,
                                target.interaction,
                            )
                        })
                        .map(|_| crate::seating::media_endpoint_kind(&place))
                };
                if let Some(kind) = kind {
                    result.claim_endpoint(crate::seating::EndpointUse {
                        owner,
                        endpoint: place.endpoint,
                        kind,
                    });
                }
            }
            if let Some(chair) = place.chair {
                if let Some((owner, _, _, _)) =
                    self.targets.iter().find(|(owner, target, _, agent)| {
                        *agent
                            && owner.index_u32() == place.person
                            && target.object.index_u32() == place.station
                    })
                {
                    if let Some(object) = self.objects.iter().find(|e| e.index_u32() == chair) {
                        if terri_data::is_pre_books_pack(self.content.0)
                            && self.seat_claims.get(owner).is_err()
                        {
                            result.physical_claim(owner, object);
                        }
                    }
                }
            }
        }
        if let Some(card_games) = &self.card_games {
            for (sim, chair_id, endpoint) in card_games.active_claims() {
                let owner = self
                    .agent_sims
                    .iter()
                    .find(|(_, id)| **id == sim)
                    .map(|(e, _)| e);
                let chair = self.objects.iter().find(|e| e.index_u32() == chair_id);
                if let (Some(owner), Some(chair)) = (owner, chair) {
                    result.physical_seat_claim(owner, chair, 0, true);
                    result.claim_endpoint(crate::seating::EndpointUse {
                        owner,
                        endpoint,
                        kind: crate::seating::UseKind::TableSeat,
                    });
                }
            }
        }
        if let Some(gatherings) = &self.gatherings {
            for diner in &gatherings.runtime.diners {
                let Some(owner) = self
                    .agent_sims
                    .iter()
                    .find(|(_, id)| **id == diner.sim)
                    .map(|(e, _)| e)
                else {
                    continue;
                };
                if let Some(chair) = diner
                    .chair
                    .and_then(|id| self.objects.iter().find(|e| e.index_u32() == id))
                {
                    result.physical_seat_claim(owner, chair, 0, true);
                    result.claim_endpoint(crate::seating::EndpointUse {
                        owner,
                        endpoint: diner.endpoint,
                        kind: crate::seating::UseKind::Meal,
                    });
                } else {
                    result.claim_endpoint(crate::seating::EndpointUse {
                        owner,
                        endpoint: diner.endpoint,
                        kind: crate::seating::UseKind::Standing,
                    });
                }
            }
        }
        result
    }

    fn physical_places(
        &self,
        positions: &Query<(&Position, Option<&Path>), With<Agent>>,
    ) -> Vec<terri_core::save::SavedDiner> {
        let result = self
            .places
            .as_ref()
            .map_or_else(Vec::new, |s| s.diners.clone());
        crate::seating::with_endpoints(
            result,
            self.targets.iter().filter_map(|(owner, target, _, agent)| {
                if !agent || self.objects.get(target.object).is_err() {
                    return None;
                }
                let (position, path) = positions.get(owner).ok()?;
                Some((
                    owner,
                    *target,
                    path.and_then(|p| p.steps.last().copied())
                        .unwrap_or((position.x.round() as i32, position.y.round() as i32)),
                ))
            }),
        )
    }
}

/// A standalone softmax sampler with no caller outside its own
/// `sampler_tests` module. Live selection does not use it: [`select_action`]
/// always pushes a wander candidate after its object, social and waiting
/// candidates, weighs them through
/// `critical_choices::critical_choice_probabilities`, and draws with
/// `autonomy::sample`. `critical_choice_probabilities` hands the
/// candidates to `autonomy::grouped_probabilities`, which normalizes
/// interactions per target and reserves at least one bucket for every
/// positive probability. When `tuning.autonomy` is set, a need is critical
/// and only some candidates relieve it, `critical_choice_probabilities`
/// instead weighs the relieving candidates against the rest with
/// `autonomy::probabilities`, caps the rest's share at the `[autonomy]`
/// limits, and then weighs each group with
/// `autonomy::grouped_probabilities`. The rest of this comment describes
/// `sample_softmax`, not how housemates choose, except where it names live
/// selection.
///
/// Picks one candidate at random, weighted by `exp(score / temperature)`
/// - the softmax of [D-2].
///
/// **Low temperature approaches argmax; high temperature approaches
/// uniform.** That is the whole knob: a designer slides
/// `choice_temperature` from "always the most urgent thing" to "barely
/// cares" without a rebuild. What it buys is that urgency raises the
/// PROBABILITY a need is served next without making it certain, which is
/// the difference between a sim and a robot working down a priority list.
///
/// # Three properties that are correctness rather than style
///
/// **The maximum score is subtracted before exponentiating.** `exp` of a
/// large score overflows to infinity, infinity divided by infinity is
/// `NaN`, and `NaN` loses every comparison - so an affected sim would
/// stop choosing anything forever, with no panic and no log. Subtracting
/// the maximum is mathematically identity: every weight is scaled by the
/// same `exp(-max/T)`, which cancels in the normalisation. It is what
/// `a_large_score_does_not_overflow_to_nan` pins, and that test is not
/// decoration - it fails on the unshifted version.
///
/// **The caller's order is the bucket order.** Weights are laid end to
/// end and a single draw picks the interval it lands in, so which
/// candidate sits in `[0, p_0)` and which in `[p_0, p_0 + p_1)` is
/// decided entirely by the order of `scores`. Two runs that disagree
/// about that order disagree about the outcome for the same draw. Every
/// caller therefore has to hand candidates over in an order that is a
/// function of the world's state and not of its archetype layout. Live
/// selection has the same property through `autonomy::sample`, which is
/// why [`select_action`] sorts its objects by entity index.
///
/// **Softmax is scale-sensitive**, unlike proportionate selection.
/// Because urgency is cubed, scores span orders of magnitude, so `T` has
/// to be tuned against the real range rather than picked as a round
/// number. `content/tuning.toml` carries the observed range.
///
/// `temperature` is strictly positive by content validation, so this does
/// not re-check it; a pack holding a zero or negative temperature cannot
/// be built.
///
/// # Platform math here and in live selection
///
/// `f32::exp` lowers to a platform libm call whose last bit is not
/// guaranteed to agree between the MSVC CRT that `cargo test` uses, glibc
/// on CI, and the wasm32 build that actually ships. `score_advertisement`
/// cubes urgency by repeated multiplication rather than `powf`, and
/// `SimRng` is in-repo rather than taken from `rand`, so that those steps
/// stay bit-identical on every target.
///
/// `exp` is not the only such call in the simulation's causal chain. Live
/// selection calls `f64::exp` in `autonomy::probabilities` for every
/// candidate's utility and exploration weights, and `hypot` and `powi`,
/// which carry no cross-target guarantee either, feed other decisions,
/// such as the company distance checks in `social_company`. A last-bit
/// difference can change an outcome only when the draw falls on a bucket
/// boundary that the difference moved. Here, where the draw is an `f32`,
/// that is about one decision in 2^24; in `autonomy::sample`, which
/// counts boundaries in whole buckets out of 2^53, a last-bit difference
/// moves a boundary by a few buckets at most. So this is a small residual
/// risk rather than a broken guarantee - but it is a real one for replay
/// and for the planned multiplayer, and it is unavoidable while [D-2]
/// specifies a softmax. Softmax needs an exponential.
///
/// It is written down rather than fixed because the fix - an in-repo
/// `exp` approximation, the same move the PRNG made - is a decision about
/// how much determinism this project is buying, not an implementation
/// detail to slip in. This function's own tests are robust to a last-bit
/// difference: the zero-weight and large-score tests underflow the loser
/// in `f32`, and the distribution tests are statistical. The two tie
/// tests further down run through live selection, where the boundary
/// between the tied objects depends on the wander candidate's `exp`
/// weights; they are robust because the seeded draw sits far below that
/// boundary, and `assert_first_draw_takes_the_first_of_two_tied_buckets`
/// checks that it is below it. The golden world hash in `lib.rs` does
/// depend on `exp` results. `build_scenario` spawns its agents through
/// `Sim::spawn_agent`, which gives each one a `SimId`, so its decisions
/// hold the other agents' social candidates beside the wander candidate,
/// and `f64::exp` sets the weights between them. The fridge never becomes
/// a candidate there: both of its actions are chains with a preparation
/// step and the scenario has no counter. Agreement between native and
/// wasm32 on that vector is a measurement each time it is checked, not a
/// guarantee.
pub fn sample_softmax(scores: &[f32], temperature: f32, rng: &mut SimRng) -> usize {
    assert!(
        !scores.is_empty(),
        "sample_softmax has no candidate to choose between"
    );

    // `fold` with `f32::max` rather than `max_by`, because `f32` is not
    // `Ord` and the fold states the identity element explicitly.
    let max = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);

    let mut weights = Vec::with_capacity(scores.len());
    let mut total = 0.0;
    for score in scores {
        let weight = ((score - max) / temperature).exp();
        total += weight;
        weights.push(weight);
    }

    // `total` is at least 1.0, because the maximum scores `exp(0.0)`, so
    // the draw cannot land past the end of the last bucket except
    // through rounding in the multiply below - and the running index
    // handles that case by falling out of the loop on the last
    // candidate, which is the answer the comparison would have given for
    // a draw one ulp lower.
    //
    // Written as a running index rather than as an early `return` with a
    // trailing `scores.len() - 1` deliberately. That trailing expression
    // is unreachable by construction, and **unreachable arithmetic is
    // exactly what a mutation sweep cannot judge**: `- 1` becoming
    // `+ 1`, `* 1`, `/ 1` or `% 1` there would survive every test, and
    // four survivors that mean nothing are how a baseline turns into
    // wallpaper. This shape has no arithmetic to mutate.
    let draw = rng.next_f32() * total;
    let mut cumulative = 0.0;
    let mut chosen = 0;
    for (index, weight) in weights.iter().enumerate() {
        chosen = index;
        cumulative += weight;
        if draw < cumulative {
            break;
        }
    }
    chosen
}

#[cfg(test)]
mod sampler_tests {
    //! `sample_softmax` is the piece with real maths in it, so it is
    //! tested standalone before anything about the ECS is involved.
    //! Nothing here builds a world; every input is a slice of scores.

    use super::sample_softmax;
    use terri_core::SimRng;

    /// The fraction of draws that pick index 0, which every caller below
    /// arranges to be the highest-scoring candidate.
    ///
    /// Ten thousand samples from one seeded generator: the point is the
    /// SHAPE of the distribution, so the sample has to be large enough
    /// that the shape is what the number reports.
    fn share_of_best(scores: &[f32], temperature: f32) -> f32 {
        const SAMPLES: u32 = 10_000;
        assert!(
            scores.iter().skip(1).all(|s| *s < scores[0]),
            "index 0 must be the single best score, or 'share of best' \
             names the wrong thing: {scores:?}"
        );

        let mut rng = SimRng::from_seed(17);
        let mut best = 0u32;
        for _ in 0..SAMPLES {
            if sample_softmax(scores, temperature, &mut rng) == 0 {
                best += 1;
            }
        }
        best as f32 / SAMPLES as f32
    }

    #[test]
    fn a_much_better_option_wins_most_of_the_time_but_not_always() {
        // Both halves matter. The first distinguishes this from uniform
        // random; the second is the entire point of the milestone and is
        // what distinguishes it from argmax.
        //
        // 0.15 is a FIXTURE temperature and deliberately not the shipped
        // 0.06. A gap of 0.75 at 0.06 is a weight ratio of exp(12.5),
        // which is argmax to within four parts in a million, so the
        // second assertion below would fail at the shipped value - not
        // because the sampler is wrong but because these two scores are
        // nowhere near each other on the scale the game runs at. The
        // shipped temperature is exercised by
        // `a_higher_scoring_object_is_chosen_more_often_and_a_lower_one_still_sometimes`,
        // whose fixture sits at a realistic gap.
        let scores = [1.0, 0.25];
        let mut rng = SimRng::from_seed(3);
        let mut wins = [0u32; 2];
        for _ in 0..10_000 {
            wins[sample_softmax(&scores, 0.15, &mut rng)] += 1;
        }
        assert_eq!(
            wins[0] + wins[1],
            10_000,
            "every draw must land on a candidate: {wins:?}"
        );
        assert!(
            wins[0] > wins[1] * 3,
            "the better option must dominate: {wins:?}"
        );
        assert!(
            wins[1] > 0,
            "the worse option must still happen sometimes: {wins:?}"
        );
    }

    #[test]
    fn temperature_moves_the_distribution_between_argmax_and_uniform() {
        let scores = [1.0, 0.8];
        let cold = share_of_best(&scores, 0.01);
        let warm = share_of_best(&scores, 10.0);
        assert!(
            cold > 0.95,
            "low temperature must approach argmax, got {cold}"
        );
        assert!(
            (warm - 0.5).abs() < 0.1,
            "high temperature must approach uniform, got {warm}"
        );
    }

    #[test]
    fn a_large_score_does_not_overflow_to_nan() {
        // `exp` of a large score is infinity, and infinity over infinity
        // is NaN. NaN loses every comparison, so a sim would stop
        // choosing anything forever with no panic and no log. The fix is
        // to subtract the max before exponentiating, which is
        // mathematically identity.
        //
        // Mutation-verified: without the shift this returns index 1 -
        // both weights become `inf`, the running total becomes `inf`,
        // and `draw` becomes `NaN`, so `draw < cumulative` is false at
        // every bucket and the loop falls through to its last-resort
        // return. Green with the shift, red without.
        //
        // 1000.0 is not a contrived magnitude at the tuned temperature:
        // it is divided by `choice_temperature`, so the 0.15 used here
        // turns any score above about 88 into an infinite weight, and
        // the shipped 0.06 lowers that to about 35. Retuning the
        // temperature DOWN makes this failure easier to reach, not
        // harder, which is why the guard is a shift rather than a range
        // check on the input.
        let scores = [1000.0, 1.0];
        let mut rng = SimRng::from_seed(5);
        let picked = sample_softmax(&scores, 0.15, &mut rng);
        assert_eq!(picked, 0);
    }

    #[test]
    fn a_single_candidate_is_always_chosen() {
        let mut rng = SimRng::from_seed(9);
        assert_eq!(sample_softmax(&[0.3], 0.15, &mut rng), 0);
    }

    /// A candidate whose weight underflows to exactly zero must be
    /// unreachable, including on a draw of exactly `0.0`.
    ///
    /// This is the one place the `<` in the bucket walk is
    /// distinguishable from `<=`. `next_f32` can return exactly 0.0 -
    /// one draw in 2^24 - and under `<=` that draw would pick a
    /// zero-probability candidate sitting in front, which is precisely
    /// the "impossible outcome happens once in a blue moon" bug that is
    /// unreproducible by the time anybody notices.
    ///
    /// The zero-weight candidate is deliberately FIRST, because that is
    /// the only position from which it could be picked.
    ///
    /// The seed is not arbitrary and is not a magic number: it is the
    /// smallest one whose FIRST draw is exactly `0.0`, found by search,
    /// because a draw of zero is the only input on which `<` and `<=`
    /// disagree here and it arrives once in 2^24 draws. Ten thousand
    /// random samples would miss it about 99.94% of the time, which is
    /// the difference between a test and a coincidence. The precondition
    /// below asserts the seed still has that property, so a change to
    /// `SimRng` fails here loudly instead of quietly making this a test
    /// of an ordinary draw.
    #[test]
    fn a_zero_weight_candidate_is_never_picked_even_on_a_draw_of_zero() {
        const ZERO_DRAW_SEED: u64 = 55_392_234;
        let scores: [f32; 2] = [0.0, 1.0];
        let temperature: f32 = 0.001;

        let weight = ((scores[0] - scores[1]) / temperature).exp();
        assert_eq!(
            weight, 0.0,
            "the fixture must genuinely underflow, or this test is about \
             a small weight rather than a zero one; got {weight}"
        );
        let first = SimRng::from_seed(ZERO_DRAW_SEED).next_f32();
        assert_eq!(
            first, 0.0,
            "the seed must draw exactly zero first, or this test cannot \
             tell `<` from `<=`; got {first}"
        );

        let mut rng = SimRng::from_seed(ZERO_DRAW_SEED);
        assert_eq!(
            sample_softmax(&scores, temperature, &mut rng),
            1,
            "a candidate whose probability is exactly zero was picked; \
             the bucket walk must reject a draw that merely REACHES the \
             running total rather than exceeding it"
        );
    }
}

/// Records `chain` as the one the player ordered `agent` to run. The
/// privacy rules read the record to tell a directed errand from one the
/// sim chose for itself; `privacy::maintain` clears it once the sim no
/// longer carries that chain.
fn record_directed_chain(
    boundaries: &mut crate::privacy::BoundaryDecisions,
    identities: &Query<&SimId>,
    agent: Entity,
    chain: u32,
) {
    if let Ok(id) = identities.get(agent) {
        boundaries
            .0
            .entry(id.0)
            .or_insert(terri_core::save::SavedBoundaryDecision {
                actor: id.0,
                expires: 0,
                lapse: false,
                waiting_since: None,
                goal: None,
                directed_chain: None,
            })
            .directed_chain = Some(chain);
    }
}

/// Turns each directed agent's front intent into a `Target`, taking
/// precedence over whatever the sim had decided for itself - [D-3].
///
/// # A player intent PREEMPTS a running interaction; it does not queue
/// behind one
///
/// This is the milestone's central feel decision and it goes the other
/// way from the obvious reading of "queue". The alpha feel pass measured
/// a 24-second sleep, and a walk plus a sleep leaving a sim unreachable
/// for over half a minute (`docs/alpha-feel-notes.md`). A click that
/// waited for that to finish would produce no visible response for the
/// whole time, and the player would conclude the click was lost - which
/// is precisely the failure [D-3] exists to prevent, arriving through a
/// different door than the one it was written for. **In-progress
/// autonomy is still autonomy.**
///
/// So this system deliberately sees agents that already hold a `Target`
/// or an `Eating`, which is exactly why it cannot live inside
/// [`select_action`]: that query filters both out, and widening it would
/// make an agent that is mid-meal a candidate for autonomous selection
/// as well.
///
/// Preempting means releasing the old reservation, dropping `Eating`,
/// and pathing afresh. The interaction is abandoned, not suspended.
/// Resuming would need to remember how much of it was left and is a
/// decision about what an interruption *means*, not an implementation
/// detail; nothing in M1b needs it.
///
/// # What happens to an intent that cannot be served
///
/// Three outcomes, and the split is what stops the two failure modes
/// this system could have. An intent that can never be served must not
/// suppress autonomy forever - a sim would stand still while its needs
/// drained, which looks exactly like [L17]'s frozen agent. An intent
/// that could be served in a moment must not be thrown away, or a click
/// on a busy object is silently ignored.
///
/// - **Serve it**, when the object exists, is free, and can be walked
///   to.
/// - **Drop it**, when the object has been despawned, is not a smart
///   object, names an interaction its definition does not have, or has
///   no path to it. None of those can resolve on their own.
/// - **Wait**, when the object is reserved by another agent. That does
///   resolve on its own, because interactions end. The agent stands
///   still, keeps the intent, and [`select_action`] leaves it alone -
///   which is the main situation in which that system's empty-queue
///   check is the only thing keeping the sim on task, and the one its
///   test is built on.
///
/// Invalid or unreachable orders record an explicit failure with their
/// original identity and a reason. The browser reads that lifecycle record
/// to explain the failure; contention continues waiting without a timeout.
///
/// **Exactly one intent is considered per agent per tick.** Dropping an
/// unservable front intent therefore costs a tick before the next one is
/// looked at, which is invisible at 10 ticks a second and keeps this a
/// straight line rather than a loop whose exit conditions are one more
/// thing to get right. The consequence is a transient state - a
/// non-empty queue with no target - that [`select_action`]'s empty-queue
/// filter is what covers.
///
/// # The order is load-bearing, for the same reason as everywhere else
///
/// Reservation is contended state and two agents can intend the same
/// object on the same tick, so agents are visited in entity-index order
/// rather than in query order. Query iteration is archetype order, which
/// is allocation history rather than simulation state. `claimed` covers
/// the same tick, because `Commands` are deferred and the `Has<Reserved>`
/// read below cannot see an insert this system has just queued. Same
/// rule and same reason as the sorts in [`select_action`], `follow_path`
/// and `wander`; see [D-3] and [L5].
///
/// The type_complexity allow is for the same reason it is on
/// [`select_action`]: the query tuple is what pushes past clippy's
/// threshold, and a type alias would only move it somewhere less
/// readable.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn serve_intents(
    mut commands: Commands,
    context: (
        Option<Res<terri_core::save::SavedTargetedCleanup>>,
        Res<TileGrid>,
        Res<Content>,
        Res<crate::social_company::SocialCompany>,
    ),
    positions: Query<(&Position, Option<&Path>), With<Agent>>,
    need_levels: Query<&Needs>,
    beds: BedState,
    chore_state: Option<Res<terri_core::chores::SavedChores>>,
    mut boundaries: ResMut<crate::privacy::BoundaryDecisions>,
    identities: Query<&SimId>,
    domestic: Option<Res<terri_core::save::SavedDomestic>>,
    journeys: Query<&crate::reading::ReadingJourney>,
    carrying: Query<(), With<terri_core::Carrying>>,
    reading: Option<Res<crate::reading::Options>>,
    mut rng: ResMut<SimRng>,
    // Accepted orders recall workers through attendance. Off-lot workers
    // and inbound commuters cannot serve them until their return completes.
    mut agents: Query<
        (
            Entity,
            &Position,
            &mut IntentQueue,
            Option<&Target>,
            Option<&Relationships>,
            Option<&terri_core::ChainState>,
        ),
        (
            With<Agent>,
            Without<terri_core::AtWork>,
            Without<terri_core::Commuting>,
            Without<crate::reading::PendingShift>,
        ),
    >,
    objects: Query<(
        Entity,
        &Position,
        &SmartObject,
        Has<Reserved>,
        Option<&ObjectFacing>,
    )>,
    // Keep living conversation recipients resolvable while they work or
    // sleep. The social scheduler decides when an order can approach.
    #[allow(clippy::type_complexity)] people: Query<
        (
            &Position,
            Has<Reserved>,
            Has<Target>,
            Has<Path>,
            Has<Eating>,
            Has<Socialising>,
            Has<terri_core::AtWork>,
            Has<crate::reading::ReadingJourney>,
            Has<terri_core::ChainState>,
            Has<terri_core::Commuting>,
        ),
        With<Agent>,
    >,
) {
    let (scoped, grid, content, social_company) = context;
    let mut directed: Vec<Entity> = agents
        .iter()
        .filter(|(_, _, queue, ..)| !queue.is_empty())
        .map(|(entity, ..)| entity)
        .collect();
    directed.sort_by_key(|entity| entity.index());

    let mut claimed: Vec<Entity> = Vec::new();
    let mut occupancy = beds.occupancy();
    let mut physical_places = beds.physical_places(&positions);
    for place in &physical_places {
        if let Some((owner, target, _, _)) = beds
            .targets
            .iter()
            .find(|(owner, _, _, agent)| *agent && owner.index_u32() == place.person)
        {
            if beds
                .definitions
                .get(target.object)
                .ok()
                .is_some_and(|object| {
                    crate::seating::seated_activity(content.0, object.0, target.interaction)
                        .is_some()
                })
            {
                occupancy.claim_endpoint(crate::seating::EndpointUse {
                    owner,
                    endpoint: place.endpoint,
                    kind: crate::seating::media_endpoint_kind(place),
                });
            }
        }
    }
    let mut reading_copies = std::collections::BTreeSet::new();
    let furniture: Vec<_> = objects
        .iter()
        .map(
            |(entity, position, placed, _, facing)| super::interpersonal::BoundaryFurniture {
                entity,
                position: *position,
                definition: placed.0,
                facing: facing.map_or(content.0.object(placed.0).base_facing, |f| f.0),
            },
        )
        .collect();

    for agent in directed {
        // Infallible: the list was just collected from this query and
        // nothing between here and there removes a component.
        let Ok((_, agent_pos, mut queue, target, feelings, chain_state)) = agents.get_mut(agent)
        else {
            continue;
        };
        if journeys.contains(agent) {
            continue;
        }
        if beds
            .pools
            .get(agent)
            .is_ok_and(|(_, episode)| episode.phase != 0)
        {
            commands.queue(move |world: &mut World| crate::pool::before_orders(world, agent));
            continue;
        }
        // Incoming requests run after this activity, before ordinary queued
        // work. A fresh explicit front order is permitted to redirect first.
        if (beds.episodes.incoming.contains_key(&agent)
            || beds.episodes.rendezvous.contains_key(&agent)
            || beds.talks.iter().any(|talk| talk.partner == agent))
            && !beds.front_orders.get(agent).is_ok_and(|front| {
                queue
                    .entries()
                    .first()
                    .is_some_and(|entry| entry.id == front.0)
            })
        {
            continue;
        }
        if let Some(entry) = queue.entries().first() {
            let owned = objects
                .get(entry.intent.object)
                .is_ok_and(|(_, _, o, _, _)| {
                    content
                        .0
                        .object(o.0)
                        .interactions
                        .get(entry.intent.interaction as usize)
                        .is_some_and(|a| a.book_reading)
                });
            if owned {
                if !carrying.contains(agent) {
                    commands
                        .entity(agent)
                        .remove::<Restless>()
                        .remove::<terri_core::Wander>();
                    if target.is_none() {
                        commands.entity(agent).remove::<Path>();
                    }
                    let origin = Target {
                        object: entry.intent.object,
                        interaction: entry.intent.interaction,
                    };
                    let id = entry.id;
                    let plan = reading
                        .as_ref()
                        .and_then(|r| r.0.get(&(agent, origin.object, origin.interaction)))
                        .and_then(|choices| {
                            crate::reading::choose_plan(
                                choices,
                                agent,
                                entry.title_id.as_deref(),
                                &occupancy,
                                &reading_copies,
                                &mut rng,
                                content.0,
                            )
                        });
                    if let Some(plan) = plan {
                        reading_copies.insert(plan.copy);
                        crate::reading::publish_plan(&mut occupancy, agent, &plan);
                        commands.queue(move |world: &mut World| {
                            crate::reading::commit_plan(world, agent, origin, Some(id), plan);
                        });
                    } else {
                        let title = entry.title_id.clone();
                        commands.queue(move |world: &mut World| {
                            if crate::reading::waiting_for_owned_copy(world, title.as_deref())
                                || crate::reading::has_reachable_plan(
                                    world,
                                    agent,
                                    origin,
                                    title.as_deref(),
                                )
                            {
                                world.entity_mut(agent).insert(Blocked);
                            } else {
                                crate::player_actions::terminal(
                                    world,
                                    agent,
                                    id,
                                    "failed",
                                    Some("No reachable reading destination"),
                                );
                                world.entity_mut(agent).remove::<Blocked>();
                            }
                        });
                    }
                }
                continue;
            }
        }
        let Some(intent) = queue.front() else {
            continue;
        };
        if people.get(intent.object).is_ok()
            && (intent.interaction as usize) < content.0.social.len()
            && intent.cleanup.is_none()
            && intent.chore.is_none()
        {
            continue;
        }

        let owns_scope = scoped.as_deref().is_some_and(|state| {
            state
                .orders
                .iter()
                .any(|order| order.person == agent.index_u32() && order.queue_position.is_none())
        });
        let queued_chain = objects
            .get(intent.object)
            .ok()
            .and_then(|(_, _, placed, _, _)| {
                super::chain::ordered_chain(content.0, placed.0, intent.interaction)
            });
        let owns_chore = chore_state.as_deref().is_some_and(|state| {
            state
                .tasks
                .iter()
                .any(|task| task.person == agent.index_u32() && task.directed && !task.suspended)
        });
        let generic_cleanup_waits = owns_scope
            && queued_chain.is_some_and(|chain| {
                content.0.chains[chain as usize].id == crate::domestic::CLEANUP
            });
        if (owns_scope && (intent.cleanup.is_some() || generic_cleanup_waits))
            || (owns_chore && (intent.cleanup.is_some() || queued_chain.is_some()))
        {
            continue;
        }
        // **An agent the player has directed is not an agent with
        // nothing to do.** `select_action` is the only writer of
        // `Restless` and it skips directed agents entirely, so a marker
        // set on the tick before the intent arrived would otherwise sit
        // there and send a sim that is waiting its turn off for a
        // stroll. Removing a component an entity does not have is a
        // no-op and does not move it between archetypes.
        commands
            .entity(agent)
            .remove::<Restless>()
            .remove::<terri_core::Wander>();
        if target.is_none() {
            commands.entity(agent).remove::<Path>();
        }
        // `Blocked` is cleared for every directed agent here and put back
        // below only if this one turns out to still be waiting.
        // `Commands` are a queue applied in order, so an insert queued
        // after this removal wins; the pair is what stops a marker set on
        // an earlier tick outliving the condition that set it, on every
        // path through this loop that does not wait.
        let arrived_waiter = target.is_some_and(|t| beds.owns_incoming(agent, t.object))
            && positions.get(agent).is_ok_and(|(_, path)| path.is_none());
        if arrived_waiter {
            commands.entity(agent).insert(Blocked);
        } else {
            commands.entity(agent).remove::<Blocked>();
        }

        if let Some(id) = intent.chore {
            if let Some(entry) = queue.entries().first().cloned() {
                commands.queue(move |world: &mut World| {
                    crate::player_actions::transition(world, agent, entry.id, 1, true)
                });
            }
            commands.queue(move |world: &mut World| crate::chores::activate(world, agent, id));
            queue.pop();
            claimed.push(agent);
            continue;
        }
        if let Some(id) = intent.cleanup {
            if let Some(entry) = queue.entries().first().cloned() {
                commands.queue(move |world: &mut World| {
                    crate::player_actions::transition(world, agent, entry.id, 1, true)
                });
            }
            commands.queue(move |world: &mut World| {
                crate::targeted_cleanup::activate(world, agent, id)
            });
            queue.pop();
            claimed.push(agent);
            continue;
        }
        // Already serving this exact intent, so there is nothing to do
        // and re-pathing would be actively wrong: `find_path` starts
        // from the agent's ROUNDED tile, and an agent a quarter of the
        // way into the next tile would be sent back to the one behind
        // it, every tick, for ever. The sim would shuffle on the spot
        // instead of arriving.
        if target.is_some_and(|t| t.object == intent.object && t.interaction == intent.interaction)
            && !beds.front_orders.get(agent).is_ok_and(|front| {
                queue
                    .entries()
                    .first()
                    .is_some_and(|entry| entry.id == front.0)
            })
        {
            continue;
        }
        if target.is_some_and(|t| t.object == intent.object && t.interaction == intent.interaction)
            && beds.served_orders.get(agent).is_ok_and(|owner| {
                queue
                    .entries()
                    .first()
                    .is_some_and(|entry| entry.id == owner.0)
            })
        {
            continue;
        }

        // Whether the reservation on the intended object, if there is
        // one, is this agent's own. Re-targeting the same object with a
        // different interaction is a legitimate move and must not be
        // mistaken for contention with somebody else.
        if crate::chores::object_claimed(
            chore_state.as_deref(),
            intent.object.index_u32(),
            agent.index_u32(),
        ) {
            commands.entity(agent).insert(Blocked);
            continue;
        }

        let Ok((_, object_pos, placed, _, facing)) = objects.get(intent.object) else {
            // **Not an object - perhaps a PERSON.** A TalkTo intent
            // carries the target sim's entity in the same field a
            // UseObject carries a fridge's, and this is where the two
            // part ways. Gone entirely: drop, like any stale index.
            let Ok((
                target_pos,
                reserved_p,
                has_target,
                has_path,
                has_eating,
                has_talking,
                at_work,
                reading,
                chain,
                commuting,
            )) = people.get(intent.object)
            else {
                if let Some(entry) = queue.entries().first().cloned() {
                    commands.queue(move |world: &mut World| {
                        crate::player_actions::terminal(
                            world,
                            agent,
                            entry.id,
                            "failed",
                            Some("Target removed"),
                        )
                    });
                }
                queue.pop();
                continue;
            };
            // Out of the social vocabulary's range: drop, mirroring the
            // object arm below - follow_path indexes pack.social with
            // this number and TalkTo is its second producer.
            if intent.interaction as usize >= content.0.social.len() {
                if let Some(entry) = queue.entries().first().cloned() {
                    commands.queue(move |world: &mut World| {
                        crate::player_actions::terminal(
                            world,
                            agent,
                            entry.id,
                            "failed",
                            Some("Unknown conversation action"),
                        )
                    });
                }
                queue.pop();
                continue;
            }
            let _ = (
                target_pos,
                reserved_p,
                has_target,
                has_path,
                has_eating,
                has_talking,
                at_work,
                reading,
                chain,
                commuting,
            );
            continue;
        };
        if crate::dining::is_table_meal(content.0.object(placed.0), intent.interaction) {
            if chain_state.is_some()
                && beds.meal_orders.get(agent).is_ok_and(|order| {
                    queue
                        .entries()
                        .first()
                        .is_some_and(|entry| entry.id == order.0)
                })
            {
                continue;
            }
            let table = intent.object;
            let id = queue
                .entries()
                .first()
                .expect("served prepared-food order")
                .id;
            commands.queue(move |world: &mut World| {
                if crate::dining::take_prepared_food(world, agent, table) {
                    world
                        .entity_mut(agent)
                        .insert(crate::player_actions::DirectedMealOrder(id));
                    crate::player_actions::transition(world, agent, id, 1, true);
                } else {
                    crate::player_actions::terminal(
                        world,
                        agent,
                        id,
                        "failed",
                        Some("Prepared food unavailable"),
                    );
                }
            });
            claimed.push(agent);
            continue;
        }
        if crate::dining::is_table_sit(content.0.object(placed.0), intent.interaction)
            && !objects.iter().any(|(_, pos, o, _, f)| {
                content.0.object(o.0).id == "chair"
                    && crate::dining::setting_at(
                        *object_pos,
                        facing.map_or(content.0.object(placed.0).base_facing, |f| f.0),
                        *pos,
                        f.map_or(content.0.object(o.0).base_facing, |f| f.0),
                    )
                    .is_some()
            })
        {
            if let Some(entry) = queue.entries().first().cloned() {
                commands.queue(move |world: &mut World| {
                    crate::player_actions::terminal(
                        world,
                        agent,
                        entry.id,
                        "failed",
                        Some("No usable dining chair"),
                    )
                });
            }
            queue.pop();
            continue;
        }
        // **The rows past the interactions are the object's CHAINS** -
        // [K5]'s flyout mapping, which is what keeps the command wire
        // untouched: `UseObject`'s existing index addresses a chain by
        // position. Starting one preempts exactly as any command does
        // and replaces whatever chain was already running, hands
        // emptied: two dinners at once is not a state.
        //
        // **The order is NOT spent at the start.** It stays at the front
        // for as long as its chain runs, the [D-3] rule every ordinary
        // order already follows, so an order queued behind it waits its
        // turn instead of becoming the front on the next tick and
        // replacing the chain - the failure that let eleven queued
        // snacks produce one snack. `advance_chains` and the dining
        // systems recognise the front order as the running chain's own
        // through `outranked`, and `settle_order` removes it when the
        // chain finishes or is abandoned.
        let interactions = content.0.object(placed.0).interactions.len();
        match super::chain::ordered_chain(content.0, placed.0, intent.interaction) {
            Some(global) => {
                let chain = &content.0.chains[global as usize];
                // Already carrying out this very chain - the `Target`
                // check above, for a chain. A chain the sim chose for
                // itself that the order happens to name is adopted
                // rather than restarted, and recorded as directed so
                // the privacy rules read it as the player's errand from
                // here on. EXCEPT a cleanup the sim started on its own:
                // that task covers only the dishes the sim picked when it
                // started and is dropped between steps once energy,
                // hunger or bladder turns critical, neither of which is
                // what "Clean dishes" orders, so it is restarted below
                // as a directed task over every dish.
                if owns_scope && chain.id == crate::domestic::CLEANUP {
                    continue;
                }
                let adoptable = chain.id != crate::domestic::CLEANUP
                    || crate::domestic::cleaning_under_orders(domestic.as_deref(), agent);
                if adoptable
                    && chain_state.is_some_and(|state| state.chain == global)
                    && (beds.recipe_orders.get(agent).is_err()
                        || beds.recipe_orders.get(agent).is_ok_and(|order| {
                            queue
                                .entries()
                                .first()
                                .is_some_and(|front| front.id == order.0)
                        }))
                {
                    record_directed_chain(&mut boundaries, &identities, agent, global);
                    continue;
                }
                if let Some(target) = target {
                    crate::reservations::release(&mut commands, agent, *target);
                }
                occupancy.release(agent);
                commands
                    .entity(agent)
                    .remove::<Target>()
                    .remove::<Path>()
                    .remove::<Eating>()
                    .remove::<Socialising>()
                    .remove::<terri_core::ConversationVoice>()
                    .remove::<terri_core::StepWork>()
                    .remove::<terri_core::Fumbled>()
                    .remove::<terri_core::Carrying>()
                    .insert(crate::recipe_actions::begin(
                        content.0,
                        placed.0,
                        intent.interaction,
                        global as usize,
                        intent.object,
                    ));
                record_directed_chain(&mut boundaries, &identities, agent, global);
                let order_id = queue.entries().first().expect("served front order").id;
                commands
                    .entity(agent)
                    .insert(crate::recipe_actions::RecipeOrder(order_id));
                commands.queue(move |world: &mut World| crate::domestic::abandon(world, agent));
                if chain.id == crate::domestic::CLEANUP {
                    commands.queue(move |world: &mut World| {
                        crate::domestic::directed_cleanup(world, agent)
                    });
                }
                claimed.push(agent);
                continue;
            }
            None if intent.interaction as usize >= interactions => {
                // Past the chains, or a chain the pack keeps to itself:
                // the pack changed under a saved command log, since a
                // live click cannot name a row that is not there.
                // Dropping it is what keeps the indexing in
                // `follow_path` and `tick_interactions` safe by
                // construction rather than by hope.
                if let Some(entry) = queue.entries().first().cloned() {
                    commands.queue(move |world: &mut World| {
                        crate::player_actions::terminal(
                            world,
                            agent,
                            entry.id,
                            "failed",
                            Some("Unknown object action"),
                        )
                    });
                }
                queue.pop();
                continue;
            }
            None => {}
        }
        let from = (agent_pos.x.round() as i32, agent_pos.y.round() as i32);
        let to = (object_pos.x.round() as i32, object_pos.y.round() as i32);
        let definition = content.0.object(placed.0);
        let advert = &definition.interactions[intent.interaction as usize];
        let sleep = !content.0.sleep_tag.is_empty() && advert.tags.contains(&content.0.sleep_tag);
        let Some(field) = grid.distance_field(from) else {
            if let Some(entry) = queue.entries().first().cloned() {
                commands.queue(move |world: &mut World| {
                    crate::player_actions::terminal(
                        world,
                        agent,
                        entry.id,
                        "failed",
                        Some("Initiator cannot reach the floor"),
                    )
                });
            }
            queue.pop();
            continue;
        };
        let access = Access::new(
            definition,
            &content.0.sleep_tag,
            facing.map_or(definition.base_facing, |f| f.0),
            to,
            &field,
        );
        let media_requested =
            crate::seating::media_activity(content.0, placed.0, intent.interaction).is_some();
        let seat_requested =
            crate::seating::seated_activity(content.0, placed.0, intent.interaction).is_some();
        let media_plan = if seat_requested {
            let device = furniture
                .iter()
                .find(|item| item.entity == intent.object)
                .expect("known seated device");
            let plan = crate::media::plan(
                crate::media::Planning {
                    pack: content.0,
                    grid: &grid,
                    field: &field,
                    objects: &furniture,
                    occupancy: &occupancy,
                },
                agent,
                device,
            );
            if plan.is_none() && media_requested {
                if let Some(entry) = queue.entries().first().cloned() {
                    commands.queue(move |world: &mut World| {
                        crate::player_actions::terminal_with_cause(
                            world,
                            agent,
                            entry.id,
                            "failed",
                            Some("No reachable media position"),
                            Some(
                                crate::player_actions::OrderFailureCause::NoReachableMediaPosition,
                            ),
                        )
                    });
                }
                queue.pop();
                continue;
            }
            plan
        } else {
            None
        };
        if media_plan.is_none() && access.nearest_for_action(sleep, advert.seat_use).is_none() {
            let reason = if advert.seat_use == terri_data::SeatUse::One {
                "No reachable seat approach"
            } else {
                "Object unreachable"
            };
            if let Some(entry) = queue.entries().first().cloned() {
                commands.queue(move |world: &mut World| {
                    crate::player_actions::terminal(world, agent, entry.id, "failed", Some(reason))
                });
            }
            queue.pop();
            continue;
        }
        let target_use = Target {
            object: intent.object,
            interaction: intent.interaction,
        };
        let available = match media_plan.as_ref().and_then(|plan| plan.seat) {
            Some(_) if media_requested => {
                occupancy.viewer_admissions(agent, target_use, advert.slots, true)
            }
            _ => occupancy.admissions(
                content.0,
                definition,
                agent,
                beds.identities.get(agent).ok().copied(),
                target_use,
                &beds.assignments,
            ),
        };
        let chosen = available.into_iter().find_map(|admission| {
            media_plan
                .as_ref()
                .map(|plan| plan.access)
                .or_else(|| access.for_admission(admission))
                .map(|reachable| (admission, reachable))
        });
        let Some((admission, reachable)) = chosen else {
            let levels = need_levels
                .get(agent)
                .copied()
                .unwrap_or(Needs::all_at(100.));
            let feelings = feelings.cloned().unwrap_or_default();
            let social = crate::social_company::solo_social(advert)
                || media_plan.as_ref().is_some_and(|_| {
                    social_company.media_allowed(
                        agent,
                        intent.object,
                        intent.interaction,
                        &feelings,
                    )
                });
            let shared = access
                .nearest(false)
                .and_then(|route| route.route.path(&grid, from))
                .is_some_and(|steps| {
                    social_company.shared_allowed(
                        agent,
                        intent.object,
                        intent.interaction,
                        &feelings,
                        steps.last().copied().unwrap_or(from),
                    )
                });
            let seat = media_plan
                .as_ref()
                .and_then(|plan| plan.lease.as_ref())
                .and_then(|lease| lease.chair)
                .and_then(|id| furniture.iter().find(|seat| seat.entity.index_u32() == id))
                .map_or(0., |seat| {
                    content.0.object(seat.definition).seat_comfort_rate()
                });
            let benefits = crate::need_interactions::benefits(
                content.0, advert, &levels, social, seat, shared,
            );
            commands.entity(agent).insert((
                Blocked,
                crate::waiting::effective_needs(intent.object, &benefits, social || shared),
            ));
            continue;
        };
        let Some(steps) = reachable.route.path(&grid, from).and_then(|steps| {
            reachable
                .route
                .bind_path(&grid, (agent_pos.x, agent_pos.y), steps)
        }) else {
            if let Some(entry) = queue.entries().first().cloned() {
                commands.queue(move |world: &mut World| {
                    crate::player_actions::terminal(
                        world,
                        agent,
                        entry.id,
                        "failed",
                        Some("Object unreachable"),
                    )
                });
            }
            queue.pop();
            continue;
        };

        // Release whatever the agent was holding before, unless it is
        // the same object - re-targeting one object's other interaction
        // must not hand it to somebody else in between.
        if let Some(target) = target {
            if target.object != intent.object {
                // Release this commitment while retaining other owners.
                crate::reservations::release(&mut commands, agent, *target);
            }
        }
        claimed.push(intent.object);
        occupancy.claim(
            agent,
            Target {
                object: intent.object,
                interaction: intent.interaction,
            },
            admission,
        );
        // The agent too: it is now committed to furniture, so a TalkTo
        // directed at IT later in this same run must wait rather than
        // reserve a sim already walking away - the deferred-Target
        // blindness again.
        claimed.push(agent);
        let order_id = queue.entries().first().expect("served front").id;
        commands
            .entity(agent)
            .insert(crate::player_actions::ServedOrder(order_id));
        commands.queue(move |world: &mut World| {
            crate::player_actions::transition(world, agent, order_id, 1, true);
            crate::social_episode::cancel_incoming(world, agent);
        });
        commands.queue(move |world: &mut World| {
            crate::recipe_actions::suspend(world, agent);
            crate::domestic::suspend_cleanup(world, agent);
        });
        commands
            .entity(intent.object)
            .remove::<terri_core::Wander>()
            .remove::<Restless>()
            .insert(Reserved);
        // BOTH kinds of running interaction are preempted, and forgetting
        // the second was a measured deadlock rather than a hypothetical: a
        // command aimed at a sim mid-conversation left `Socialising`
        // ticking while the sim walked to the fridge, and its completion
        // then destroyed the PLAYER'S `Target` - stranding the sim with a
        // live intent it could never serve and a fridge reserved forever,
        // both sims starving. `tick_social` also self-terminates when its
        // partner stops being reserved, so the released partner does not
        // keep receiving a conversation from across the house.
        commands
            .entity(agent)
            .remove::<Eating>()
            .remove::<Socialising>()
            .remove::<terri_core::ConversationVoice>()
            .remove::<terri_core::StepWork>()
            .remove::<terri_core::Fumbled>()
            .insert((
                Target {
                    object: intent.object,
                    interaction: intent.interaction,
                },
                Path { steps, cursor: 0 },
            ));
        admission.apply(&mut commands.entity(agent));
        commands.queue(move |world: &mut World| {
            crate::seating::apply_admission(world, agent, admission)
        });
        if let Some(plan) = media_plan {
            physical_places.retain(|d| d.person != agent.index_u32());
            let physical_place = plan.physical_place(agent, intent.object);
            occupancy.claim_endpoint(crate::seating::EndpointUse {
                owner: agent,
                endpoint: physical_place.endpoint,
                kind: crate::seating::media_endpoint_kind(&physical_place),
            });
            if let Some(lease) = &plan.lease {
                let chair = furniture
                    .iter()
                    .find(|item| Some(item.entity.index_u32()) == lease.chair)
                    .expect("planned physical seat")
                    .entity;
                if let Some((_, ordinal)) = plan.seat {
                    occupancy.physical_seat_claim(agent, chair, ordinal, false);
                } else {
                    occupancy.physical_claim(agent, chair);
                }
            }
            physical_places.push(physical_place);
            commands
                .queue(move |world: &mut World| crate::seating::replace_media(world, agent, plan));
        }
    }
    commands.queue(|world: &mut World| crate::social_episode::maintain(world));
}

/// What an agent thinks of something it can see but cannot have yet.
///
/// `min` rather than a bare multiply, and the reason is the sign. A score
/// can be negative, for an interaction whose costs outweigh its benefits,
/// and a negative number multiplied by a factor in `[0, 1]` moves UP,
/// toward zero. The bare multiply would therefore make a contested object
/// an agent actively dislikes score BETTER than the same object free.
///
/// The invariant, stated once: **a contested object is never worth more
/// than the same object free.** `min` says exactly that, and says it
/// without branching on the sign. Negative choices remain eligible in
/// weighted autonomy, so this also preserves their intended disadvantage.
///
/// `multiplier` is in `[0, 1]` by content validation, so this does not
/// re-check it.
fn contested_score(score: f32, multiplier: f32) -> f32 {
    score.min(score * multiplier)
}

/// The minutes a wander takes, the time its survival risk weighs: the
/// pause, then the radius walked at `ticks_per_tile`, the housemate's own
/// pace. A well housemate's pace is the tuned `walk_ticks_per_tile`, so
/// their wander is the tuned one.
pub(crate) fn wander_ticks(tuning: &terri_data::pack::Tuning, ticks_per_tile: u32) -> u32 {
    tuning.wander_pause_ticks + tuning.wander_radius_tiles * ticks_per_tile
}

/// Idle agents scan advertisements, sample one weighted by score, reserve
/// it, and path to it. Serialized on purpose: reservation is contended
/// state, so it runs in deterministic entity order per [D4].
///
/// The type_complexity allow is unavoidable: the filter tuple that keeps
/// busy agents out of selection is exactly what pushes the query type
/// past clippy's threshold, and a type alias would only move the same
/// type somewhere less readable.
// Eight parameters, one over clippy's default. The eighth is the clock,
// and it is here rather than threaded through a struct because a bevy_ecs
// system's parameters ARE its dependency declaration: bundling them would
// hide from the scheduler which resources this system reads.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn select_action(
    mut commands: Commands,
    grid: Res<TileGrid>,
    content: Res<Content>,
    social_company: Res<crate::social_company::SocialCompany>,
    _relationship_context: Res<crate::relationship_dynamics::RelationshipContext>,
    positions: Query<(&Position, Option<&Path>), With<Agent>>,
    interpersonal: Option<Res<super::interpersonal::InterpersonalPhase>>,
    // Paired, so the held shift's sleep rhythm (issue 296, [WS-sleep])
    // joins without a seventeenth parameter, and with it each housemate's
    // illness (illness slice 2, [IL-effects]).
    (clock, rhythm, illnesses, sim_ids, visitors): (
        Res<SimClock>,
        crate::shifts::ShiftRhythm,
        Option<Res<crate::illness::Illnesses>>,
        Query<&SimId>,
        Query<(), With<terri_core::Visitor>>,
    ),
    mut rng: ResMut<SimRng>,
    mortality: Res<terri_core::save::SavedMortality>,
    reading: Option<Res<crate::reading::Options>>,
    beds: BedState,
    chore_state: Option<Res<terri_core::chores::SavedChores>>,
    agents: Query<
        (
            Entity,
            &Position,
            &Needs,
            Option<&IntentQueue>,
            Option<&Habituation>,
            Option<&Personality>,
            Option<&Relationships>,
            Option<&terri_core::Traits>,
            Option<&terri_core::SleepPressure>,
            Option<&terri_core::SelfPreservation>,
            Option<&terri_core::Wander>,
            Option<&Path>,
        ),
        (
            With<Agent>,
            Without<Target>,
            Without<Eating>,
            Without<Reserved>,
            Without<terri_core::AtWork>,
            Without<terri_core::Commuting>,
            Without<terri_core::ChainState>,
            Without<terri_core::chores::ChoreWork>,
            Without<crate::reading::ReadingJourney>,
            Without<crate::reading::PendingShift>,
            Without<crate::social_episode::requests::CommittedConversation>,
        ),
    >,
    people: Query<
        (
            Entity,
            &Position,
            &SimId,
            Has<Reserved>,
            &Needs,
            Option<&Eating>,
            Has<Socialising>,
            Has<terri_core::ChainState>,
            Has<crate::reading::ReadingJourney>,
            Has<terri_core::chores::ChoreWork>,
            Has<terri_core::Commuting>,
        ),
        (
            With<Agent>,
            Without<terri_core::AtWork>,
            Without<terri_core::Commuting>,
        ),
    >,
    objects: Query<(
        Entity,
        &Position,
        &SmartObject,
        Has<Reserved>,
        Option<&ObjectFacing>,
    )>,
) {
    let mut role_positions: Vec<Vec<(f32, f32)>> = vec![Vec::new(); content.0.roles.len()];
    for (_, position, placed, _, _) in objects.iter() {
        let definition = content.0.object(placed.0);
        for role in &definition.roles {
            if content.0.roles[*role as usize] == "prep_surface"
                && definition
                    .roles
                    .iter()
                    .any(|role| content.0.roles[*role as usize] == "dish_sink")
            {
                continue;
            }
            role_positions[*role as usize].push((position.x, position.y));
        }
    }

    let idle_threshold = content.0.tuning.idle_threshold;
    let contested_multiplier = content.0.tuning.contested_score_multiplier;

    let mut idle: Vec<(
        Entity,
        Position,
        Needs,
        Habituation,
        Personality,
        Relationships,
        Option<terri_core::Traits>,
        Option<terri_core::SleepPressure>,
        u8,
    )> = agents
        .iter()
        .filter(|(_, _, needs, queue, _, _, _, _, _, _, wander, path)| {
            queue.is_none_or(|queue| queue.is_empty())
                && ((path.is_none() && wander.is_none_or(|w| w.pause_ticks == 0))
                    || NeedId::ALL
                        .iter()
                        .any(|id| needs.get(*id) <= content.0.tuning.mood_critical_need_level))
        })
        .map(
            |(
                e,
                pos,
                needs,
                _,
                hab,
                personality,
                relationships,
                traits,
                pressure,
                instinct,
                _,
                _,
            )| {
                (
                    e,
                    *pos,
                    *needs,
                    hab.cloned().unwrap_or_default(),
                    personality.cloned().unwrap_or_default(),
                    relationships.cloned().unwrap_or_default(),
                    traits.cloned(),
                    pressure.copied(),
                    instinct.map_or(50, |value| value.0),
                )
            },
        )
        .collect();
    idle.sort_by_key(|(e, ..)| e.index());

    let mut placed_objects: Vec<(
        Entity,
        Position,
        SmartObject,
        bool,
        terri_core::Footprint,
        terri_data::Facing,
    )> = objects
        .iter()
        .map(|(e, pos, object, reserved, facing)| {
            (
                e,
                *pos,
                *object,
                reserved,
                crate::placed_footprint(content.0, object.0, facing),
                facing.map_or(content.0.object(object.0).base_facing, |f| f.0),
            )
        })
        .collect();
    placed_objects.sort_by_key(|(e, ..)| e.index());
    let furniture: Vec<_> = placed_objects
        .iter()
        .map(
            |(entity, position, placed, _, _, facing)| super::interpersonal::BoundaryFurniture {
                entity: *entity,
                position: *position,
                definition: placed.0,
                facing: *facing,
            },
        )
        .collect();
    let unseatable: std::collections::HashSet<_> = placed_objects
        .iter()
        .filter(|(_, pos, o, _, _, facing)| {
            content.0.object(o.0).id == "dining_table"
                && !placed_objects
                    .iter()
                    .any(|(_, chair, definition, _, _, front)| {
                        content.0.object(definition.0).id == "chair"
                            && crate::dining::setting_at(*pos, *facing, *chair, *front).is_some()
                    })
        })
        .map(|(e, ..)| *e)
        .collect();

    // The last field is the person's sleep state, which rules them out as a
    // chosen chat partner (issue 338).
    let mut company: Vec<(Entity, Position, SimId, bool, Needs, bool, bool)> = people
        .iter()
        .map(
            |(e, pos, id, reserved, needs, eating, talking, chain, reading, chore, commuting)| {
                let leaving_visitor = beds.gatherings.as_deref().is_some_and(|g| {
                    g.state
                        .on_lot_visitors
                        .iter()
                        .any(|v| v.sim == *id && v.leaving)
                });
                let eating_gathering_dinner =
                    beds.gatherings.as_deref().is_some_and(|g| g.has_diner(*id));
                (
                    e,
                    *pos,
                    *id,
                    reserved,
                    *needs,
                    eating.is_some()
                        || talking
                        || chain
                        || reading
                        || chore
                        || commuting
                        || leaving_visitor
                        || eating_gathering_dinner,
                    super::circadian::is_asleep(content.0, eating),
                )
            },
        )
        .collect();
    company.sort_by_key(|(e, ..)| e.index());

    let mut distance_fields: std::collections::HashMap<(i32, i32), Option<TileDistanceField>> =
        std::collections::HashMap::new();

    let mut claimed: Vec<Entity> = Vec::new();

    let mut decisions = Vec::new();
    let mut occupancy = beds.occupancy();
    let mut physical_places = beds.physical_places(&positions);
    for place in &physical_places {
        if let Some((owner, target, _, _)) = beds
            .targets
            .iter()
            .find(|(owner, _, _, agent)| *agent && owner.index_u32() == place.person)
        {
            if beds
                .definitions
                .get(target.object)
                .ok()
                .is_some_and(|object| {
                    crate::seating::seated_activity(content.0, object.0, target.interaction)
                        .is_some()
                })
            {
                occupancy.claim_endpoint(crate::seating::EndpointUse {
                    owner,
                    endpoint: place.endpoint,
                    kind: crate::seating::media_endpoint_kind(place),
                });
            }
        }
    }
    let mut reading_copies = std::collections::BTreeSet::new();
    for (
        agent,
        agent_pos,
        needs,
        habituation,
        personality,
        relationships,
        traits,
        pressure,
        instinct,
    ) in idle
    {
        if beds.protected_incoming(agent)
            || beds.episodes.rendezvous.contains_key(&agent)
            || beds
                .requests
                .requests
                .values()
                .any(|r| r.initiator == agent)
        {
            continue;
        }
        let sim_id = sim_ids.get(agent).ok().copied();
        let leaving_visitor = sim_id.is_some_and(|id| {
            beds.gatherings.as_deref().is_some_and(|g| {
                g.state
                    .on_lot_visitors
                    .iter()
                    .any(|v| v.sim == id && v.leaving)
            })
        });
        if claimed.contains(&agent)
            || leaving_visitor
            || sim_id.is_some_and(|id| {
                beds.card_games.as_deref().is_some_and(|cg| cg.has_sim(id))
                    || beds.gatherings.as_deref().is_some_and(|g| g.has_diner(id))
            })
        {
            commands
                .entity(agent)
                .remove::<Restless>()
                .remove::<terri_core::Wander>()
                .remove::<Blocked>();
            continue;
        }
        // The chronotype plus the held shift's kind offset, once per
        // decision rather than per candidate ([WS-sleep]).
        let sleep_offset = personality
            .chronotype_offset_ticks
            .saturating_add(rhythm.offset(agent));
        // What an illness changes in this decision: the drain every
        // forecast below multiplies in last, exactly 1 when well.
        let ill = match (illnesses.as_deref(), sim_ids.get(agent)) {
            (Some(illnesses), Ok(sim)) => {
                crate::illness::effects::effects(content.0, illnesses, *sim, clock.tick)
            }
            _ => crate::illness::effects::well(content.0),
        };
        let mut candidates: Vec<(Entity, u32, f32)> = Vec::new();
        let mut outcomes = std::collections::HashMap::new();
        let mut admissions = std::collections::HashMap::new();
        let mut routes = std::collections::HashMap::new();
        let mut media_plans = std::collections::HashMap::new();
        let mut risks = Vec::new();
        let deprivation = mortality
            .counts
            .binary_search_by_key(&agent.index_u32(), |row| row.0)
            .map_or(0, |at| mortality.counts[at].1);
        let (temperature, exploration) =
            super::autonomy::choice_parameters(&needs, &content.0.tuning);
        let from = (agent_pos.x.round() as i32, agent_pos.y.round() as i32);
        let distances = distance_fields
            .entry(from)
            .or_insert_with(|| build_distance_field(&grid, from))
            .as_ref();

        let mut waiting_rows: Vec<(Entity, f32, Option<crate::waiting::WaitingNeeds>)> = Vec::new();

        for (object, object_pos, placed, reserved, footprint, facing) in &placed_objects {
            let object = *object;
            if unseatable.contains(&object) {
                continue;
            }
            if crate::chores::object_claimed(
                chore_state.as_deref(),
                object.index_u32(),
                agent.index_u32(),
            ) {
                continue;
            }
            let contested = *reserved || claimed.contains(&object);
            let to = (object_pos.x.round() as i32, object_pos.y.round() as i32);
            let Some(field) = distances else {
                continue;
            };
            let definition = content.0.object(placed.0);
            let mut viewing = std::collections::HashMap::new();
            for (index, _) in definition.interactions.iter().enumerate() {
                if crate::seating::seated_activity(content.0, placed.0, index as u32).is_some() {
                    let device = furniture
                        .iter()
                        .find(|item| item.entity == object)
                        .expect("known seated device");
                    if let Some(plan) = crate::media::plan(
                        crate::media::Planning {
                            pack: content.0,
                            grid: &grid,
                            field,
                            objects: &furniture,
                            occupancy: &occupancy,
                        },
                        agent,
                        device,
                    ) {
                        viewing.insert(index as u32, plan);
                    }
                }
            }
            let perimeter_distance = field.distance_to_adjacent(to, *footprint);
            let Some(distance) = perimeter_distance
                .or_else(|| viewing.values().map(|plan| plan.access.distance).min())
            else {
                continue;
            };
            let distance = distance as f32;
            let access = Access::new(definition, &content.0.sleep_tag, *facing, to, field);
            for (index, advert) in definition.interactions.iter().enumerate() {
                let is_visitor = visitors.get(agent).is_ok();
                if advert.book_reading {
                    if is_visitor {
                        continue;
                    }
                    if let Some(choices) = reading
                        .as_ref()
                        .and_then(|r| r.0.get(&(agent, object, index as u32)))
                    {
                        if let Some(best) =
                            crate::reading::best_plan(choices, agent, &occupancy, &reading_copies)
                        {
                            outcomes.insert((object, index as u32), best.need_outcome.clone());
                            candidates.push((object, index as u32, best.score));
                            risks.push(best.risk);
                        }
                    }
                    continue;
                }
                let sleep =
                    !content.0.sleep_tag.is_empty() && advert.tags.contains(&content.0.sleep_tag);
                if is_visitor && sleep {
                    continue;
                }
                let media_requested =
                    crate::seating::media_activity(content.0, placed.0, index as u32).is_some();
                let media_plan = viewing.get(&(index as u32)).cloned();
                let target_use = Target {
                    object,
                    interaction: index as u32,
                };
                let available = match media_plan.as_ref().and_then(|plan| plan.seat) {
                    Some(_) if media_requested => {
                        occupancy.viewer_admissions(agent, target_use, advert.slots, true)
                    }
                    _ => occupancy.admissions(
                        content.0,
                        definition,
                        agent,
                        beds.identities.get(agent).ok().copied(),
                        target_use,
                        &beds.assignments,
                    ),
                };
                let reachable: Vec<_> = available
                    .into_iter()
                    .filter_map(|admission| {
                        (match (media_requested, media_plan.as_ref()) {
                            (_, Some(plan)) => Some(plan.access),
                            (true, None) => None,
                            (false, None) => access.for_admission(admission),
                        })
                        .map(|route| (admission, route))
                    })
                    .collect();
                let snack =
                    crate::domestic::interaction_chain(content.0, advert).map(|(_, chain)| chain);
                if snack.is_some_and(|chain| chain.id == crate::domestic::CLEANUP) {
                    continue;
                }
                if snack.is_some_and(|chain| {
                    chain.steps.iter().enumerate().any(|(i, step)| {
                        role_positions[step.role as usize].is_empty()
                            && !crate::dining::managed_step(content.0, chain, i as u32)
                    })
                }) {
                    continue;
                }
                let duration = advert.duration_for_model(&definition.id);
                let social_available = crate::social_company::solo_social(advert)
                    || media_plan.as_ref().is_some_and(|_| {
                        social_company.media_allowed(agent, object, index as u32, &relationships)
                    });
                let shared_available = advert.shared_activity.is_some()
                    && access
                        .nearest(false)
                        .and_then(|r| r.route.path(&grid, from))
                        .is_some_and(|steps| {
                            social_company.shared_allowed(
                                agent,
                                object,
                                index as u32,
                                &relationships,
                                steps.last().copied().unwrap_or(from),
                            )
                        });
                let seat_rate = media_plan
                    .as_ref()
                    .and_then(|plan| plan.lease.as_ref())
                    .and_then(|lease| lease.chair)
                    .and_then(|id| furniture.iter().find(|item| item.entity.index_u32() == id))
                    .map_or(0., |seat| {
                        content.0.object(seat.definition).seat_comfort_rate()
                    });
                let effective = crate::need_interactions::benefits(
                    content.0,
                    advert,
                    &needs,
                    social_available,
                    seat_rate,
                    shared_available,
                );
                let benefits = &effective;
                let tags = &advert.tags;
                let hab = habituation.get(placed.0, index as u32);
                let scale = benefit_scale(hab, content.0.tuning.habituation_floor)
                    * personality.disposition(placed.0, index as u32)
                    * super::trait_effects::disposition_multiplier(
                        traits.as_ref(),
                        content.0,
                        tags,
                    )
                    // Illness puts a housemate off exercise and swimming
                    // ([IL-effects] item 5); exactly 1 when well.
                    * ill.activity(tags)
                    * super::circadian::sleep_drive(
                        content.0,
                        &clock,
                        sleep_offset,
                        tags,
                        pressure.map_or(0, |p| p.ticks),
                    );
                let score_at = |distance: u32| {
                    let distance = distance as f32
                        + snack.map_or(0.0, |chain| chain_travel(chain, &role_positions));
                    let mut score = 0.0;
                    for (need_index, delta) in benefits {
                        if *delta > 0.
                            && *need_index as usize == NeedId::Social.index()
                            && !(social_available || shared_available)
                        {
                            continue;
                        }
                        let satisfaction = personality.satisfaction[*need_index as usize];
                        let company_scale = if *need_index as usize == NeedId::Social.index() {
                            let endpoint = media_plan
                                .as_ref()
                                .map(|p| p.physical_place(agent, object).endpoint)
                                .or_else(|| {
                                    access
                                        .nearest(false)
                                        .and_then(|r| r.route.path(&grid, from))
                                        .and_then(|steps| steps.last().copied())
                                })
                                .unwrap_or(from);
                            crate::social_company::social_scale(
                                advert,
                                social_company.proposed_scale(
                                    agent,
                                    object,
                                    index as u32,
                                    &relationships,
                                    endpoint,
                                ),
                            )
                        } else {
                            1.
                        };
                        let delta = scaled_delta(*delta, scale * satisfaction * company_scale);
                        let delta = crate::need_interactions::cap_delta(
                            content.0,
                            advert,
                            &needs,
                            *need_index,
                            delta,
                        );
                        let id = NeedId::ALL[*need_index as usize];
                        score += super::autonomy::need_score(
                            &needs,
                            id,
                            delta,
                            duration,
                            distance,
                            instinct,
                            &content.0.tuning,
                            ill.walk_ticks_per_tile,
                        );
                    }
                    // Attractiveness and survival risk both keep the authored
                    // delta and duration for a toilet, shower or bath, a
                    // designer's choice recorded in
                    // `docs/specs/2026-11-15-full-bathroom-use.md`. Only the
                    // forecast of the use's outcome plans its fill length.
                    let risk = super::autonomy::survival_penalty(
                        content.0,
                        &needs,
                        &personality,
                        &ill.need,
                        instinct,
                        benefits,
                        duration,
                        distance,
                        tags.contains(&content.0.sleep_tag),
                        deprivation,
                        mortality.enabled,
                        snack.is_some(),
                        ill.walk_ticks_per_tile,
                    );
                    score -= risk;
                    if let Some(phase) = &interpersonal {
                        score -= phase.object_cost(agent, object, tags);
                    }
                    (score, risk)
                };
                let chosen = reachable
                    .into_iter()
                    .map(|(admission, route)| {
                        let (score, risk) = score_at(route.distance);
                        (admission, route, score, risk)
                    })
                    .min_by(|a, b| {
                        let preference = |admission| match admission {
                            crate::beds::Admission::Sleep {
                                preference,
                                ordinal,
                            } => (preference, ordinal),
                            crate::beds::Admission::Exclusive
                            | crate::beds::Admission::Seat { .. } => {
                                (crate::beds::Preference::Unassigned, 0)
                            }
                        };
                        a.3.total_cmp(&b.3)
                            .then_with(|| preference(a.0).0.cmp(&preference(b.0).0))
                            .then_with(|| b.2.total_cmp(&a.2))
                            .then_with(|| preference(a.0).1.cmp(&preference(b.0).1))
                    });
                if let Some((admission, route, score, risk)) = chosen {
                    let distance = route.distance as f32
                        + snack.map_or(0., |chain| chain_travel(chain, &role_positions));
                    let outcome = if snack.is_some() {
                        super::critical_choices::recipe_outcome(
                            content.0,
                            &needs,
                            &personality,
                            &ill.need,
                            benefits,
                            duration,
                            distance,
                            ill.walk_ticks_per_tile,
                        )
                    } else {
                        let endpoint = media_plan
                            .as_ref()
                            .map(|p| p.physical_place(agent, object).endpoint)
                            .or_else(|| {
                                route
                                    .route
                                    .path(&grid, from)
                                    .and_then(|steps| steps.last().copied())
                            })
                            .unwrap_or(from);
                        let company_scale = social_company.proposed_scale(
                            agent,
                            object,
                            index as u32,
                            &relationships,
                            endpoint,
                        );
                        let effects = crate::need_interactions::physical::object_effects(
                            content.0,
                            advert,
                            &personality,
                            crate::need_interactions::physical::ObjectContext {
                                social_available: social_available || shared_available,
                                shared: shared_available,
                                seat_rate,
                                company: company_scale,
                            },
                        );
                        super::critical_choices::object_outcome(
                            content.0,
                            &needs,
                            &personality,
                            &ill.need,
                            advert,
                            effects,
                            super::critical_choices::travel_ticks(
                                distance,
                                ill.walk_ticks_per_tile,
                            ),
                            sleep,
                        )
                    };
                    outcomes.insert((object, index as u32), outcome);
                    candidates.push((object, index as u32, score));
                    risks.push(risk);
                    admissions.insert((object, index as u32), admission);
                    routes.insert((object, index as u32), route.route);
                    if let Some(plan) = media_plan {
                        media_plans.insert((object, index as u32), plan);
                    }
                } else if let Some(route) = access.nearest_for_action(sleep, advert.seat_use) {
                    let (score, _) = score_at(route.distance);
                    waiting_rows.push((
                        object,
                        contested_score(score, contested_multiplier),
                        Some(crate::waiting::effective_needs(
                            object,
                            benefits,
                            social_available || shared_available,
                        )),
                    ));
                }
            }

            let interactions_len = content.0.object(placed.0).interactions.len() as u32;
            if perimeter_distance.is_none() {
                continue;
            }
            let mut chain_row = 0u32;
            for chain in content.0.chains.iter() {
                if chain.advertised_by != placed.0 || !terri_data::is_pre_books_pack(content.0) {
                    continue;
                }
                let row = interactions_len + chain_row;
                chain_row += 1;
                if crate::domestic::hidden_chain(&chain.id)
                    || chain.id == crate::domestic::CLEANUP
                    || chain.steps.iter().enumerate().any(|(i, step)| {
                        role_positions[step.role as usize].is_empty()
                            && !crate::dining::managed_step(content.0, chain, i as u32)
                    })
                {
                    continue;
                }

                let total_duration: u32 = chain.steps.iter().map(|s| s.duration_ticks).sum();
                let legs = chain_travel(chain, &role_positions);

                let tags = super::chain::chain_tags(chain);
                let hab = habituation.get(placed.0, row);
                let scale = benefit_scale(hab, content.0.tuning.habituation_floor)
                    * personality.disposition(placed.0, row)
                    * super::trait_effects::disposition_multiplier(
                        traits.as_ref(),
                        content.0,
                        &tags,
                    )
                    * ill.activity(&tags);
                let mut score = 0.0;
                for (need_index, delta) in &chain.advertises {
                    // Cooking cannot promise company before diners actually sit together.
                    if *delta > 0. && *need_index as usize == NeedId::Social.index() {
                        continue;
                    }
                    let satisfaction = personality.satisfaction[*need_index as usize];
                    let delta = scaled_delta(*delta, scale * satisfaction);
                    let id = NeedId::ALL[*need_index as usize];
                    score += super::autonomy::need_score(
                        &needs,
                        id,
                        delta,
                        total_duration,
                        distance + legs,
                        instinct,
                        &content.0.tuning,
                        ill.walk_ticks_per_tile,
                    );
                }
                let risk = super::autonomy::survival_penalty(
                    content.0,
                    &needs,
                    &personality,
                    &ill.need,
                    instinct,
                    &chain.advertises,
                    total_duration,
                    distance + legs,
                    false,
                    deprivation,
                    mortality.enabled,
                    true,
                    ill.walk_ticks_per_tile,
                );
                score -= risk;
                let waiting_score = contested_score(score, contested_multiplier);
                if contested {
                    waiting_rows.push((
                        object,
                        waiting_score,
                        Some(crate::waiting::effective_needs(
                            object,
                            &chain.advertises,
                            false,
                        )),
                    ));
                }
                if !contested {
                    outcomes.insert(
                        (object, row),
                        super::critical_choices::recipe_outcome(
                            content.0,
                            &needs,
                            &personality,
                            &ill.need,
                            &chain.advertises,
                            total_duration,
                            distance + legs,
                            ill.walk_ticks_per_tile,
                        ),
                    );
                    candidates.push((object, row, score));
                    risks.push(risk);
                }
            }
        }

        // A chosen chat would give up at once, so it is not chosen at all.
        let chats_give_up =
            crate::social_episode::requests::gives_up_chosen_chat(&needs, &content.0.tuning);
        for (other, other_pos, other_id, reserved, _other_needs, busy, asleep) in &company {
            let other = *other;
            // A chosen chat would give up as soon as it waited on a sleeper,
            // so a sleeping partner is not chosen at all (issue 338).
            if other == agent
                || chats_give_up
                || *asleep
                || beds
                    .card_games
                    .as_deref()
                    .is_some_and(|cg| cg.has_sim(*other_id))
                || beds
                    .gatherings
                    .as_deref()
                    .is_some_and(|g| g.has_diner(*other_id))
            {
                continue;
            }
            // Autonomous requests can wait for current care, but a player
            // commitment already elected for either participant keeps priority.
            let contested = beds.protected_incoming(other)
                || beds.episodes.executions.contains_key(&other)
                || beds.protected_incoming(agent);
            let _ = (reserved, busy);
            let to = (other_pos.x.round() as i32, other_pos.y.round() as i32);
            let Some(distance) = distances
                .and_then(|field| field.distance_to_adjacent(to, terri_core::Footprint::SINGLE))
            else {
                continue;
            };
            let wait = beds.requests.delays.get(&other).copied().flatten();
            if wait.is_none() {
                continue;
            }
            let wait = wait.unwrap_or(0);
            let distance =
                distance as f32 + super::advertise::wait_tiles(wait, ill.walk_ticks_per_tile);

            let family = beds.identities.get(agent).ok().is_some_and(|id| {
                beds.family
                    .as_ref()
                    .is_some_and(|f| f.relation(id.0, other_id.0).is_some())
            });
            let relationship = crate::social_episode::benefit(
                relationships.feeling(*other_id),
                content.0.tuning.relationship_delta_scale,
                family,
            );
            for (index, advert) in content.0.social.iter().enumerate() {
                // A fight is never chosen for what it gives, because it
                // gives nothing (fights, issue 248); the fight trigger
                // owns that decision.
                if crate::fights::is_fight(advert) {
                    continue;
                }
                let scale = relationship
                    * super::trait_effects::disposition_multiplier(
                        traits.as_ref(),
                        content.0,
                        &advert.tags,
                    )
                    * ill.activity(&advert.tags);
                let mut score = 0.0;
                for (need_index, delta) in &advert.advertises {
                    let satisfaction = personality.satisfaction[*need_index as usize];
                    let need_scale = if *need_index as usize == NeedId::Social.index() {
                        scale
                    } else {
                        super::advertise::relationship_scale(
                            relationships.feeling(*other_id),
                            content.0.tuning.relationship_delta_scale,
                        ) * super::trait_effects::disposition_multiplier(
                            traits.as_ref(),
                            content.0,
                            &advert.tags,
                        ) * ill.activity(&advert.tags)
                    };
                    let delta = scaled_delta(*delta, need_scale * satisfaction);
                    let id = NeedId::ALL[*need_index as usize];
                    score += super::autonomy::need_score(
                        &needs,
                        id,
                        delta,
                        advert.duration_ticks,
                        distance,
                        instinct,
                        &content.0.tuning,
                        ill.walk_ticks_per_tile,
                    );
                }
                let risk = super::autonomy::survival_penalty(
                    content.0,
                    &needs,
                    &personality,
                    &ill.need,
                    instinct,
                    &advert.advertises,
                    advert.duration_ticks,
                    distance,
                    advert.tags.contains(&content.0.sleep_tag),
                    deprivation,
                    mortality.enabled,
                    false,
                    ill.walk_ticks_per_tile,
                );
                score -= risk;
                if let Some(phase) = &interpersonal {
                    score -= phase.social_cost(agent, other, index as u32, content.0);
                }
                if contested {
                    waiting_rows.push((other, contested_score(score, contested_multiplier), None));
                }
                if !contested {
                    let physical = crate::need_interactions::physical::conversation_effects(
                        &advert.advertises,
                        &personality,
                        relationship,
                        super::advertise::relationship_scale(
                            relationships.feeling(*other_id),
                            content.0.tuning.relationship_delta_scale,
                        ),
                        advert.duration_ticks,
                    );
                    outcomes.insert(
                        (other, index as u32),
                        super::critical_choices::predict_phases(
                            content.0,
                            &needs,
                            &personality,
                            &ill.need,
                            &[
                                super::critical_choices::Phase::Decay(
                                    super::critical_choices::travel_ticks(
                                        distance,
                                        ill.walk_ticks_per_tile,
                                    ),
                                ),
                                super::critical_choices::Phase::Active {
                                    ticks: advert.duration_ticks,
                                    effects: physical,
                                    action: None,
                                    asleep: false,
                                },
                            ],
                        ),
                    );
                    candidates.push((other, index as u32, score));
                    risks.push(risk);
                }
            }
        }

        crate::beds::prefer_assignments(&mut candidates, &mut risks, &admissions);

        // Concrete reading plans share the same crisis draw as other actions.
        // A second book draw could otherwise replace useful relief with an
        // unrelated title or seat after its probability had already been capped.
        let concrete_reading_enabled = content.0.tuning.autonomy.is_some()
            && NeedId::ALL
                .iter()
                .any(|id| needs.get(*id) <= content.0.tuning.mood_critical_need_level);
        let mut concrete_reading = std::collections::HashMap::new();
        let mut choice_outcomes = Vec::new();
        for ((object, interaction, score), risk) in std::mem::take(&mut candidates)
            .into_iter()
            .zip(std::mem::take(&mut risks))
        {
            let plans = concrete_reading_enabled
                .then(|| {
                    reading
                        .as_ref()
                        .and_then(|r| r.0.get(&(agent, object, interaction)))
                })
                .flatten();
            if let Some(plans) = plans {
                for plan in
                    crate::reading::representatives(plans, agent, None, &occupancy, &reading_copies)
                {
                    concrete_reading.insert(candidates.len(), plan.clone());
                    candidates.push((object, interaction, plan.score));
                    risks.push(plan.risk);
                    choice_outcomes.push(plan.need_outcome.clone());
                }
            } else {
                candidates.push((object, interaction, score));
                risks.push(risk);
                choice_outcomes.push(outcomes.remove(&(object, interaction)).unwrap_or_default());
            }
        }

        // Waiting targets and their interactions are sampled like available targets.
        let mut waiting_choices = Vec::new();
        for (target, score, waiting) in waiting_rows {
            let risk = super::autonomy::survival_penalty(
                content.0,
                &needs,
                &personality,
                &ill.need,
                instinct,
                &[],
                1,
                0.0,
                false,
                deprivation,
                mortality.enabled,
                false,
                ill.walk_ticks_per_tile,
            );
            waiting_choices.push((candidates.len(), waiting));
            candidates.push((target, u32::MAX - 1, score - risk));
            risks.push(risk);
        }
        let wander_risk = super::autonomy::survival_penalty(
            content.0,
            &needs,
            &personality,
            &ill.need,
            instinct,
            &[],
            wander_ticks(&content.0.tuning, ill.walk_ticks_per_tile),
            0.0,
            false,
            deprivation,
            mortality.enabled,
            false,
            ill.walk_ticks_per_tile,
        );
        candidates.push((agent, u32::MAX, idle_threshold - wander_risk));
        risks.push(wander_risk);
        choice_outcomes.resize_with(candidates.len(), Default::default);
        let probabilities = super::critical_choices::critical_choice_probabilities(
            &candidates,
            &risks,
            &choice_outcomes,
            &needs,
            content.0.tuning.mood_critical_need_level,
            content.0.tuning.autonomy,
            temperature,
            exploration,
            content.0.tuning.choice_probability_floor,
            // Issue 309: a housemate late for work because of Hunger or
            // Energy takes remedies at a rising share ([WL-ramp]).
            rhythm.lateness(agent, &needs, clock.tick),
        );
        let picked = super::autonomy::sample(&probabilities, &mut rng);
        decisions.push(super::autonomy::Decision {
            agent: agent.index_u32(),
            instinct,
            lowest_need: NeedId::ALL
                .iter()
                .map(|id| needs.get(*id))
                .fold(100.0, f32::min),
            critical_need_count: NeedId::ALL
                .iter()
                .filter(|id| needs.get(**id) <= content.0.tuning.mood_critical_need_level)
                .count() as u8,
            chosen: picked,
            relief_masks: choice_outcomes
                .iter()
                .map(|outcome| {
                    super::critical_choices::critical_relief_mask(
                        &needs,
                        outcome,
                        content.0.tuning.mood_critical_need_level,
                    )
                })
                .collect(),
            choices: candidates
                .iter()
                .zip(&risks)
                .zip(&probabilities)
                .map(|(((target, interaction, score), risk), probability)| {
                    (
                        target.index_u32(),
                        *interaction,
                        *score,
                        *risk,
                        *probability,
                    )
                })
                .collect(),
        });
        let (object, interaction, _) = candidates[picked];
        commands.entity(agent).remove::<Blocked>();
        if object != agent {
            // A critical-need replacement releases the previous targetless stroll.
            commands
                .entity(agent)
                .remove::<Path>()
                .remove::<terri_core::Wander>();
        }
        if interaction == u32::MAX - 1 {
            commands.entity(agent).remove::<Restless>().insert(Blocked);
            if let Some((_, Some(waiting))) = waiting_choices.iter().find(|(at, _)| *at == picked) {
                commands.entity(agent).insert(*waiting);
            }
            continue;
        }
        if object == agent {
            commands.entity(agent).insert(Restless);
            continue;
        }
        commands
            .entity(agent)
            .remove::<Restless>()
            .remove::<terri_core::Wander>();

        if people.get(object).is_ok() {
            claimed.push(agent);
            // Deferred component writes must not let a free recipient choose a
            // new errand later in this same pass. Existing care keeps priority.
            if beds.requests.delays.get(&object) == Some(&Some(0)) {
                claimed.push(object);
            }
            commands.queue(move |world: &mut World| {
                crate::social_episode::requests::enqueue(
                    world,
                    agent,
                    object,
                    interaction,
                    crate::social_episode::requests::ConversationOrigin::Autonomous,
                );
            });
            continue;
        }
        if let Ok((_, _, placed, _, _)) = objects.get(object) {
            if content
                .0
                .object(placed.0)
                .interactions
                .get(interaction as usize)
                .is_some_and(|a| a.book_reading)
            {
                let plan = if concrete_reading_enabled {
                    concrete_reading.remove(&picked)
                } else {
                    reading
                        .as_ref()
                        .and_then(|r| r.0.get(&(agent, object, interaction)))
                        .and_then(|choices| {
                            crate::reading::choose_plan(
                                choices,
                                agent,
                                None,
                                &occupancy,
                                &reading_copies,
                                &mut rng,
                                content.0,
                            )
                        })
                };
                if let Some(plan) = plan {
                    reading_copies.insert(plan.copy);
                    crate::reading::publish_plan(&mut occupancy, agent, &plan);
                    commands.queue(move |world: &mut World| {
                        crate::reading::commit_plan(
                            world,
                            agent,
                            Target {
                                object,
                                interaction,
                            },
                            None,
                            plan,
                        );
                    });
                }
                continue;
            }
            let interactions_len = content.0.object(placed.0).interactions.len() as u32;
            if let Some((global, _)) = content
                .0
                .object(placed.0)
                .interactions
                .get(interaction as usize)
                .and_then(|action| crate::domestic::interaction_chain(content.0, action))
            {
                claimed.push(agent);
                commands.entity(agent).insert(crate::recipe_actions::begin(
                    content.0,
                    placed.0,
                    interaction,
                    global,
                    object,
                ));
                continue;
            }
            if interaction >= interactions_len {
                let local = (interaction - interactions_len) as usize;
                if let Some((global, _)) = content
                    .0
                    .chains
                    .iter()
                    .enumerate()
                    .filter(|(_, chain)| chain.advertised_by == placed.0)
                    .nth(local)
                {
                    claimed.push(agent);
                    commands.entity(agent).insert(crate::recipe_actions::begin(
                        content.0,
                        placed.0,
                        interaction,
                        global,
                        object,
                    ));
                }
                continue;
            }
        }

        let (destination, footprint) =
            if let Ok((_, position, placed, _, facing)) = objects.get(object) {
                (
                    (position.x.round() as i32, position.y.round() as i32),
                    crate::placed_footprint(content.0, placed.0, facing),
                )
            } else if let Ok((_, position, ..)) = people.get(object) {
                (
                    (position.x.round() as i32, position.y.round() as i32),
                    terri_core::Footprint::SINGLE,
                )
            } else {
                continue;
            };
        let route = routes
            .get(&(object, interaction))
            .copied()
            .unwrap_or(Route::Perimeter {
                origin: destination,
                footprint,
            });
        let Some(steps) = reconstruct_winning_path(&grid, from, route)
            .and_then(|steps| route.bind_path(&grid, (agent_pos.x, agent_pos.y), steps))
        else {
            continue;
        };

        claimed.push(object);
        claimed.push(agent);
        let admission = admissions
            .get(&(object, interaction))
            .copied()
            .unwrap_or(crate::beds::Admission::Exclusive);
        occupancy.claim(
            agent,
            Target {
                object,
                interaction,
            },
            admission,
        );
        if people.get(object).is_ok() {
            commands.queue(move |world: &mut World| {
                crate::social_episode::commit_autonomous(world, agent, object, interaction, steps);
            });
            continue;
        }
        commands
            .entity(object)
            .remove::<terri_core::Wander>()
            .remove::<Restless>()
            .insert(Reserved);
        commands.entity(agent).insert((
            Target {
                object,
                interaction,
            },
            Path { steps, cursor: 0 },
        ));
        admission.apply(&mut commands.entity(agent));
        commands.queue(move |world: &mut World| {
            crate::seating::apply_admission(world, agent, admission)
        });
        if let Some(plan) = media_plans.remove(&(object, interaction)) {
            physical_places.retain(|d| d.person != agent.index_u32());
            let physical_place = plan.physical_place(agent, object);
            occupancy.claim_endpoint(crate::seating::EndpointUse {
                owner: agent,
                endpoint: physical_place.endpoint,
                kind: crate::seating::media_endpoint_kind(&physical_place),
            });
            if let Some(lease) = &plan.lease {
                let chair = furniture
                    .iter()
                    .find(|item| Some(item.entity.index_u32()) == lease.chair)
                    .expect("planned physical seat")
                    .entity;
                if let Some((_, ordinal)) = plan.seat {
                    occupancy.physical_seat_claim(agent, chair, ordinal, false);
                } else {
                    occupancy.physical_claim(agent, chair);
                }
            }
            physical_places.push(physical_place);
            commands
                .queue(move |world: &mut World| crate::seating::replace_media(world, agent, plan));
        }
    }
    commands.insert_resource(super::autonomy::DecisionTelemetry(decisions));
}

#[cfg(test)]
mod staged_snack_tests {
    use super::tests::{spawn_agent_with, spawn_object};
    use super::*;
    use crate::{test_content, Sim};

    fn snack_choice(counter_x: Option<f32>, death_enabled: bool) -> Option<(f32, f32)> {
        let pack = terri_data::pack();
        let mut sim: Sim = test_content::sim_with(16, 16, pack);
        let fridge = spawn_object(&mut sim, 2.0, 1.0, pack.find("fridge").unwrap());
        if let Some(x) = counter_x {
            spawn_object(&mut sim, x, 1.0, pack.find("counter").unwrap());
        }
        let mut needs = Needs::all_at(100.0);
        needs.set(NeedId::Hunger, 0.0);
        let agent = spawn_agent_with(&mut sim, 1.0, 1.0, needs);
        sim.world_mut()
            .entity_mut(agent)
            .insert(terri_core::SelfPreservation(100));
        sim.world_mut()
            .insert_resource(terri_core::save::SavedMortality {
                enabled: death_enabled,
                counts: vec![(agent.index_u32(), pack.tuning.death_after_ticks - 20)],
                deaths: vec![],
            });
        sim.tick();
        let decision = &sim
            .world()
            .resource::<super::super::autonomy::DecisionTelemetry>()
            .0[0];
        let choices: Vec<_> = decision
            .choices
            .iter()
            .filter(|choice| choice.0 == fridge.index_u32() && choice.1 == 0)
            .collect();
        assert!(choices.len() <= 1, "snacks have one visible candidate");
        choices.first().map(|choice| (choice.2, choice.3))
    }

    #[test]
    fn staged_snack_risk_waits_for_terminal_recovery_and_includes_counter_travel() {
        let near = snack_choice(Some(6.0), true).unwrap();
        let far = snack_choice(Some(14.0), true).unwrap();
        assert!(
            near.1 > 0.0,
            "adjacent fridge cannot feed a Sim before prep and eating finish"
        );
        assert!(
            far.1 > near.1,
            "travel to the preparation counter delays recovery further"
        );
        let harmless = snack_choice(Some(6.0), false).unwrap();
        assert_eq!(harmless.1, 0.0);
        assert!(
            harmless.0 > near.0,
            "the late recovery penalty lowers the actual candidate score"
        );
    }

    #[test]
    fn staged_snack_is_ineligible_without_a_preparation_counter() {
        assert!(snack_choice(None, false).is_none());
        assert!(snack_choice(Some(6.0), false).is_some());
    }
}

#[cfg(test)]
mod intent_tests {
    //! [D-3]'s autonomy override, tested end to end through the running
    //! schedule rather than by calling [`serve_intents`] directly.
    //!
    //! Every fixture here runs at `tests::DECISIVE_TEMPERATURE`
    //! wherever it names an autonomous winner, for the reason that
    //! constant documents: selection is a weighted draw, so "autonomy
    //! would have picked the fridge" is a statement about one roll of the
    //! dice unless the loser's utility weight is negligible beside the
    //! exploration share it always keeps. Each such test asserts that
    //! precondition with `assert_decisive` rather than assuming it, and
    //! most also RUN the control - the same world with no intent queued -
    //! so that "the intent won" is measured against what actually happens
    //! without one rather than against a prediction. `assert_decisive`
    //! does not see the critical-need cap its doc describes, so a fixture
    //! whose housemate has a critical need that some candidate relieves
    //! must make its scoring winner one of those candidates.

    use super::tests::{
        action_threshold, assert_decisive, decisive_pack, def, object_of_width, planned_route,
        spawn_agent, spawn_agent_with, spawn_object, walk_tiles,
    };
    use super::*;
    use crate::test_content;
    use crate::Sim;
    use terri_core::{Intent, IntentQueue, NEED_MAX};
    use terri_data::ContentPack;

    /// The two objects every fixture below chooses between: a fridge on
    /// the agent's right that autonomy wants, and a bed on its left that
    /// it does not.
    ///
    /// They advertise DIFFERENT needs on purpose. An intent that beat a
    /// candidate advertising the same need would only show that the
    /// override outranks a rival for the same appetite; the point of
    /// [D-3] is that it outranks whatever the sim thought was most
    /// urgent, full stop.
    const DELTA: f32 = 40.0;
    const DURATION: u32 = 15;
    const AGENT_AT: (f32, f32) = (8.0, 8.0);
    const FRIDGE_AT: (f32, f32) = (11.0, 8.0);
    const BED_AT: (f32, f32) = (2.0, 8.0);
    /// Hunger and energy levels that survive one tick of decay as
    /// deficits of exactly 0.8 and 0.5. The spawn helper adds one tick's
    /// worth of each need's OWN rate, because the rates differ.
    const HUNGRY: f32 = 20.0;
    const RESTED_ENOUGH: f32 = 50.0;

    fn directed_content() -> &'static ContentPack {
        decisive_pack(vec![
            test_content::object("fridge", &[(NeedId::Hunger, DELTA)], DURATION),
            test_content::object("bed", &[(NeedId::Energy, DELTA)], DURATION),
        ])
    }

    /// Needs leaving the agent hungrier than it is tired, so autonomy has
    /// an unambiguous preference for the fridge.
    fn hungry_and_tired() -> Needs {
        let mut needs = Needs::all_at(NEED_MAX);
        needs.set(
            NeedId::Hunger,
            HUNGRY + test_content::decay_per_tick(NeedId::Hunger),
        );
        needs.set(
            NeedId::Energy,
            RESTED_ENOUGH + test_content::decay_per_tick(NeedId::Energy),
        );
        needs
    }

    /// The world both halves of the core test share: a bed the agent
    /// walks past and a fridge it wants.
    ///
    /// **The bed is spawned FIRST**, so it holds the lower entity index
    /// and therefore the first probability bucket. Any mutation that
    /// flattens the two scores into a tie hands the bed the autonomous
    /// win, which fails the control run rather than passing on a tie the
    /// fixture never meant to create.
    fn two_object_scenario() -> (Sim, Entity, Entity, Entity) {
        let content = directed_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let bed = spawn_object(&mut sim, BED_AT.0, BED_AT.1, def(content, "bed"));
        let fridge = spawn_object(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, def(content, "fridge"));
        let agent = spawn_agent_with(&mut sim, AGENT_AT.0, AGENT_AT.1, hungry_and_tired());
        (sim, bed, fridge, agent)
    }

    /// Puts one intent at the back of `agent`'s queue, giving it a queue
    /// if it has never been directed before.
    ///
    /// This is what `drain_commands` will do in Task 5. An agent does not
    /// carry an `IntentQueue` until something directs it, so the absent
    /// case is the normal one rather than an edge case.
    fn queue_intent(sim: &mut Sim, agent: Entity, object: Entity, interaction: u32) {
        let intent = Intent {
            cleanup: None,
            chore: None,
            object,
            interaction,
        };
        let mut entity = sim.world_mut().entity_mut(agent);
        if let Some(mut queue) = entity.get_mut::<IntentQueue>() {
            queue.push(intent);
            return;
        }
        entity.insert(IntentQueue::from_intents(vec![intent]));
    }

    fn queue_of(sim: &Sim, agent: Entity) -> &IntentQueue {
        sim.world()
            .get::<IntentQueue>(agent)
            .expect("the agent must have been directed at least once")
    }

    fn target_of(sim: &Sim, agent: Entity) -> Option<Target> {
        sim.world().get::<Target>(agent).copied()
    }

    /// **The footprint reaches `serve_intents` too**, which is a *separate*
    /// call to `find_path_adjacent` in a separate system: a player clicking a
    /// wide object must get the same arrival tile autonomy would have chosen,
    /// and a footprint dropped from one of the two call sites leaves the other
    /// one green. `selection_paths_beside_a_wide_objects_far_edge_rather_than_round_to_its_origin`
    /// in `tests` is the other half, and carries the geometry.
    ///
    /// The agent is spawned SATISFIED, so autonomy scores the object below
    /// `action_threshold` and would never target it. The control run measures
    /// that rather than predicting it: no intent, no `Target`. It checks the
    /// `Target` rather than the path because `wander` does hand a restless
    /// agent a `Path` - a wander is a path from nowhere in particular, and
    /// only `serve_intents` and `select_action` write a `Target`.
    #[test]
    fn a_directed_sim_paths_beside_a_wide_objects_far_edge_as_well() {
        let content = decisive_pack(vec![object_of_width(2)]);

        let mut control = test_content::sim_with(16, 16, content);
        spawn_object(&mut control, 4.0, 8.0, def(content, "wide"));
        let idle = spawn_agent(&mut control, 10.0, 8.0, NEED_MAX);
        control.tick();
        assert!(
            target_of(&control, idle).is_none(),
            "a satisfied agent must not target the object on its own, or the \
             route below could be autonomy's rather than the player's"
        );

        let mut sim = test_content::sim_with(16, 16, content);
        let object = spawn_object(&mut sim, 4.0, 8.0, def(content, "wide"));
        let agent = spawn_agent(&mut sim, 10.0, 8.0, NEED_MAX);
        queue_intent(&mut sim, agent, object, 0);
        sim.tick();

        assert_eq!(
            target_of(&sim, agent).map(|t| t.object),
            Some(object),
            "the intent must have been served"
        );
        let route = planned_route(&sim, agent);
        assert_eq!(
            *route.last().unwrap(),
            (6, 8),
            "a directed sim must stop beside the object's FAR tile too; a \
             1x1 footprint here sends it to (5, 8), onto the object. Got \
             {route:?}"
        );
        assert_eq!(route.len(), 4, "which is four tiles, not five");
    }

    /// Ticks until the agent is mid-interaction, or fails loudly.
    fn tick_until_eating(sim: &mut Sim, agent: Entity) -> Eating {
        for _ in 0..400 {
            sim.tick();
            if let Some(eating) = sim.world().get::<Eating>(agent) {
                return *eating;
            }
        }
        panic!("the agent must reach its object and begin interacting");
    }

    /// The scores autonomy computes for the two objects at the deficits
    /// the fixture produces, restated here rather than read out of the
    /// system so that a mutation of the metric does not follow them.
    fn fridge_and_bed_scores(sim: &Sim, agent: Entity) -> (f32, f32) {
        let needs = sim
            .world()
            .get::<Needs>(agent)
            .expect("the agent must still have Needs");
        (
            score_advertisement(
                needs.deficit(NeedId::Hunger),
                DELTA,
                DURATION,
                walk_tiles(AGENT_AT, FRIDGE_AT),
                4,
            ),
            score_advertisement(
                needs.deficit(NeedId::Energy),
                DELTA,
                DURATION,
                walk_tiles(AGENT_AT, BED_AT),
                4,
            ),
        )
    }

    /// Asserts the fixture really does give autonomy an unambiguous
    /// preference for the fridge, at the numbers the run just produced.
    ///
    /// Without this the milestone's headline test would be satisfiable by
    /// a world in which the bed was the autonomous choice anyway, which
    /// is [L34] in the shape this milestone can most easily produce:
    /// selection is probabilistic now, so "autonomy would have picked the
    /// fridge" is a claim about a distribution unless the fixture makes
    /// it a certainty.
    fn assert_autonomy_prefers_the_fridge(sim: &Sim, agent: Entity) {
        let (fridge_score, bed_score) = fridge_and_bed_scores(sim, agent);
        assert!(
            bed_score > action_threshold(),
            "the BED must be worth doing on its own, or the intent below \
             beats an option autonomy had already excluded and this proves \
             nothing about overriding a choice; got {bed_score}"
        );
        assert!(
            fridge_score > bed_score,
            "autonomy must prefer the fridge, or there is nothing for the \
             intent to override; {fridge_score} vs {bed_score}"
        );
        assert_decisive(fridge_score, bed_score);
    }

    #[test]
    fn a_queued_intent_suppresses_autonomy() {
        // **The test the task exists for.** Directing a sim must beat
        // autonomy or clicking feels ignored, so `select_action` runs only
        // for agents whose queue is empty and `serve_intents` turns the
        // front intent into the target instead.
        //
        // The control run is not decoration. Selection is a weighted draw
        // since M1c, so "autonomy alone would have picked the fridge" is a
        // statement about probability rather than about this world - and a
        // fixture in which the bed won anyway would make the assertion
        // below true for entirely the wrong reason. The control run is the
        // same world with the same seed and one difference, which is
        // docs/testing-protocol.md rule 4 applied to a whole system.
        let (mut control, _, control_fridge, control_agent) = two_object_scenario();
        control.tick();
        assert_autonomy_prefers_the_fridge(&control, control_agent);
        assert_eq!(
            target_of(&control, control_agent).map(|t| t.object),
            Some(control_fridge),
            "with no intent queued the sim must go to the fridge, or the \
             fixture is not one in which an intent has anything to override"
        );

        let (mut sim, bed, fridge, agent) = two_object_scenario();
        queue_intent(&mut sim, agent, bed, 0);

        sim.tick();

        assert_autonomy_prefers_the_fridge(&sim, agent);
        let target = target_of(&sim, agent).expect("a target was chosen");
        assert_eq!(
            target.object, bed,
            "the queued intent must win over autonomy; the fridge winning \
             means selection still ran for a directed agent"
        );
        assert_eq!(target.interaction, 0);
        assert!(
            sim.world().get::<Reserved>(bed).is_some(),
            "the directed object must be reserved, or another agent could \
             be sent to the same slot"
        );
        assert!(
            sim.world().get::<Reserved>(fridge).is_none(),
            "the object autonomy wanted must be left free"
        );
        assert!(
            sim.world().get::<Path>(agent).is_some(),
            "the sim must actually set off for the bed"
        );
    }

    #[test]
    fn a_sim_waiting_for_a_reserved_object_does_not_fall_back_to_autonomy() {
        // **The only test that can see `select_action`'s empty-queue
        // filter**, and it exists because every other test in this module
        // would stay green with that filter deleted.
        //
        // The reason is worth stating rather than discovering later.
        // `serve_intents` runs first and normally converts the intent into
        // a `Target`, and `select_action`'s query already excludes an
        // agent that has one - so the suppression is achieved twice over
        // and the explicit filter never decides anything. The exception is
        // an intent that could not be served THIS tick: the object is
        // reserved by somebody else, so the sim waits, and for that one
        // tick it has no target, no interaction, and an instruction it
        // still means to carry out. Delete the filter and it wanders off
        // to the fridge instead.
        //
        // Both halves are asserted. Waiting is not the same as doing
        // nothing at all, so the control run below shows the sim would
        // have acted.
        let content = directed_content();

        let build = || {
            let mut sim = test_content::sim_with(16, 16, content);
            let bed = spawn_object(&mut sim, BED_AT.0, BED_AT.1, def(content, "bed"));
            let fridge = spawn_object(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, def(content, "fridge"));
            let agent = spawn_agent_with(&mut sim, AGENT_AT.0, AGENT_AT.1, hungry_and_tired());
            // Somebody else is using the bed. One sim ships in M1b, so
            // the reservation is placed directly rather than by spawning
            // a second agent to make it - what matters to `serve_intents`
            // is that the marker is there and is not this agent's.
            sim.world_mut().entity_mut(bed).insert(Reserved);
            (sim, bed, fridge, agent)
        };

        let (mut control, _, control_fridge, control_agent) = build();
        control.tick();
        assert_eq!(
            target_of(&control, control_agent).map(|t| t.object),
            Some(control_fridge),
            "with no intent queued the sim must take the fridge, or \
             'it did not fall back to autonomy' is satisfied by a world \
             where autonomy had nothing to offer"
        );

        let (mut sim, bed, fridge, agent) = build();
        queue_intent(&mut sim, agent, bed, 0);

        sim.tick();

        assert_eq!(
            target_of(&sim, agent),
            None,
            "a sim waiting its turn must not be handed a different object; \
             autonomy ran for an agent that is under orders"
        );
        assert!(
            sim.world().get::<Reserved>(fridge).is_none(),
            "the fridge must be left free, since nothing chose it"
        );
        assert!(
            sim.world().get::<Path>(agent).is_none(),
            "the sim must stand and wait rather than set off somewhere"
        );
        assert!(
            sim.world().get::<Restless>(agent).is_none(),
            "a sim under orders is not a sim with nothing to do; a \
             `Restless` marker here would send it wandering while it waits"
        );
        assert_eq!(
            queue_of(&sim, agent).front(),
            Some(Intent {
                cleanup: None,
                chore: None,
                object: bed,
                interaction: 0,
            }),
            "the intent must be KEPT: a reservation ends on its own, so \
             discarding it would silently ignore a click on a busy object"
        );
    }

    /// The `serve_intents` writer of `Blocked`.
    ///
    /// A player clicked an object somebody else is using. The sim keeps the
    /// instruction and waits, which is the most literal reading of that
    /// marker's name, and this is the **only** place a DIRECTED agent can get
    /// it: `select_action` filters directed agents out before it scores
    /// anything, so it never writes either marker for them. That is why the
    /// marker has two writers where `Restless` has one - see `Blocked` for
    /// why the reason `Restless` needs a single writer does not apply here.
    #[test]
    fn an_unreachable_reserved_item_is_not_a_waiting_order() {
        let content = directed_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let bed = spawn_object(&mut sim, BED_AT.0, BED_AT.1, def(content, "bed"));
        let agent = spawn_agent_with(&mut sim, AGENT_AT.0, AGENT_AT.1, hungry_and_tired());
        sim.world_mut().entity_mut(bed).insert(Reserved);
        queue_intent(&mut sim, agent, bed, 0);
        for y in 0..16 {
            for x in 0..16 {
                if (x as f32, y as f32) != AGENT_AT {
                    sim.world_mut()
                        .resource_mut::<TileGrid>()
                        .set_blocked(x, y, true);
                }
            }
        }
        sim.tick();
        assert!(sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(agent)
            .is_none());
        assert!(sim.world().get::<IntentQueue>(agent).unwrap().is_empty());
    }

    #[test]
    fn a_sim_waiting_for_a_reserved_object_is_marked_blocked() {
        let content = directed_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let bed = spawn_object(&mut sim, BED_AT.0, BED_AT.1, def(content, "bed"));
        spawn_object(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, def(content, "fridge"));
        let agent = spawn_agent_with(&mut sim, AGENT_AT.0, AGENT_AT.1, hungry_and_tired());
        // Somebody else is using the bed. The marker is placed directly
        // rather than by spawning a second agent to make it: what
        // `serve_intents` reads is that the marker is there and is not this
        // agent's own.
        sim.world_mut().entity_mut(bed).insert(Reserved);
        queue_intent(&mut sim, agent, bed, 0);

        sim.tick();
        assert_eq!(
            sim.world()
                .get::<crate::waiting::WaitingNeeds>(agent)
                .map(|w| w.0),
            Some(1 << NeedId::Energy.index())
        );

        assert!(
            sim.world().get::<Target>(agent).is_none(),
            "the sim must be waiting, or this test is not about waiting"
        );
        assert!(
            sim.world().get::<Blocked>(agent).is_some(),
            "a sim standing still because the object it was told to use is \
             somebody else's is the definition of blocked"
        );
        assert!(
            sim.world().get::<Restless>(agent).is_none(),
            "it is under orders, so it is not a sim out of ideas"
        );
    }

    /// The clearing half, which the test above cannot see.
    ///
    /// A marker that is only ever set accumulates, and a sim that has since
    /// been handed its object would carry a claim that somebody else has it.
    /// The removal sits at the top of the loop and the insert in the waiting
    /// branch, which works because `Commands` are a queue applied in order.
    #[test]
    fn a_blocked_sim_stops_being_blocked_when_its_object_frees_up() {
        let content = directed_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let bed = spawn_object(&mut sim, BED_AT.0, BED_AT.1, def(content, "bed"));
        spawn_object(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, def(content, "fridge"));
        let agent = spawn_agent_with(&mut sim, AGENT_AT.0, AGENT_AT.1, hungry_and_tired());
        sim.world_mut().entity_mut(bed).insert(Reserved);
        queue_intent(&mut sim, agent, bed, 0);

        sim.tick();
        assert!(
            sim.world().get::<Blocked>(agent).is_some(),
            "precondition: it must be blocked while the bed is somebody \
             else's, or the release below proves nothing"
        );

        sim.world_mut().entity_mut(bed).remove::<Reserved>();
        sim.tick();

        assert!(sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(agent)
            .is_none());
        assert_eq!(
            sim.world().get::<Target>(agent).map(|t| t.object),
            Some(bed),
            "the sim must get the bed once nobody else holds it"
        );
        assert!(
            sim.world().get::<Blocked>(agent).is_none(),
            "a sim walking to the object it asked for is blocked by nobody"
        );
    }

    #[test]
    fn a_queued_intent_preempts_an_interaction_already_under_way() {
        // **The feel decision this task had to make.** The alpha pass
        // measured a 24-second sleep, so an intent that queued behind a
        // running interaction would leave a click with no visible
        // response for half a minute - which is the failure [D-3] exists
        // to prevent, arriving by a different route. An in-progress
        // autonomous action is still autonomy, so the intent takes over.
        //
        // The agent is spawned ON the fridge so it is mid-meal after one
        // tick, and the remaining duration is asserted before the intent
        // is queued: without that, "the interaction ended" would be
        // satisfied by it simply having run out.
        let content = directed_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let bed = spawn_object(&mut sim, BED_AT.0, BED_AT.1, def(content, "bed"));
        let fridge = spawn_object(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, def(content, "fridge"));
        let agent = spawn_agent_with(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, hungry_and_tired());

        let eating = tick_until_eating(&mut sim, agent);
        assert_eq!(
            target_of(&sim, agent).map(|t| t.object),
            Some(fridge),
            "the sim must have chosen the fridge for itself"
        );
        assert!(
            eating.remaining_ticks > 1,
            "the interaction must have real time left on it, or 'it \
             stopped' is satisfied by it finishing on its own; got {}",
            eating.remaining_ticks
        );
        assert!(
            sim.world().get::<Reserved>(fridge).is_some(),
            "the fridge must be reserved before the intent arrives, or the \
             release below is unobservable"
        );

        queue_intent(&mut sim, agent, bed, 0);
        sim.tick();

        assert!(
            sim.world().get::<Eating>(agent).is_none(),
            "the interaction under way must be abandoned; a sim that \
             finishes its meal first leaves the player's click looking lost"
        );
        assert_eq!(
            target_of(&sim, agent).map(|t| t.object),
            Some(bed),
            "the intent must become the new target"
        );
        assert!(
            sim.world().get::<Reserved>(fridge).is_none(),
            "the abandoned object's reservation must be released, or the \
             fridge is claimed for ever by a sim that walked away from it"
        );
        assert!(
            sim.world().get::<Reserved>(bed).is_some(),
            "the newly directed object must be reserved"
        );
    }

    #[test]
    fn a_queued_intent_preempts_a_wander() {
        // A wandering sim is not idle in the old sense: it holds a `Path`
        // and it is `Restless`, and neither of those clears itself while
        // it walks. So "the intent beats autonomy" has to be shown
        // against a stroll as well as against a meal - [D-5] made this a
        // live state on almost every free tick, and the two are reached by
        // different branches of `serve_intents`.
        //
        // A sated sim has nothing worth doing, which is exactly the
        // condition `wander` waits for.
        let content = directed_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let bed = spawn_object(&mut sim, BED_AT.0, BED_AT.1, def(content, "bed"));
        let _fridge = spawn_object(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, def(content, "fridge"));
        let agent = spawn_agent_with(&mut sim, AGENT_AT.0, AGENT_AT.1, Needs::all_at(NEED_MAX));

        // Tick until the sim is genuinely mid-stroll rather than assuming
        // it is: a path with no target is what a wander looks like from
        // outside.
        let mut wandering = false;
        for _ in 0..40 {
            sim.tick();
            if sim.world().get::<Path>(agent).is_some() && target_of(&sim, agent).is_none() {
                wandering = true;
                break;
            }
        }
        assert!(
            wandering,
            "the sated sim must be wandering before the intent arrives, or \
             this test is a second copy of the suppression one"
        );
        assert!(
            sim.world().get::<Restless>(agent).is_some(),
            "a wandering sim carries `Restless`, and that marker is what \
             the intent has to clear"
        );

        queue_intent(&mut sim, agent, bed, 0);
        sim.tick();

        assert_eq!(
            target_of(&sim, agent).map(|t| t.object),
            Some(bed),
            "the intent must interrupt the stroll on the very next tick"
        );
        assert!(
            sim.world().get::<Restless>(agent).is_none(),
            "a directed sim is not a sim with nothing to do; leaving \
             `Restless` set means it would be sent for another stroll the \
             moment the walk ends"
        );

        // And it actually gets there, which is what rules out a target
        // that is overwritten by a fresh wander a few ticks later.
        let eating = tick_until_eating(&mut sim, agent);
        assert_eq!(
            eating.object,
            def(content, "bed"),
            "the sim must arrive at the object the player picked"
        );
    }

    #[test]
    fn completing_a_directed_interaction_pops_the_intent_and_returns_the_sim_to_autonomy() {
        // The other end of the intent's life. [D-3] says an intent
        // suppresses autonomy "until it completes or is cancelled", so the
        // front entry has to survive the whole walk and the whole
        // interaction and then go.
        //
        // Two failures this rules out, and they are opposite. Popping too
        // early - on arrival, say - would let autonomy re-decide mid-meal.
        // Never popping would make one click a loop: the sim would finish,
        // be re-served the same intent, and use the bed for ever while the
        // player wondered why it was ignoring a fridge three tiles away.
        let (mut sim, bed, fridge, agent) = two_object_scenario();
        queue_intent(&mut sim, agent, bed, 0);

        sim.tick();
        assert_eq!(
            queue_of(&sim, agent).len(),
            1,
            "the intent must survive being served; it is the sim's \
             standing commitment, not a one-tick trigger"
        );

        let eating = tick_until_eating(&mut sim, agent);
        assert_eq!(eating.object, def(content_of(&sim), "bed"));
        assert_eq!(
            queue_of(&sim, agent).len(),
            1,
            "the intent must still be held while the interaction runs"
        );

        // Run the interaction out. The bound is a runaway detector rather
        // than an assertion about duration, which [D-4] made a sampled
        // value.
        let mut finished = false;
        for _ in 0..1024 {
            sim.tick();
            if sim.world().get::<Eating>(agent).is_none() {
                finished = true;
                break;
            }
        }
        assert!(finished, "the directed interaction must terminate");
        assert!(
            queue_of(&sim, agent).is_empty(),
            "completing the interaction must pop the intent, or one click \
             becomes a loop"
        );

        // Autonomy resumes, and it resumes on the thing it wanted all
        // along. Hunger has only grown while the sim slept.
        let mut chose_the_fridge = false;
        for _ in 0..200 {
            sim.tick();
            if target_of(&sim, agent).map(|t| t.object) == Some(fridge) {
                chose_the_fridge = true;
                break;
            }
        }
        assert!(
            chose_the_fridge,
            "the sim must choose for itself again once the intent is done; \
             still being pinned to the bed means the queue never emptied"
        );
        assert!(
            sim.world().get::<Reserved>(bed).is_none(),
            "the finished object must be released"
        );
    }

    /// The pack a running sim is reading, for tests that need to resolve a
    /// definition id after the world is built.
    fn content_of(sim: &Sim) -> &'static ContentPack {
        sim.world().resource::<Content>().0
    }

    #[test]
    fn an_intent_to_an_unreachable_object_is_dropped_so_the_sim_does_not_stall() {
        // An intent that can never be served must not suppress autonomy
        // for ever. The sim would stand still while its needs drained,
        // with no panic and no log - [L17]'s frozen agent, reached by a
        // click instead of by a bad distance metric.
        //
        // Dropping it in the same tick is what lets autonomy pick up
        // immediately, which is the observable half: "the queue is empty"
        // alone would also be satisfied by a queue that never took the
        // intent at all.
        const AGENT_AT: (f32, f32) = (5.0, 3.0);
        const SEALED_AT: (f32, f32) = (9.0, 3.0);
        const REACHABLE_AT: (f32, f32) = (2.0, 3.0);

        let content = test_content::pack(vec![test_content::object(
            "identical",
            &[(NeedId::Hunger, DELTA)],
            DURATION,
        )]);
        let mut sim = test_content::sim_with(11, 7, content);
        {
            let mut grid = sim
                .world_mut()
                .get_resource_mut::<TileGrid>()
                .expect("Sim::new inserts a TileGrid");
            for y in 0..7 {
                grid.set_blocked(8, y, true);
            }
        }
        let identical = def(content, "identical");
        let sealed = spawn_object(&mut sim, SEALED_AT.0, SEALED_AT.1, identical);
        let reachable = spawn_object(&mut sim, REACHABLE_AT.0, REACHABLE_AT.1, identical);
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, HUNGRY);

        // Precondition: the sealed object really is sealed, and the other
        // really is not.
        let grid = sim.world().resource::<TileGrid>();
        assert_eq!(
            grid.find_path((5, 3), (9, 3)),
            None,
            "the intended object must be genuinely unreachable"
        );
        assert!(grid.find_path((5, 3), (2, 3)).is_some());

        queue_intent(&mut sim, agent, sealed, 0);
        sim.tick();

        assert!(
            queue_of(&sim, agent).is_empty(),
            "an intent nothing can ever serve must be dropped, or the sim \
             stands still for ever while its needs drain"
        );
        assert_eq!(
            target_of(&sim, agent).map(|t| t.object),
            Some(reachable),
            "autonomy must pick up in the same tick the intent is dropped"
        );
    }

    #[test]
    fn an_intent_naming_a_despawned_object_is_dropped_rather_than_panicking() {
        // The index a `UseObject` command carries comes from JavaScript
        // and is resolved to an `Entity` at the boundary, but an entity
        // that was alive when the command was enqueued can be gone by the
        // time the intent reaches the front of the queue. A panic inside
        // the WASM module traps it for the rest of the page's life, so
        // this must be a no-op rather than a crash ([L12], and the same
        // reasoning as `spawn_object`'s rejection path).
        let content = test_content::pack(vec![test_content::object(
            "identical",
            &[(NeedId::Hunger, DELTA)],
            DURATION,
        )]);
        let mut sim = test_content::sim_with(16, 16, content);
        let identical = def(content, "identical");
        let doomed = spawn_object(&mut sim, BED_AT.0, BED_AT.1, identical);
        let survivor = spawn_object(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, identical);
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, HUNGRY);

        queue_intent(&mut sim, agent, doomed, 0);
        assert!(
            sim.world_mut().despawn(doomed),
            "the object must actually be despawned or this test is about a \
             live entity"
        );

        sim.tick();

        assert!(
            queue_of(&sim, agent).is_empty(),
            "an intent naming an entity that no longer exists must be \
             dropped"
        );
        assert_eq!(
            target_of(&sim, agent).map(|t| t.object),
            Some(survivor),
            "and the sim must go back to choosing for itself"
        );
    }

    #[test]
    fn an_intent_for_another_interaction_on_the_object_in_use_keeps_the_reservation() {
        // The one branch that is neither "serve" nor "wait": the object
        // the player picked is already reserved, and the reservation is
        // this agent's OWN. Without the `held_here` clause the sim would
        // read its own claim as contention and wait for itself for ever,
        // which is a deadlock a player could reach by clicking twice on
        // the thing their sim is already using.
        const OBJECT_AT: (f32, f32) = (11.0, 8.0);
        let content = decisive_pack(vec![test_content::object_offering(
            "larder",
            vec![
                // The stronger interaction is FIRST, so autonomy picks
                // index 0 and the intent below is a genuine change.
                test_content::interaction("feast", &[(NeedId::Hunger, DELTA)], DURATION),
                test_content::interaction("nibble", &[(NeedId::Hunger, DELTA / 2.0)], DURATION),
            ],
        )]);
        let mut sim = test_content::sim_with(16, 16, content);
        let larder = spawn_object(&mut sim, OBJECT_AT.0, OBJECT_AT.1, def(content, "larder"));
        let agent = spawn_agent(&mut sim, OBJECT_AT.0, OBJECT_AT.1, HUNGRY);

        let eating = tick_until_eating(&mut sim, agent);
        assert_eq!(
            eating.interaction, 0,
            "autonomy must have picked the stronger interaction, or the \
             intent below is not a change"
        );
        assert!(sim.world().get::<Reserved>(larder).is_some());

        queue_intent(&mut sim, agent, larder, 1);
        sim.tick();

        let target = target_of(&sim, agent).expect("the sim must still be on the larder");
        assert_eq!(target.object, larder);
        assert_eq!(
            target.interaction, 1,
            "the intent must switch which interaction is performed"
        );
        assert!(
            sim.world().get::<Reserved>(larder).is_some(),
            "the reservation must be kept across the switch, or the object \
             is briefly free for somebody else to take out from under a sim \
             standing on it"
        );
        assert_eq!(
            sim.world().get::<Eating>(agent).map(|e| e.interaction),
            Some(1),
            "the sim is already standing on the object, so the new \
             interaction begins on the same tick"
        );
    }

    #[test]
    fn an_intent_naming_an_interaction_the_object_does_not_have_is_dropped() {
        // `follow_path` and `tick_interactions` both index straight into
        // `interactions` with this number, so an out-of-range index would
        // be a panic two systems away from where it entered. It cannot
        // come from a live click, but a command log recorded against an
        // older pack is exactly [D8]'s save model.
        let content = test_content::pack(vec![test_content::object(
            "identical",
            &[(NeedId::Hunger, DELTA)],
            DURATION,
        )]);
        let mut sim = test_content::sim_with(16, 16, content);
        let identical = def(content, "identical");
        let object = spawn_object(&mut sim, FRIDGE_AT.0, FRIDGE_AT.1, identical);
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, HUNGRY);
        assert_eq!(
            content.object(identical).interactions.len(),
            1,
            "index 1 must be out of range for this fixture"
        );

        queue_intent(&mut sim, agent, object, 1);
        sim.tick();

        assert!(
            queue_of(&sim, agent).is_empty(),
            "an intent naming an interaction that does not exist must be \
             dropped rather than carried into a panic"
        );
        assert_eq!(
            target_of(&sim, agent).map(|t| t.interaction),
            Some(0),
            "and the sim must choose an interaction that does exist"
        );
    }

    /// The order `serve_intents`'s query yields directed agents in, with
    /// no sorting applied - precisely the order the winner must NOT
    /// depend on.
    ///
    /// The fetch and filter match that system's query, so this reports the
    /// order it would see rather than a different query's order that
    /// happens to agree today. Modelled on `raw_object_order`.
    #[allow(clippy::type_complexity)]
    fn raw_directed_order(sim: &Sim) -> Vec<u32> {
        let mut state = sim
            .world()
            .try_query_filtered::<(Entity, &Position, &IntentQueue, Option<&Target>), With<Agent>>()
            .expect("every component in the intent query is registered in Sim::new");
        state
            .iter(sim.world())
            .map(|(entity, _, _, _)| entity.index_u32())
            .collect()
    }

    #[test]
    fn two_sims_intending_one_object_resolve_by_entity_order_not_archetype_order() {
        // `serve_intents` writes contended state - a reservation - so the
        // order it visits agents in decides who gets the object, and query
        // iteration is archetype order rather than simulation state. Same
        // rule and same reason as the sorts in `select_action`,
        // `follow_path` and `wander`; see [D-3] and [L5].
        //
        // `cargo mutants` cannot see a `sort_by_key` at all - a statement
        // whose only effect is on state is outside its grammar - so this
        // test is the only thing standing between that line and someone
        // deleting it as tidiness. docs/testing-protocol.md rule 2.
        //
        // It pins the `claimed` list too, and that half is separable: the
        // reservation the first agent takes is queued through `Commands`,
        // so the `Has<Reserved>` read cannot see it within the same tick.
        // Without `claimed` both agents would be sent to the same slot.
        let content = test_content::pack(vec![test_content::object(
            "identical",
            &[(NeedId::Hunger, DELTA)],
            DURATION,
        )]);
        let mut sim = test_content::sim_with(16, 16, content);
        let object = spawn_object(&mut sim, 5.0, 5.0, def(content, "identical"));
        let first = spawn_agent(&mut sim, 1.0, 1.0, HUNGRY);
        let second = spawn_agent(&mut sim, 2.0, 1.0, HUNGRY);
        assert!(
            first.index() < second.index(),
            "spawn order sets the indices"
        );

        queue_intent(&mut sim, first, object, 0);
        queue_intent(&mut sim, second, object, 0);

        // Archetype churn, which is how it happens for real: an agent
        // leaves and re-enters its table every time it starts or stops
        // eating, and leaving swap-removes it while re-entering appends
        // it at the back. So the lower-indexed agent now iterates LAST.
        sim.world_mut().entity_mut(first).insert(Eating {
            object: def(content, "identical"),
            interaction: 0,
            remaining_ticks: 1,
        });
        sim.world_mut().entity_mut(first).remove::<Eating>();

        // The precondition that makes the churn real. Without it this
        // test would pass with the sort deleted, per [L5].
        let iteration_order = raw_directed_order(&sim);
        let mut index_order = iteration_order.clone();
        index_order.sort_unstable();
        assert_ne!(
            iteration_order, index_order,
            "the query must yield the directed agents in an order that is \
             NOT index order, or the sort has nothing to do; got \
             {iteration_order:?}"
        );

        sim.tick();

        assert_eq!(
            target_of(&sim, first).map(|t| t.object),
            Some(object),
            "the lowest entity index must win the contended object \
             regardless of table order; the other agent winning means the \
             deterministic sort is gone"
        );
        assert_eq!(
            target_of(&sim, second),
            None,
            "exactly one agent may claim a single-slot object, and the \
             loser must not be handed it as well; a target here means the \
             same-tick claim list is gone"
        );
        assert_eq!(
            queue_of(&sim, second).len(),
            1,
            "the agent that lost the race must keep its intent and wait"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_content;
    use crate::Sim;
    use terri_core::ObjectDefId;
    use terri_data::{CompiledObject, ContentPack, Tuning};

    /// The advert used wherever two candidates must be indistinguishable
    /// apart from where they stand, so the only thing that can decide
    /// between them is the distance term. These are the shipped fridge's
    /// numbers, so the tests below score the magnitudes the game
    /// actually produces.
    const IDENTICAL_DELTA: f32 = 40.0;
    const IDENTICAL_DURATION: u32 = 15;

    /// The temperature every GOLDEN-winner fixture in this module runs
    /// at, and the reason those tests did not have to change shape when
    /// selection stopped being an argmax.
    ///
    /// Selection is a WEIGHTED DRAW now. At the shipped temperature a
    /// better candidate merely wins *more often*, so "the near object
    /// won" would be an assertion about one roll of the dice - true for
    /// this seed, false for the next, and green either way for reasons
    /// that have nothing to do with what the test is about. Those tests
    /// are about SCORING, so they hold the draw constant and vary the
    /// scores, which is docs/testing-protocol.md rule 4 applied to a
    /// knob rather than to a guard.
    ///
    /// Low rather than zero because zero is not valid content:
    /// `compile_tuning` rejects a non-positive temperature, since
    /// selection divides by it. [`assert_decisive`] is what checks that
    /// this particular value is low enough for a given pair of scores,
    /// rather than leaving "low enough" as a hope.
    ///
    /// **The distribution tests deliberately do NOT use it.** They run at
    /// the shipped temperature, because a fixture that makes the choice
    /// certain is a fixture that cannot see the milestone's whole point.
    pub(super) const DECISIVE_TEMPERATURE: f32 = 0.0001;

    /// The shipped knobs with the temperature turned down.
    ///
    /// Spread from [`test_content::tuning`] rather than written out, so
    /// `action_threshold` and everything else stay exactly what the game
    /// runs on and only the one knob under test moves.
    fn decisive_tuning() -> Tuning {
        Tuning {
            choice_temperature: DECISIVE_TEMPERATURE,
            choice_comfort_temperature: DECISIVE_TEMPERATURE,
            choice_exploration: 1e-8,
            choice_comfort_exploration: 1e-8,
            ..test_content::tuning()
        }
    }

    pub(super) fn decisive_pack(objects: Vec<CompiledObject>) -> &'static ContentPack {
        test_content::pack_tuned(objects, decisive_tuning())
    }

    /// Asserts the fixture makes the draw a formality, so a golden winner
    /// assertion below is a statement about scoring rather than about one
    /// roll of the dice.
    ///
    /// The criterion is exact rather than probabilistic: the loser's
    /// utility weight, computed here in `f32`, has to UNDERFLOW to zero,
    /// which happens once `(winner - loser) / T` exceeds about 104. That
    /// puts the loser's utility weight below about 10^-45 of the winner's.
    ///
    /// It does not empty the loser's bucket, so a tail remains. Live
    /// selection weighs in `f64` in `autonomy::probabilities`, where the
    /// same weight stays positive until `(winner - loser) / T` exceeds
    /// about 745, and every candidate keeps part of the exploration share
    /// regardless: `decisive_tuning` sets that share to 1e-8, and
    /// `autonomy::sample` reserves at least one bucket for every positive
    /// probability. The candidates other than the winner, the wander
    /// candidate included, therefore hold under about 1e-8 of the interval
    /// between them, and a fixture's draw would have to land in that
    /// sliver to change the winner. This check keeps the loser's utility
    /// weight so far below that share that the exploration share alone
    /// sets the tail.
    ///
    /// That holds on the ordinary path only. When `tuning.autonomy` is set
    /// and a need is critical, `critical_choices::critical_choice_probabilities`
    /// caps the share of candidates that do not relieve it at the
    /// `[autonomy]` limits, so with the shipped caps a loser that relieves
    /// the critical need, while the winner does not, takes most of the
    /// draw whatever the scores, and this check cannot see that case.
    ///
    /// This is also what stops `DECISIVE_TEMPERATURE` from silently
    /// becoming too high for some future fixture whose two candidates sit
    /// closer together: that fixture fails here, naming the numbers,
    /// rather than becoming intermittently wrong.
    pub(super) fn assert_decisive(winner_score: f32, loser_score: f32) {
        assert!(
            winner_score > loser_score,
            "the intended winner must actually score higher; \
             {winner_score} vs {loser_score}"
        );
        let weight = ((loser_score - winner_score) / DECISIVE_TEMPERATURE).exp();
        assert_eq!(
            weight, 0.0,
            "at temperature {DECISIVE_TEMPERATURE} the losing candidate's \
             utility weight is still {weight} in f32, so the winner below \
             could be decided by the draw rather than by scoring; scores \
             were {winner_score} and {loser_score}"
        );
    }

    /// One definition with that advert. Two placed entities can share a
    /// single definition, which is precisely what "two objects with
    /// identical adverts" means once the advert lives in the pack.
    ///
    /// At the SHIPPED temperature, for the tie and contention tests. Two
    /// bit-identical scores weigh the same at every temperature, so
    /// turning it down would change nothing for them and would only hide
    /// that they run on the knob the game runs on.
    fn identical_advert_content() -> &'static ContentPack {
        test_content::pack(vec![identical_object()])
    }

    /// The same content at [`DECISIVE_TEMPERATURE`], for the tests whose
    /// two candidates score DIFFERENTLY and which name a winner.
    fn decisive_identical_advert_content() -> &'static ContentPack {
        decisive_pack(vec![identical_object()])
    }

    fn identical_object() -> CompiledObject {
        test_content::object(
            "identical",
            &[(NeedId::Hunger, IDENTICAL_DELTA)],
            IDENTICAL_DURATION,
        )
    }

    #[test]
    fn shared_source_builds_one_distance_field_and_only_winners_build_paths() {
        let content = decisive_identical_advert_content();
        let mut sim = test_content::sim_with(16, 16, content);
        spawn_object(&mut sim, 12.0, 12.0, def(content, "identical"));
        for _ in 0..8 {
            spawn_agent(&mut sim, 1.0, 1.0, 0.0);
        }

        reset_path_search_counts();
        sim.tick();

        assert_eq!(
            path_search_counts(),
            (1, 1),
            "eight idle agents sharing one tile must share one distance field, and the single available object winner must reconstruct one path"
        );
    }

    /// Historical score boundary used to compare fixture strengths.
    /// Autonomy no longer filters candidates at this compatibility value.
    pub(super) fn action_threshold() -> f32 {
        test_content::tuning().action_threshold
    }

    pub(super) fn def(content: &ContentPack, id: &str) -> ObjectDefId {
        content
            .find(id)
            .unwrap_or_else(|| panic!("the fixture must declare '{id}'"))
    }

    pub(super) fn spawn_object(sim: &mut Sim, x: f32, y: f32, def: ObjectDefId) -> Entity {
        sim.world_mut()
            .spawn((Position { x, y }, SmartObject(def)))
            .id()
    }

    pub(super) fn spawn_agent_with(sim: &mut Sim, x: f32, y: f32, needs: Needs) -> Entity {
        sim.world_mut()
            .spawn((Agent, Position { x, y }, needs))
            .id()
    }

    pub(super) fn spawn_agent(sim: &mut Sim, x: f32, y: f32, hunger: f32) -> Entity {
        spawn_agent_with(sim, x, y, Needs::with(NeedId::Hunger, hunger))
    }

    /// The deficit `select_action` scored with, read back after the tick.
    ///
    /// `decay_needs` runs immediately before `select_action` and nothing
    /// else touches hunger on a tick where the agent only starts walking,
    /// so the post-tick level is exactly the one scoring saw. The agent's
    /// POSITION is not, because `follow_path` runs after selection and
    /// has already moved it, which is why every helper below takes the
    /// spawn coordinates as arguments instead of reading them back.
    fn deficit_after_tick(sim: &Sim, agent: Entity, need: NeedId) -> f32 {
        sim.world()
            .get::<Needs>(agent)
            .expect("the agent must still have Needs")
            .deficit(need)
    }

    /// An independent restatement of the distance `select_action`
    /// measures: the number of tiles the agent actually walks.
    ///
    /// Restating it here rather than calling into the system is the whole
    /// point: a mutation of the production metric does not follow the
    /// helper, so the preconditions keep holding and the golden winner
    /// assertion is what fails. If this ever calls production code the
    /// tests below stop being able to see the bug they exist for.
    ///
    /// **Manhattan distance is the A* path length only on an OPEN grid**,
    /// where the heuristic is exact - `the_heuristic_equals_the_true_cost_on_an_open_grid`
    /// in terri-core's `grid.rs` is what pins that. Every fixture in this
    /// module is an open room except the two walled tests, which state
    /// their path lengths explicitly rather than using this helper.
    ///
    /// The coordinates are rounded first because `select_action` rounds
    /// them to tile indices before pathing.
    /// **One less than the Manhattan distance, because the agent stops
    /// beside the object rather than on it.**
    ///
    /// Selection paths with `find_path_adjacent`, so the walk ends on a
    /// neighbour of the object's tile: on an open grid that is exactly one
    /// step fewer than reaching the tile itself. This helper restates the
    /// metric independently, so it has to restate *that* metric - and the
    /// subtraction is the part a reader will want to query, which is why it is
    /// the first line of this comment rather than a footnote.
    ///
    /// An agent standing **on** the object walks 1, not 0 or -1: it steps off.
    /// That case is the reason for the `max`, and it is reachable - it was the
    /// normal resting state before objects stopped being stood on.
    pub(super) fn walk_tiles(agent_at: (f32, f32), object_at: (f32, f32)) -> f32 {
        let dx = object_at.0.round() - agent_at.0.round();
        let dy = object_at.1.round() - agent_at.1.round();
        (dx.abs() + dy.abs() - 1.0).max(1.0)
    }

    /// An independent restatement of the straight-line distance
    /// `select_action` **used to** measure, kept solely as the
    /// counterfactual the walled tests below assert against.
    ///
    /// Nothing in production computes this any more. Its job is to let a
    /// test say "a Euclidean implementation would have picked the other
    /// one", which is what stops those tests passing for an
    /// implementation that happens to get the right answer.
    fn straight_line(agent_at: (f32, f32), object_at: (f32, f32)) -> f32 {
        let dx = object_at.0 - agent_at.0;
        let dy = object_at.1 - agent_at.1;
        (dx * dx + dy * dy).sqrt()
    }

    /// The score one advertised need contributes, restated for the same
    /// reason as `walk_tiles`.
    fn score_of(
        deficit: f32,
        agent_at: (f32, f32),
        object_at: (f32, f32),
        delta: f32,
        duration_ticks: u32,
    ) -> f32 {
        score_advertisement(
            deficit,
            delta,
            duration_ticks,
            walk_tiles(agent_at, object_at),
            4,
        )
    }

    /// The entity indices `select_action`'s object query yields in raw
    /// ECS order, with no sorting applied.
    ///
    /// This is precisely the order the candidate list must NOT be built
    /// in, so comparing it against index order is how the two tie tests
    /// prove they are exercising a real ordering difference - or a real
    /// absence of one - rather than passing decoratively. Modelled on
    /// `raw_iteration_order` in `lib.rs`, which does the same job for the
    /// world hash.
    ///
    /// The fetch and filter match `select_action`'s query exactly, so
    /// this reports the order that system would see rather than a
    /// different query's order that happens to agree today.
    #[allow(clippy::type_complexity)]
    fn raw_object_order(sim: &Sim) -> Vec<u32> {
        let mut state = sim
            .world()
            .try_query_filtered::<(Entity, &Position, &SmartObject), Without<Reserved>>()
            .expect("every component in the object query is registered in Sim::new");
        state
            .iter(sim.world())
            .map(|(entity, _, _)| entity.index_u32())
            .collect()
    }

    /// The span `autonomy::sample` draws from: one bucket for each value
    /// of a 53-bit integer.
    const DRAW_SPAN: u64 = 1 << 53;

    /// Where `select_action`'s draw fell on the tick just run, in a world
    /// of one agent and two objects whose scores tie.
    ///
    /// `select_action` pushes the wander candidate after both objects, so
    /// the interval holds the two objects' buckets end to end and then the
    /// wander candidate's share w. Two bit-identical scores give each
    /// object (1 - w) / 2, which puts the boundary between them a little
    /// below one half rather than at it.
    struct TiedDraw {
        /// The 53-bit draw, restated from the seed.
        draw: u64,
        /// The lower-index object's buckets out of [`DRAW_SPAN`].
        low: u64,
        /// The higher-index object's buckets out of [`DRAW_SPAN`].
        high: u64,
        /// The wander candidate's buckets out of [`DRAW_SPAN`].
        wander: u64,
    }

    impl TiedDraw {
        /// Turns the probabilities that `select_action` recorded in
        /// `DecisionTelemetry` for `agent` into buckets with the sampler's
        /// own `autonomy::sampling_buckets`, and restates the draw
        /// `autonomy::sample` takes from a generator seeded with `seed`:
        /// the top 27 bits of one output above the top 26 bits of the next.
        ///
        /// The recorded probabilities are not always whole numbers of
        /// buckets: when a need is critical and only some candidates
        /// relieve it, `critical_choices::critical_choice_probabilities`
        /// scales each group's share, and the products fall between
        /// buckets until the sampler rounds them.
        fn measure(sim: &Sim, agent: Entity, low: Entity, high: Entity, seed: u64) -> Self {
            let decisions = &sim
                .world()
                .resource::<super::super::autonomy::DecisionTelemetry>()
                .0;
            let decision = decisions
                .iter()
                .find(|d| d.agent == agent.index_u32())
                .expect("the agent must have chosen on the tick just run");
            let probabilities: Vec<f64> = decision.choices.iter().map(|choice| choice.4).collect();
            let buckets = super::super::autonomy::sampling_buckets(&probabilities);
            let buckets_of = |target: Entity| -> u64 {
                decision
                    .choices
                    .iter()
                    .zip(&buckets)
                    .filter(|(choice, _)| choice.0 == target.index_u32())
                    .map(|(_, buckets)| *buckets)
                    .sum()
            };
            let last = decision.choices.last().map(|choice| (choice.0, choice.1));
            assert_eq!(
                last,
                Some((agent.index_u32(), u32::MAX)),
                "the wander candidate must be the last in the draw, or the \
                 tied objects' buckets are not the first two; got {:?}",
                decision.choices
            );
            let mut rng = SimRng::from_seed(seed);
            let first = rng.next_u32();
            let second = rng.next_u32();
            let measured = TiedDraw {
                draw: (u64::from(first >> 5) << 26) | u64::from(second >> 6),
                low: buckets_of(low),
                high: buckets_of(high),
                wander: buckets_of(agent),
            };
            assert_eq!(
                measured.low + measured.high + measured.wander,
                DRAW_SPAN,
                "the two tied objects and the wander candidate must be the \
                 whole draw, or the boundary between the objects is not at \
                 (1 - w) / 2; got {:?}",
                decision.choices
            );
            measured
        }

        /// Whether the draw lands in the first bucket, whichever tied
        /// object the candidate order put there. The two buckets can
        /// differ by the rounding remainder that `sampling_buckets` adds
        /// to one largest bucket, so this compares against the smaller.
        fn in_first_bucket(&self) -> bool {
            self.draw < self.low.min(self.high)
        }

        /// Whether the draw lands in the second bucket, whichever tied
        /// object holds it, and short of the wander candidate's share.
        fn in_second_bucket(&self) -> bool {
            self.draw >= self.low.max(self.high) && self.draw < self.low + self.high
        }

        /// The draw and the boundaries as fractions of the interval, for
        /// a failed precondition to name.
        fn describe(&self) -> String {
            let fraction = |buckets: u64| buckets as f64 / DRAW_SPAN as f64;
            format!(
                "the draw is {:.9} of the interval, the first tied bucket \
                 ends at {:.9}, the second ends at {:.9}, and the wander \
                 candidate holds the remaining {:.9}",
                fraction(self.draw),
                fraction(self.low.min(self.high)),
                fraction(self.low + self.high),
                fraction(self.wander)
            )
        }
    }

    /// Asserts that the tick just run advanced the generator seeded with
    /// `seed` by exactly the two outputs that one `autonomy::sample` draw
    /// takes, so the draw restated from the seed is the one selection used.
    ///
    /// Selection is not the generator's only consumer: `chain`, `idle` and
    /// `movement` systems, among others, also draw from it. That selection
    /// draws first and alone on this tick is a property of these fixtures,
    /// so it is checked rather than assumed.
    fn assert_the_tick_drew_only_selections_draw(sim: &Sim, seed: u64) {
        let mut expected = SimRng::from_seed(seed);
        expected.next_u32();
        expected.next_u32();
        assert_eq!(
            sim.world().resource::<SimRng>(),
            &expected,
            "the tick must advance the seeded generator by exactly the two \
             outputs one `autonomy::sample` draw takes; otherwise another \
             system drew on this tick or selection draws differently, and \
             the draw restated from the seed may not be the one selection \
             used"
        );
    }

    /// Asserts that `select_action`'s draw on the tick just run landed in
    /// the FIRST of the two tied objects' buckets.
    ///
    /// "The lower-index object wins" is only the claim those tests intend
    /// while the draw is below the boundary between the tied buckets,
    /// (1 - w) / 2 where w is the wander candidate's share. A draw between
    /// that boundary and one half picks the higher-index object even when
    /// the candidates are correctly ordered. Stating that here turns the
    /// seed from an invisible dependency into a checked precondition: if
    /// `rng_seed` is ever retuned past the boundary, this fails and names
    /// the numbers instead of the winner assertion blaming the sort.
    ///
    /// It reads the boundary from the decision `select_action` recorded,
    /// so it runs after the tick. The bucket check comes first because a
    /// draw that lands in the wander candidate's share also sends the agent
    /// on a stroll, which draws again.
    fn assert_first_draw_takes_the_first_of_two_tied_buckets(
        sim: &Sim,
        content: &ContentPack,
        agent: Entity,
        low: Entity,
        high: Entity,
    ) {
        let seed = content.tuning.rng_seed;
        let measured = TiedDraw::measure(sim, agent, low, high, seed);
        assert!(
            measured.in_first_bucket(),
            "the seeded first draw does not land in the FIRST of the two \
             tied buckets, so the golden winner below would not be the \
             lower-index object; {}",
            measured.describe()
        );
        assert_the_tick_drew_only_selections_draw(sim, seed);
    }

    /// Asserts the single object `agent` chose, with the non-emptiness
    /// guard [L3] requires: "the right one won" must not be satisfiable
    /// by "nothing won at all".
    fn assert_chose(sim: &Sim, agent: Entity, winner: Entity, loser: Entity, why: &str) {
        let target = sim
            .world()
            .get::<Target>(agent)
            .unwrap_or_else(|| panic!("the agent must have chosen an object; {why}"));
        assert_eq!(target.object, winner, "{why}");
        assert!(
            sim.world().get::<Reserved>(winner).is_some(),
            "the winning object must be reserved; {why}"
        );
        assert!(
            sim.world().get::<Reserved>(loser).is_none(),
            "the losing object must stay free; {why}"
        );
    }

    #[test]
    fn distance_counts_the_x_axis_steps_between_agent_and_object() {
        // Two objects advertising exactly the same interaction, both on
        // the agent's own row, three tiles east and seven tiles west. On
        // an open grid the walked path is the Manhattan distance, so the
        // only thing that can separate them here is the number of steps
        // along x.
        //
        // GOLDEN assertion, for the reason spelled out in the tie and
        // contention tests below: do NOT rewrite it as a comparison of
        // two scores or two runs.
        //
        // The mutations this sees, now that the metric is `steps.len()`
        // rather than a subtraction:
        //   - a constant distance, or dropping the distance term from the
        //     score entirely, ties the two candidates;
        //   - measuring only the y axis ties them as well, since both sit
        //     on the agent's row.
        // The far object is spawned FIRST, so it holds the lower entity
        // index and therefore the first probability bucket: a mutation
        // that ties the two scores hands it the win, which turns each of
        // those into a FAILURE here rather than a pass on a tie this test
        // never meant to create.
        let content = decisive_identical_advert_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let identical = def(content, "identical");
        let far = spawn_object(&mut sim, 1.0, 8.0, identical);
        let near = spawn_object(&mut sim, 11.0, 8.0, identical);
        let agent = spawn_agent(&mut sim, 8.0, 8.0, 20.0);

        sim.tick();

        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let (near_score, far_score) = (
            score_of(
                deficit,
                (8.0, 8.0),
                (11.0, 8.0),
                IDENTICAL_DELTA,
                IDENTICAL_DURATION,
            ),
            score_of(
                deficit,
                (8.0, 8.0),
                (1.0, 8.0),
                IDENTICAL_DELTA,
                IDENTICAL_DURATION,
            ),
        );
        // Preconditions. Both candidates must be genuinely selectable, or
        // "the near one won" could be satisfied by the far one being
        // ineligible for some unrelated reason.
        // Placed 3 and 7 tiles out; WALKED 2 and 6, because the agent stops
        // beside the object rather than on it.
        assert_eq!(walk_tiles((8.0, 8.0), (11.0, 8.0)), 2.0);
        assert_eq!(walk_tiles((8.0, 8.0), (1.0, 8.0)), 6.0);
        assert!(
            far_score > action_threshold(),
            "the losing object must still clear the threshold, or this \
             test proves nothing about choosing between them; got {far_score}"
        );
        assert!(
            near_score > far_score,
            "identical adverts must score the nearer object higher; \
             {near_score} vs {far_score}"
        );
        assert_decisive(near_score, far_score);

        assert_chose(
            &sim,
            agent,
            near,
            far,
            "the nearer of two identical objects must win; a different \
             winner means the walked distance along x no longer reaches \
             the score",
        );
    }

    #[test]
    fn distance_counts_the_y_axis_steps_between_agent_and_object() {
        // The mirror of the test above, rotated onto the y axis. It is a
        // separate test rather than a second case in the same one because
        // it covers the other half of the same claim: with both
        // candidates on the agent's own COLUMN, only steps along y can
        // separate them.
        //
        // That pairing is what pins the metric being a genuine path
        // length rather than a cheaper one-axis approximation. Measuring
        // `|dx|` alone passes the x-axis test above and ties this one;
        // measuring `|dy|` alone does the reverse. Neither test can see
        // its own blind spot, which is why both exist.
        let content = decisive_identical_advert_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let identical = def(content, "identical");
        let far = spawn_object(&mut sim, 8.0, 1.0, identical);
        let near = spawn_object(&mut sim, 8.0, 11.0, identical);
        let agent = spawn_agent(&mut sim, 8.0, 8.0, 20.0);

        sim.tick();

        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let (near_score, far_score) = (
            score_of(
                deficit,
                (8.0, 8.0),
                (8.0, 11.0),
                IDENTICAL_DELTA,
                IDENTICAL_DURATION,
            ),
            score_of(
                deficit,
                (8.0, 8.0),
                (8.0, 1.0),
                IDENTICAL_DELTA,
                IDENTICAL_DURATION,
            ),
        );
        // Placed 3 and 7 tiles out; WALKED 2 and 6, because the agent stops
        // beside the object rather than on it.
        assert_eq!(walk_tiles((8.0, 8.0), (8.0, 11.0)), 2.0);
        assert_eq!(walk_tiles((8.0, 8.0), (8.0, 1.0)), 6.0);
        assert!(
            far_score > action_threshold(),
            "the losing object must still clear the threshold; got {far_score}"
        );
        assert!(
            near_score > far_score,
            "identical adverts must score the nearer object higher; \
             {near_score} vs {far_score}"
        );
        assert_decisive(near_score, far_score);

        assert_chose(
            &sim,
            agent,
            near,
            far,
            "the nearer of two identical objects must win; a different \
             winner means the walked distance along y no longer reaches \
             the score",
        );
    }

    /// A lot with exactly one thing worth doing and two agents that both
    /// want it, plus the tuning that makes the outcome a formality.
    ///
    /// The object is placed so both agents can reach it and the agents are
    /// spawned in a known index order, because which of them wins is
    /// entity-index order by [D4] and the *loser* is what these tests are
    /// about.
    /// The object an agent is currently committed to, if any.
    ///
    /// A local rather than a reach into `intent_tests`, which has its own
    /// copy: two private test modules sharing three lines would couple them
    /// more than it saves, and the same reasoning is already recorded for
    /// `DECISIVE_TEMPERATURE`.
    fn target_object(sim: &Sim, agent: Entity) -> Option<Entity> {
        sim.world().get::<Target>(agent).map(|t| t.object)
    }

    fn one_object_two_agents() -> (Sim, Entity, Entity, Entity) {
        const OBJECT_AT: (f32, f32) = (8.0, 8.0);
        let content = decisive_pack(vec![test_content::object(
            "fridge",
            &[(NeedId::Hunger, 40.0)],
            15,
        )]);
        let mut sim = test_content::sim_with(16, 16, content);
        let fridge = spawn_object(&mut sim, OBJECT_AT.0, OBJECT_AT.1, def(content, "fridge"));
        // Both starving, both three tiles out on opposite sides, so neither
        // has a distance advantage and both score identically.
        let winner = spawn_agent(&mut sim, 5.0, 8.0, 5.0);
        let loser = spawn_agent(&mut sim, 11.0, 8.0, 5.0);
        (sim, fridge, winner, loser)
    }

    /// Same-tick claims remain visible as weighted waiting alternatives.
    /// This cold fixture chooses the contested fridge, so the loser waits
    /// without starting a stroll. Recorded ordering regression [C3].
    #[test]
    fn an_agent_outbid_within_a_tick_waits_rather_than_wandering_off() {
        let (mut sim, fridge, winner, loser) = one_object_two_agents();

        sim.tick();
        let waiting = sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(loser)
            .unwrap();
        assert_eq!(waiting.0, 1 << NeedId::Hunger.index());
        assert_eq!(waiting.1, fridge);

        // Preconditions. Without these, "the loser is not restless" is
        // satisfied by a world where the loser simply won.
        assert_eq!(
            target_object(&sim, winner),
            Some(fridge),
            "the lower-indexed agent must take the fridge, or nobody was \
             outbid and this test is about nothing"
        );
        assert_eq!(
            target_object(&sim, loser),
            None,
            "the higher-indexed agent must have been denied the fridge; if \
             it also got a target then the object was not contended"
        );

        assert!(
            sim.world().get::<Restless>(loser).is_none(),
            "an agent beaten to the only worthwhile object must not be \
             marked Restless - it wanted something, it simply could not \
             have it this tick, and Restless sends it wandering away from \
             the thing it is waiting for"
        );
    }

    /// **The same falsehood by the other route, and this one lasts far
    /// longer.**
    ///
    /// `claimed` only covers agents contending on the *same* tick. An
    /// object reserved on an earlier tick carries `Reserved`, and the
    /// object query used to filter those out entirely - so a waiting agent
    /// never saw the object at all, scored nothing, and was marked
    /// `Restless` for the whole of the other sim's walk *and* meal. On the
    /// shipped lot that is tens of ticks rather than one, which makes this
    /// the more visible half of [C3] even though the notes describe the
    /// within-tick case.
    ///
    /// Two ticks, because the reservation has to already exist when the
    /// second one runs: on tick one the winner claims the fridge and both
    /// agents are inside the same `claimed` list, which is the case the
    /// test above covers.
    #[test]
    fn an_agent_waiting_on_an_object_reserved_earlier_waits_rather_than_wandering_off() {
        let (mut sim, fridge, winner, loser) = one_object_two_agents();

        sim.tick();
        sim.tick();

        assert!(
            sim.world().get::<Reserved>(fridge).is_some(),
            "the fridge must still be reserved on the second tick, or the \
             loser is not waiting on anything"
        );
        assert_eq!(
            target_object(&sim, winner),
            Some(fridge),
            "the winner must still hold it"
        );
        assert_eq!(
            target_object(&sim, loser),
            None,
            "the loser must still be without a target"
        );

        assert!(
            sim.world().get::<Restless>(loser).is_none(),
            "an agent waiting on an object somebody else reserved on an \
             EARLIER tick must not be marked Restless either; this is the \
             long-lived half of the bug and it lasts as long as the other \
             sim's walk and interaction combined"
        );
    }

    /// The guard against the obvious over-correction: an agent with genuinely
    /// nothing to do **must** still be marked `Restless`, or the fix above
    /// deletes wandering entirely.
    ///
    /// This is the assertion that stops "never mark Restless" from passing
    /// the two tests above. It is the same world with the object removed, so
    /// the only difference from the fixture is whether anything worth doing
    /// exists at all.
    #[test]
    fn an_agent_with_nothing_reachable_is_still_marked_restless() {
        let content = decisive_pack(vec![test_content::object(
            "fridge",
            &[(NeedId::Hunger, 40.0)],
            15,
        )]);
        let mut sim = test_content::sim_with(16, 16, content);
        // No object spawned at all, so there is nothing to score.
        let agent = spawn_agent(&mut sim, 5.0, 8.0, 5.0);

        sim.tick();

        assert!(
            sim.world().get::<Restless>(agent).is_some(),
            "an agent in an empty room has nothing worth doing and must be \
             Restless; without this, the contested-object fix could suppress \
             the marker unconditionally and delete idle wandering"
        );
        // And the companion half, which is what makes `Blocked`'s
        // comparison strict rather than `>=`. Both running maxima are at
        // negative infinity here, so a non-strict comparison would report
        // this agent as blocked by nobody, in a room with nothing in it.
        assert!(
            sim.world().get::<Blocked>(agent).is_none(),
            "there is nobody to be blocked by and nothing to be blocked from; \
             a marker here means the comparison that publishes it is not strict"
        );
    }

    /// **The knob, and the only test on which it decides anything.**
    ///
    /// A matched pair against `an_agent_outbid_within_a_tick_...` above:
    /// the same one-object two-agent world, the same winner, and **only the
    /// loser's hunger moved**. Per docs/testing-protocol.md rule 3 that is
    /// what makes this causal rather than a comparison of two unrelated
    /// worlds.
    ///
    /// The loser now wants the fridge only slightly. Its raw score is above
    /// `idle_threshold`, so at a multiplier of 1.0 - which is exactly how
    /// selection behaved between the [C3] fix and this knob - it would stand
    /// and wait. Attenuated it falls below, so it gives up and strolls.
    ///
    /// Both markers are asserted. `Blocked` says the best thing it saw was
    /// somebody else's; `Restless` says it did not want it enough to wait.
    /// **The pair is the design**, not a contradiction.
    #[test]
    fn a_contested_object_a_sim_barely_wants_still_sends_it_for_a_stroll() {
        // NOT the shipped 0.75. The band the loser has to land in is
        // `(idle_threshold, idle_threshold / m]`, which at 0.75 is 0.04 to
        // 0.053 - a knife edge a future tuning pass would close by accident.
        // At 0.5 it is 0.04 to 0.08, which the arithmetic below sits
        // comfortably inside. The shipped value is asserted where it belongs,
        // in `the_shipped_pack_carries_the_authored_tuning`.
        const MULTIPLIER: f32 = 0.5;
        // Hungry enough to want the fridge, not hungry enough to queue.
        const BARELY: f32 = 67.0;
        const OBJECT_AT: (f32, f32) = (8.0, 8.0);
        const LOSER_AT: (f32, f32) = (11.0, 8.0);

        let content = test_content::pack_tuned(
            vec![test_content::object(
                "fridge",
                &[(NeedId::Hunger, 40.0)],
                15,
            )],
            Tuning {
                contested_score_multiplier: MULTIPLIER,
                ..decisive_tuning()
            },
        );
        let mut sim = test_content::sim_with(16, 16, content);
        let fridge = spawn_object(&mut sim, OBJECT_AT.0, OBJECT_AT.1, def(content, "fridge"));
        let winner = spawn_agent(&mut sim, 5.0, 8.0, 5.0);
        let loser = spawn_agent(&mut sim, LOSER_AT.0, LOSER_AT.1, BARELY);

        sim.tick();

        assert_eq!(
            target_object(&sim, winner),
            Some(fridge),
            "the winner must still take the fridge, or there is no contention \
             for the loser to be blocked by"
        );

        // The band this test lives in, asserted rather than assumed. Miss it
        // on either side and the test still passes, for a reason that has
        // nothing to do with the multiplier.
        //
        // The distance is one tile short of the gap between them, because
        // selection paths to a tile ADJACENT to the object rather than onto
        // it, so it is restated here rather than taken from `walk_tiles`.
        let raw = score_advertisement(
            deficit_after_tick(&sim, loser, NeedId::Hunger),
            40.0,
            15,
            walk_tiles(LOSER_AT, OBJECT_AT) - 1.0,
            4,
        );
        let idle_threshold = test_content::tuning().idle_threshold;
        assert!(
            raw > idle_threshold,
            "without attenuation this sim would have waited; if its raw score \
             is already below the threshold then the multiplier decides \
             nothing here. {raw} vs {idle_threshold}"
        );
        let attenuated = contested_score(raw, MULTIPLIER);
        assert!(
            attenuated <= idle_threshold,
            "attenuation must be what pushes this sim under the threshold; \
             {attenuated} vs {idle_threshold}"
        );

        assert!(sim
            .world()
            .get::<crate::waiting::WaitingNeeds>(loser)
            .is_none());
        assert!(
            sim.world().get::<Restless>(loser).is_some(),
            "a sim that barely wanted the contested object must give up on it \
             and stroll, rather than standing and staring at it"
        );
        assert!(
            sim.world().get::<Blocked>(loser).is_none(),
            "a sampled stroll has no simultaneous occupied-item wait"
        );
    }

    /// **The attenuation invariant, stated as arithmetic.**
    ///
    /// A contested object is never worth MORE than the same object free. The
    /// negative case is the whole reason this is a `min` rather than a bare
    /// multiply: a score can be negative when an interaction's costs outweigh
    /// its benefits, and a negative times a factor in `[0, 1]` moves UP,
    /// toward zero.
    #[test]
    fn a_contested_object_is_never_worth_more_than_the_same_object_free() {
        for multiplier in [0.0, 0.25, 0.5, 0.75, 1.0] {
            for score in [-4.0, -0.2, 0.0, 0.05, 3.0] {
                let held = contested_score(score, multiplier);
                assert!(
                    held <= score,
                    "a contested object scored {held} against {score} free, \
                     at multiplier {multiplier}"
                );
            }
        }

        // Genuinely attenuated rather than merely not-greater, or `min` could
        // be replaced by a constant and the loop above would still pass.
        assert_eq!(contested_score(1.0, 0.5), 0.5);
        assert_eq!(contested_score(1.0, 1.0), 1.0, "1.0 must be an identity");
        assert_eq!(contested_score(1.0, 0.0), 0.0);
        // And the negative case is left exactly alone.
        assert_eq!(contested_score(-1.0, 0.5), -1.0);
    }

    #[test]
    fn distance_is_weighed_against_benefit_rather_than_merely_consulted() {
        // "Nearer wins" is satisfied by any monotonic use of distance,
        // including ones that get the magnitude badly wrong. This test
        // pins the trade: a big enough benefit must be able to outrank a
        // shorter walk.
        //
        // The near object is worth 10 hunger at 7 walked tiles, the far
        // one 60 at 12, both taking 15 ticks. Scoring divides benefit by
        // 4*distance + duration + 1, so the far object wins 60/64 against
        // 10/44, a factor of about 4.1. Distance is still doing real
        // work: it costs the far object nearly a third of its score.
        //
        // GOLDEN assertion. The near object is spawned first and so holds
        // the lower index, which means any mutation that flattens the two
        // distances into a tie also fails this test through the index
        // tiebreak.
        //
        // Both offsets are off-axis in BOTH coordinates, deliberately:
        // this is the only distance test whose candidates a one-axis
        // metric would rank differently from a real path length, and the
        // two axis-aligned tests above cannot see that on their own.
        const NEAR_DELTA: f32 = 10.0;
        const FAR_DELTA: f32 = 60.0;
        const DURATION: u32 = 15;
        const AGENT_AT: (f32, f32) = (10.0, 14.0);
        const NEAR_AT: (f32, f32) = (13.0, 18.0);
        const FAR_AT: (f32, f32) = (12.0, 4.0);

        let content = decisive_pack(vec![
            test_content::object("near", &[(NeedId::Hunger, NEAR_DELTA)], DURATION),
            test_content::object("far", &[(NeedId::Hunger, FAR_DELTA)], DURATION),
        ]);
        let mut sim = test_content::sim_with(24, 24, content);
        let near = spawn_object(&mut sim, NEAR_AT.0, NEAR_AT.1, def(content, "near"));
        let far = spawn_object(&mut sim, FAR_AT.0, FAR_AT.1, def(content, "far"));
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, 20.0);

        sim.tick();

        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let near_score = score_of(deficit, AGENT_AT, NEAR_AT, NEAR_DELTA, DURATION);
        let far_score = score_of(deficit, AGENT_AT, FAR_AT, FAR_DELTA, DURATION);
        // Preconditions: the near object really is nearer, really is a
        // live candidate, and really does lose anyway.
        // Placed 7 tiles out, walked 6: the agent stops beside it.
        assert_eq!(walk_tiles(AGENT_AT, NEAR_AT), 6.0);
        assert!(
            walk_tiles(AGENT_AT, FAR_AT) > walk_tiles(AGENT_AT, NEAR_AT),
            "the high-benefit object must be the farther one or this test \
             is not a trade-off at all"
        );
        assert!(
            near_score > action_threshold(),
            "the near object must be selectable on its own; got {near_score}"
        );
        assert!(
            far_score > near_score,
            "the far object's benefit must outweigh its extra travel; \
             {far_score} vs {near_score}"
        );
        assert_decisive(far_score, near_score);

        assert_chose(
            &sim,
            agent,
            far,
            near,
            "a large enough benefit must outrank a shorter walk; picking \
             the near object means distance dominates instead of being \
             weighed",
        );
    }

    // ---- Footprints ----------------------------------------------------

    /// The one-tile and two-tile versions of the same object, with the same
    /// advert every distance test in this module uses, so the score
    /// arithmetic is unchanged and the rectangle is the only new thing.
    pub(super) fn object_of_width(width: u32) -> CompiledObject {
        test_content::object_sized(
            "wide",
            vec![test_content::interaction(
                "use_it",
                &[(NeedId::Hunger, IDENTICAL_DELTA)],
                IDENTICAL_DURATION,
            )],
            terri_core::Footprint { width, depth: 1 },
        )
    }

    /// The plan selection or `serve_intents` wrote, before `follow_path`
    /// consumed any of it. `steps` is the whole route, so `last()` is the tile
    /// the agent is heading for.
    pub(super) fn planned_route(sim: &Sim, agent: Entity) -> Vec<(i32, i32)> {
        sim.world()
            .get::<Path>(agent)
            .expect("the agent must have been given a path")
            .steps
            .clone()
    }

    /// A 16x16 room holding one object of the given width at `(4, 8)`, and an
    /// agent to its EAST at `(10, 8)`.
    ///
    /// East is the one direction where the two widths disagree: approaching a
    /// wide object from its origin side is the same walk whatever its width,
    /// which is why every existing distance test in this module is blind to
    /// the difference.
    fn agent_east_of_an_object_of_width(width: u32) -> (Sim, Entity, Entity) {
        let content = decisive_pack(vec![object_of_width(width)]);
        let mut sim = test_content::sim_with(16, 16, content);
        let object = spawn_object(&mut sim, 4.0, 8.0, def(content, "wide"));
        let agent = spawn_agent(&mut sim, 10.0, 8.0, 20.0);
        (sim, object, agent)
    }

    /// **Selection paths to the RECTANGLE, not to the origin tile** - [F4] in
    /// the system rather than in `TileGrid`.
    ///
    /// A 2x1 object at `(4, 8)` owns `(4, 8)` and `(5, 8)`, so an agent
    /// arriving from the east should stop at `(6, 8)`, four tiles away. If
    /// `select_action` passes `Footprint::SINGLE` - or reads the footprint off
    /// some other object - the goal set is the four neighbours of `(4, 8)`
    /// alone, the nearest of those is `(5, 8)`, and the agent walks five tiles
    /// to stand on a tile the object occupies.
    ///
    /// **The fixture leaves the object's tiles walkable**, and that is
    /// deliberate: on a real lot they are impassable, so the wrong answer
    /// would be `None` and the agent would visibly do nothing. Here it is a
    /// wrong DESTINATION reached by a perfectly valid path, which is the
    /// version of this bug that no other assertion in the module can see.
    ///
    /// The counterfactual is RUN rather than described. Holding the fixture
    /// constant and varying only `width` is what makes this a causal
    /// assertion rather than a pair of numbers that happen to be right;
    /// without it, an implementation measuring to a hardcoded rectangle would
    /// satisfy every line above.
    #[test]
    fn selection_paths_beside_a_wide_objects_far_edge_rather_than_round_to_its_origin() {
        let (mut sim, _, agent) = agent_east_of_an_object_of_width(2);
        sim.tick();
        let wide = planned_route(&sim, agent);

        assert_eq!(
            *wide.last().unwrap(),
            (6, 8),
            "the agent must stop beside the object's FAR tile; got {wide:?}"
        );
        assert_eq!(wide.len(), 4, "which is four tiles, not five");
        assert!(
            !wide.contains(&(5, 8)),
            "and it must never step onto the tile the footprint adds; got {wide:?}"
        );

        let (mut narrow_sim, _, narrow_agent) = agent_east_of_an_object_of_width(1);
        narrow_sim.tick();
        let narrow = planned_route(&narrow_sim, narrow_agent);
        assert_eq!(
            *narrow.last().unwrap(),
            (5, 8),
            "the same object one tile narrower must send the agent to (5, 8), \
             or width is not what decided the route above; got {narrow:?}"
        );
        assert_eq!(narrow.len(), 5);
    }

    #[test]
    fn an_object_advertising_two_needs_beats_one_advertising_a_bigger_single_delta() {
        // Scoring SUMS the per-need scores across an interaction's
        // advertised deltas. That is a design decision rather than a
        // mechanical consequence of moving adverts into content, so it is
        // pinned here rather than left implicit: an object that satisfies
        // two needs modestly must be able to beat one that satisfies a
        // single need slightly better.
        //
        // The arithmetic, with both deficits at 0.5 (urgency 0.125), both
        // objects 3 tiles away and both taking 15 ticks, so the
        // denominator is 12 + 15 + 1 = 28 throughout:
        //
        //   one_need   0.125 * 30 / 28              = 0.1339
        //   two_need   0.125 * 20 / 28  twice       = 0.1786
        //   two_need's HUNGER TERM ALONE            = 0.0893
        //
        // The third line is what makes this a test of the sum rather than
        // of the numbers. Replace `score +=` with `score =` and the
        // two-need object keeps only its last term; take just the first
        // advert and it keeps only 0.0893. Either way it drops BELOW the
        // one-need object and the golden winner flips. It is asserted as
        // a precondition rather than described, so a later edit to the
        // deltas cannot quietly destroy the property.
        //
        // GOLDEN assertion, and the one-need object is spawned FIRST so
        // it holds the lower index: any mutation that flattens the two
        // scores into a tie also hands it the win through the index
        // tiebreak, and this test fails rather than passing on a tie.
        const ONE_NEED_DELTA: f32 = 30.0;
        const TWO_NEED_DELTA: f32 = 20.0;
        const DURATION: u32 = 15;
        const AGENT_AT: (f32, f32) = (8.0, 8.0);
        const ONE_NEED_AT: (f32, f32) = (5.0, 8.0);
        const TWO_NEED_AT: (f32, f32) = (11.0, 8.0);

        let content = decisive_pack(vec![
            test_content::object("one_need", &[(NeedId::Hunger, ONE_NEED_DELTA)], DURATION),
            test_content::object(
                "two_need",
                &[
                    (NeedId::Hunger, TWO_NEED_DELTA),
                    (NeedId::Energy, TWO_NEED_DELTA),
                ],
                DURATION,
            ),
        ]);
        let mut sim = test_content::sim_with(16, 16, content);
        let one_need = spawn_object(
            &mut sim,
            ONE_NEED_AT.0,
            ONE_NEED_AT.1,
            def(content, "one_need"),
        );
        let two_need = spawn_object(
            &mut sim,
            TWO_NEED_AT.0,
            TWO_NEED_AT.1,
            def(content, "two_need"),
        );

        // Both needs decay before selection, at DIFFERENT rates, so each
        // is spawned one tick's worth of its OWN rate higher; both are at
        // 50.0 by the time anything is scored. Offsetting both by the
        // same number would leave them 0.035 apart, which is what this
        // test measured when Task 7 widened decay from hunger alone to
        // all seven. The equality is asserted below rather than assumed,
        // because it is what makes this a comparison of adverts rather
        // than of deficits.
        let mut needs = Needs::all_at(terri_core::NEED_MAX);
        needs.set(
            NeedId::Hunger,
            50.0 + test_content::decay_per_tick(NeedId::Hunger),
        );
        needs.set(
            NeedId::Energy,
            50.0 + test_content::decay_per_tick(NeedId::Energy),
        );
        let agent = spawn_agent_with(&mut sim, AGENT_AT.0, AGENT_AT.1, needs);

        sim.tick();

        let hunger_deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let energy_deficit = deficit_after_tick(&sim, agent, NeedId::Energy);
        assert_eq!(
            hunger_deficit, energy_deficit,
            "the two needs must be felt equally, or the winner could be \
             explained by the deficits rather than by the adverts"
        );
        assert!(
            hunger_deficit > 0.0,
            "both needs must actually be felt; got {hunger_deficit}"
        );
        assert_eq!(
            walk_tiles(AGENT_AT, ONE_NEED_AT),
            walk_tiles(AGENT_AT, TWO_NEED_AT),
            "the two objects must be equally far away, or distance could \
             explain the winner"
        );

        let one_need_score = score_of(
            hunger_deficit,
            AGENT_AT,
            ONE_NEED_AT,
            ONE_NEED_DELTA,
            DURATION,
        );
        let two_need_hunger_term = score_of(
            hunger_deficit,
            AGENT_AT,
            TWO_NEED_AT,
            TWO_NEED_DELTA,
            DURATION,
        );
        let two_need_energy_term = score_of(
            energy_deficit,
            AGENT_AT,
            TWO_NEED_AT,
            TWO_NEED_DELTA,
            DURATION,
        );
        assert!(
            one_need_score > action_threshold(),
            "the losing object must still clear the threshold; got {one_need_score}"
        );
        assert!(
            two_need_hunger_term < one_need_score,
            "either single advert of the two-need object must LOSE to the \
             one-need object, or summing is not what decides this test; \
             {two_need_hunger_term} vs {one_need_score}"
        );
        assert!(
            two_need_hunger_term + two_need_energy_term > one_need_score,
            "the two adverts together must beat the single bigger one; \
             {two_need_hunger_term} + {two_need_energy_term} vs {one_need_score}"
        );
        assert_decisive(two_need_hunger_term + two_need_energy_term, one_need_score);

        assert_chose(
            &sim,
            agent,
            two_need,
            one_need,
            "an object satisfying two needs modestly must beat one \
             satisfying a single need slightly better; picking the \
             one-need object means scoring stopped summing across the \
             advertised deltas",
        );
    }

    /// The other half of "scoring sums across advertised deltas": a
    /// delta may be NEGATIVE, and the sum has to be able to go down.
    ///
    /// `an_object_advertising_two_needs_beats_one_advertising_a_bigger_single_delta`
    /// above pins that two benefits add. Every advert in it is positive,
    /// so `score += x` and `score += x.abs()` are indistinguishable to
    /// it, and so are `score += x` and `score += x.max(0.0)`. This is the
    /// input domain that separates them ([L34]).
    ///
    /// The shape is deliberately a FLIP rather than a comparison. The two
    /// objects, their adverts, their distances and the agent's hygiene
    /// are byte-identical between the two runs; the only thing that
    /// differs is how much energy the agent has, which is a need the
    /// cheap object does not mention at all. Nothing but the cost term
    /// can account for the winner changing.
    #[test]
    fn a_negative_delta_can_flip_which_object_an_agent_chooses() {
        // Denominator is 12 + 15 + 1 = 28 for both objects throughout.
        // With hygiene deficit 0.5 (urgency 0.125):
        //
        //   cheap                    0.125 * 30 / 28           = 0.1339
        //   costly, hygiene term     0.125 * 50 / 28           = 0.2232
        //   costly, energy term at deficit 0.10   0.001 * -40 / 28 = -0.0014
        //   costly, energy term at deficit 0.90   0.729 * -40 / 28 = -1.0414
        //
        // so costly wins outright when the agent is rested and scores
        // NEGATIVE when it is exhausted. Both are asserted below as
        // preconditions rather than described.
        const CHEAP_DELTA: f32 = 30.0;
        const COSTLY_DELTA: f32 = 50.0;
        const ENERGY_COST: f32 = -40.0;
        const DURATION: u32 = 15;
        const AGENT_AT: (f32, f32) = (8.0, 8.0);
        const CHEAP_AT: (f32, f32) = (5.0, 8.0);
        const COSTLY_AT: (f32, f32) = (11.0, 8.0);

        /// Builds the scenario with the agent's energy set so that its
        /// deficit is exactly `energy_deficit` once decay has run, and
        /// returns the sim plus the two object entities and the agent.
        fn scenario(energy_deficit: f32) -> (Sim, Entity, Entity, Entity) {
            let content = decisive_pack(vec![
                test_content::object("cheap", &[(NeedId::Hygiene, CHEAP_DELTA)], DURATION),
                test_content::object(
                    "costly",
                    &[
                        (NeedId::Hygiene, COSTLY_DELTA),
                        (NeedId::Energy, ENERGY_COST),
                    ],
                    DURATION,
                ),
            ]);
            let mut sim = test_content::sim_with(16, 16, content);
            // cheap is spawned FIRST, so it holds the lower entity index
            // and wins any tie. A mutation that flattens the two scores
            // together therefore fails the rested case rather than
            // passing it.
            let cheap = spawn_object(&mut sim, CHEAP_AT.0, CHEAP_AT.1, def(content, "cheap"));
            let costly = spawn_object(&mut sim, COSTLY_AT.0, COSTLY_AT.1, def(content, "costly"));

            // Decay runs immediately before selection, so each level is
            // spawned one tick's worth of its OWN rate high; the rates
            // differ per need, so a shared offset would leave the
            // deficits slightly off the intended numbers.
            let mut needs = Needs::all_at(terri_core::NEED_MAX);
            needs.set(
                NeedId::Hygiene,
                terri_core::NEED_MAX * 0.5 + test_content::decay_per_tick(NeedId::Hygiene),
            );
            needs.set(
                NeedId::Energy,
                terri_core::NEED_MAX * (1.0 - energy_deficit)
                    + test_content::decay_per_tick(NeedId::Energy),
            );
            let agent = spawn_agent_with(&mut sim, AGENT_AT.0, AGENT_AT.1, needs);

            sim.tick();
            (sim, cheap, costly, agent)
        }

        for (energy_deficit, winner_is_costly) in [(0.10, true), (0.90, false)] {
            let (sim, cheap, costly, agent) = scenario(energy_deficit);

            let hygiene = deficit_after_tick(&sim, agent, NeedId::Hygiene);
            let energy = deficit_after_tick(&sim, agent, NeedId::Energy);
            assert!(
                (hygiene - 0.5).abs() < 1e-6,
                "hygiene must be the same in both runs; got {hygiene}"
            );
            assert!(
                (energy - energy_deficit).abs() < 1e-6,
                "energy deficit must be {energy_deficit}; got {energy}"
            );
            assert_eq!(
                walk_tiles(AGENT_AT, CHEAP_AT),
                walk_tiles(AGENT_AT, COSTLY_AT),
                "the two objects must be equally far away, or distance \
                 could explain the winner"
            );

            let cheap_score = score_of(hygiene, AGENT_AT, CHEAP_AT, CHEAP_DELTA, DURATION);
            let costly_benefit = score_of(hygiene, AGENT_AT, COSTLY_AT, COSTLY_DELTA, DURATION);
            let costly_cost = score_of(energy, AGENT_AT, COSTLY_AT, ENERGY_COST, DURATION);
            let costly_score = costly_benefit + costly_cost;

            assert!(
                cheap_score > action_threshold(),
                "the cheap object must always be selectable, or the \
                 exhausted case proves nothing; got {cheap_score}"
            );
            assert!(
                costly_benefit > cheap_score,
                "ignoring the cost entirely must make the costly object \
                 win BOTH runs, or this test cannot see the cost; \
                 {costly_benefit} vs {cheap_score}"
            );
            assert!(
                costly_cost < 0.0,
                "the energy term must be a genuine cost; got {costly_cost}"
            );

            let (winner, loser, why) = if winner_is_costly {
                assert!(
                    costly_score > cheap_score,
                    "a rested agent must still prefer the costly object; \
                     {costly_score} vs {cheap_score}"
                );
                // Both candidates remain eligible. The cold fixture makes
                // the utility difference decisive for this fixed draw.
                assert_decisive(costly_score, cheap_score);
                (
                    costly,
                    cheap,
                    "a rested agent must take the bigger benefit despite \
                     its energy cost",
                )
            } else {
                assert!(
                    costly_score < 0.0,
                    "an exhausted agent's cost must take the whole sum \
                     below zero; got {costly_score}"
                );
                (
                    cheap,
                    costly,
                    "an exhausted agent must refuse the energy cost and \
                     take the cheaper object; choosing the costly one \
                     means the negative delta is being ignored or \
                     absolute-valued rather than summed",
                )
            };
            assert_chose(&sim, agent, winner, loser, why);
        }
    }

    #[test]
    fn selection_scores_every_interaction_and_records_the_one_that_won() {
        // An object offers a LIST of interactions and an agent performs
        // one of them, so selection has to compare them and carry the
        // winner forward. Two mutations this pins, neither of which any
        // other test can see because every other fixture offers exactly
        // one interaction:
        //
        //   - scoring only `interactions[0]` and ignoring the rest,
        //   - scoring all of them but recording a constant index.
        //
        // The strong interaction is deliberately SECOND, and the weak one
        // is weaker than the historical action threshold. This cold fixture
        // overwhelmingly selects the stronger row, while both stay eligible.
        const WEAK_DELTA: f32 = 0.5;
        const STRONG_DELTA: f32 = 40.0;
        const DURATION: u32 = 15;
        const AGENT_AT: (f32, f32) = (8.0, 8.0);
        const OBJECT_AT: (f32, f32) = (11.0, 8.0);

        let content = test_content::pack(vec![test_content::object_offering(
            "cupboard",
            vec![
                test_content::interaction("nibble", &[(NeedId::Hunger, WEAK_DELTA)], DURATION),
                test_content::interaction("feast", &[(NeedId::Hunger, STRONG_DELTA)], DURATION),
            ],
        )]);
        let mut sim = test_content::sim_with(16, 16, content);
        let cupboard = spawn_object(&mut sim, OBJECT_AT.0, OBJECT_AT.1, def(content, "cupboard"));
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, 20.0);

        sim.tick();

        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let weak = score_of(deficit, AGENT_AT, OBJECT_AT, WEAK_DELTA, DURATION);
        let strong = score_of(deficit, AGENT_AT, OBJECT_AT, STRONG_DELTA, DURATION);
        assert!(
            weak < action_threshold(),
            "the first interaction must be too weak to select on its own, \
             or this test cannot tell 'scored both' from 'scored the \
             first'; got {weak}"
        );
        assert!(
            strong > action_threshold(),
            "the second interaction must be worth doing; got {strong}"
        );

        let target = sim
            .world()
            .get::<Target>(agent)
            .expect("the agent must have chosen the object's second interaction");
        assert_eq!(target.object, cupboard);
        assert_eq!(
            target.interaction, 1,
            "the interaction that won selection must be the one recorded; \
             index 0 here means the choice is not carried forward and the \
             agent would perform whichever interaction happens to be first"
        );
    }

    /// Two interactions on one object, both worth doing, and the BETTER
    /// one has to win.
    ///
    /// **Found by `cargo mutants`, and it is [L34] in a new costume.**
    /// `selection_scores_every_interaction_and_records_the_one_that_won`
    /// above deliberately puts the weak interaction BELOW the action
    /// threshold, so that "scored the first and stopped" produces no
    /// selection rather than a wrong one. That is the right fixture for
    /// what it tests and it has a blind spot: the weak interaction is
    /// never accepted, so `best` is still `None` when the strong one is
    /// scored, and the comparison between two incumbents never runs.
    /// `a_tied_later_interaction_cannot_displace_an_earlier_one_on_the_same_object`
    /// below does run it, but only on EQUAL scores, where `>` and `<`
    /// agree.
    ///
    /// So the whole suite could not tell "keep the best interaction" from
    /// "keep the WORST one": `score > *best_score` mutated to `score <
    /// *best_score` survived. Two interactions that both clear the
    /// threshold and differ is the input domain that separates them, and
    /// it is a domain every other fixture in this module happens to lack.
    ///
    /// The weaker interaction is declared FIRST, so "keep the first",
    /// "keep the last" and "keep the worst" all produce index 0 and fail.
    #[test]
    fn the_better_of_two_worthwhile_interactions_on_one_object_is_the_one_recorded() {
        // Historical argmax rationale above describes the original regression.
        // Today both rows are sampled; this fixed cold draw chooses the feast.

        const SNACK_DELTA: f32 = 20.0;
        const FEAST_DELTA: f32 = 40.0;
        const DURATION: u32 = 15;
        const AGENT_AT: (f32, f32) = (8.0, 8.0);
        const OBJECT_AT: (f32, f32) = (11.0, 8.0);

        let content = test_content::pack(vec![test_content::object_offering(
            "larder",
            vec![
                test_content::interaction("snack", &[(NeedId::Hunger, SNACK_DELTA)], DURATION),
                test_content::interaction("feast", &[(NeedId::Hunger, FEAST_DELTA)], DURATION),
            ],
        )]);
        let mut sim = test_content::sim_with(16, 16, content);
        let larder = spawn_object(&mut sim, OBJECT_AT.0, OBJECT_AT.1, def(content, "larder"));
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, 20.0);

        sim.tick();

        // Preconditions. **Both** must clear the threshold - that is the
        // whole difference between this test and the one above - and they
        // must differ, or `>` and `<` agree and this proves nothing.
        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let snack = score_of(deficit, AGENT_AT, OBJECT_AT, SNACK_DELTA, DURATION);
        let feast = score_of(deficit, AGENT_AT, OBJECT_AT, FEAST_DELTA, DURATION);
        assert!(
            snack > action_threshold(),
            "the WEAKER interaction must also be worth doing on its own, \
             or `best` is never set before the stronger one is scored and \
             the comparison never runs; got {snack}"
        );
        assert!(
            feast > snack,
            "the two interactions must score differently; {feast} vs {snack}"
        );

        let target = sim
            .world()
            .get::<Target>(agent)
            .expect("the agent must have chosen one of the two interactions");
        assert_eq!(target.object, larder);
        assert_eq!(
            target.interaction, 1,
            "the BETTER of two worthwhile interactions must be the one \
             recorded; index 0 here means selection keeps the first, the \
             last, or the worst rather than the best"
        );
    }

    #[test]
    fn a_tied_later_interaction_cannot_displace_an_earlier_one_on_the_same_object() {
        // The old name records its argmax regression. Current equal rows both
        // have positive probability; this assertion pins only this seeded draw.

        // `object.index() < best_e.index()` does two jobs now that an
        // object offers a list of interactions, and only one of them was
        // tested.
        //
        // Between two OBJECTS it is the argmax tiebreak, which
        // `tied_scores_resolve_by_object_index_not_archetype_order` and
        // `a_tied_object_with_a_higher_index_cannot_displace_the_incumbent`
        // pin. Neither of them can see this case: distinct entities never
        // hold equal indices, so `<` and `<=` agree for every pair of
        // objects. That is exactly why `replace < with <= in
        // select_action` has survived every mutation sweep since M0 - it
        // was an equivalent mutant while an object had one advert.
        //
        // Within ONE object it stopped being equivalent. Both candidates
        // carry the same entity index, so `idx < idx` is false and the
        // incumbent stands. Relaxed to `<=`, the later interaction takes
        // over, and which interaction an agent performs starts depending
        // on declaration order in content with nothing saying so.
        const DELTA: f32 = 40.0;
        const DURATION: u32 = 15;
        const AGENT_AT: (f32, f32) = (8.0, 8.0);
        const OBJECT_AT: (f32, f32) = (11.0, 8.0);

        // Identical adverts, so the two scores are computed from
        // identical inputs and are bit-identical by construction rather
        // than by a fixture that happens to balance.
        let content = test_content::pack(vec![test_content::object_offering(
            "twin",
            vec![
                test_content::interaction("first", &[(NeedId::Hunger, DELTA)], DURATION),
                test_content::interaction("second", &[(NeedId::Hunger, DELTA)], DURATION),
            ],
        )]);
        let twin = def(content, "twin");
        let mut sim = test_content::sim_with(16, 16, content);
        let object = spawn_object(&mut sim, OBJECT_AT.0, OBJECT_AT.1, twin);
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, 20.0);

        sim.tick();

        // Preconditions: there really are two candidates, and the score
        // they tie on really is worth acting on, so the tiebreak is what
        // decides rather than one of them being ineligible.
        assert_eq!(
            content.object(twin).interactions.len(),
            2,
            "the object must offer two interactions or there is no tie to break"
        );
        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let score = score_of(deficit, AGENT_AT, OBJECT_AT, DELTA, DURATION);
        assert!(
            score > action_threshold(),
            "the tied score must clear the action threshold; got {score}"
        );

        let target = sim
            .world()
            .get::<Target>(agent)
            .expect("the agent must have chosen one of the tied interactions");
        assert_eq!(target.object, object);
        assert_eq!(
            target.interaction, 0,
            "the FIRST of two equally good interactions must win; a later \
             one taking over means the index comparison is no longer strict"
        );
    }

    #[test]
    fn scores_below_at_and_above_the_old_threshold_remain_eligible() {
        for delta in [6.3, 6.4, 6.5] {
            let content = decisive_pack(vec![test_content::object(
                "choice",
                &[(NeedId::Hunger, delta)],
                7,
            )]);
            let mut sim = test_content::sim_with(16, 16, content);
            let object = spawn_object(&mut sim, 8.0, 5.0, def(content, "choice"));
            let agent = spawn_agent(&mut sim, 5.0, 5.0, 50.0);
            sim.tick();
            let decisions = &sim
                .world()
                .resource::<super::super::autonomy::DecisionTelemetry>()
                .0;
            let decision = decisions
                .iter()
                .find(|d| d.agent == agent.index_u32())
                .unwrap();
            assert!(decision
                .choices
                .iter()
                .any(
                    |(target, _, _, _, probability)| *target == object.index_u32()
                        && *probability > 0.0
                ));
        }
    }

    #[test]
    fn a_tied_object_with_a_higher_index_stays_in_the_later_probability_bucket() {
        // The companion to the `tied_scores_resolve_by_object_index...`
        // test below, and it exists because that test only covers one of
        // the two iteration orders a tie can arrive in.
        //
        // Two bit-identical scores weigh the same, so live selection gives
        // them equal buckets of (1 - w) / 2 each, ahead of the wander
        // candidate's share w that `select_action` pushes last, and the
        // ORDER of the candidate list decides which object holds the
        // bucket the draw lands in. There, the lower-index object iterates
        // LAST and the sort has to move it to the front. Here there is no
        // archetype churn, so the two orders already agree - which is what
        // makes this the case that pins the sort's DIRECTION rather than
        // its presence:
        //
        //   ascending to descending flips the winner here and in the
        //   churned test both, whereas deleting the sort outright is
        //   invisible here and fails there. Neither test sees the other's
        //   mutation, which is why both exist.
        //
        // GOLDEN assertion, and for the same reason as its companion: a
        // two-run comparison in one process shares an archetype layout
        // and would agree with itself while being wrong.
        let content = identical_advert_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let identical = def(content, "identical");
        // Mirrored about the agent, so both are exactly 3 tiles away and
        // score bit-identically. Spawned before the agent so object index
        // ascends with spawn order.
        let incumbent = spawn_object(&mut sim, 5.0, 8.0, identical);
        let challenger = spawn_object(&mut sim, 11.0, 8.0, identical);
        let agent = spawn_agent(&mut sim, 8.0, 8.0, 20.0);

        // Read BEFORE the tick, because the winner gains `Reserved` and
        // leaves the queried archetype. Here it must AGREE with index
        // order: that is the half of the pair this test covers.
        let iteration_order = raw_object_order(&sim);
        let mut index_order = iteration_order.clone();
        index_order.sort_unstable();
        assert_eq!(
            iteration_order, index_order,
            "this test is the unchurned half of the pair, so the query \
             must already yield the objects in index order"
        );

        sim.tick();

        // The precondition the whole test rests on: the two scores must
        // be BIT-identical, not merely close, so the two objects weigh the
        // same and the order of the candidate list is the only thing that
        // tells them apart.
        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let incumbent_score = score_of(
            deficit,
            (8.0, 8.0),
            (5.0, 8.0),
            IDENTICAL_DELTA,
            IDENTICAL_DURATION,
        );
        let challenger_score = score_of(
            deficit,
            (8.0, 8.0),
            (11.0, 8.0),
            IDENTICAL_DELTA,
            IDENTICAL_DURATION,
        );
        assert_eq!(
            incumbent_score.to_bits(),
            challenger_score.to_bits(),
            "the two objects must score bitwise identically or this test \
             pins nothing; got {incumbent_score} and {challenger_score}"
        );
        assert!(
            incumbent_score > action_threshold(),
            "the tied score must clear the action threshold; got {incumbent_score}"
        );
        assert!(
            incumbent.index() < challenger.index(),
            "the incumbent must hold the lower index or this test asserts \
             the opposite of what it claims"
        );
        assert_first_draw_takes_the_first_of_two_tied_buckets(
            &sim, content, agent, incumbent, challenger,
        );

        assert_chose(
            &sim,
            agent,
            incumbent,
            challenger,
            "the lower object index must occupy the first probability \
             bucket, so the draw in the first tied bucket must pick it; the \
             other object winning means the candidates are ordered by \
             something other than an ascending entity index",
        );
    }

    /// Blocks tiles in the sim's grid, so a fixture can have walls.
    ///
    /// Every other fixture in this module is an open room, which is
    /// exactly the input domain in which a straight line and a walked
    /// path are the same number ([L34]). These are the tests that leave
    /// it.
    fn block(sim: &mut Sim, tiles: &[(usize, usize)]) {
        let mut grid = sim
            .world_mut()
            .get_resource_mut::<TileGrid>()
            .expect("Sim::new inserts a TileGrid");
        for &(x, y) in tiles {
            grid.set_blocked(x, y, true);
        }
    }

    /// The A* path length in tiles between two spawn coordinates, read
    /// from the sim's own grid.
    ///
    /// This one DOES call production code, unlike `walk_tiles` and
    /// `straight_line`, and that is the right trade here: it is used to
    /// state facts about the GRID - "this object is reachable, in
    /// fourteen steps" - rather than facts about `select_action`. A
    /// mutation of the metric in `select_action` does not follow it, so
    /// the preconditions keep holding and the golden winner assertion is
    /// still what fails. A mutation of `find_path` itself would follow
    /// it, and that function is pinned by its own golden tests in
    /// terri-core's `grid.rs`.
    fn path_tiles(sim: &Sim, from: (f32, f32), to: (f32, f32)) -> Option<usize> {
        sim.world()
            .resource::<TileGrid>()
            .find_path(
                (from.0.round() as i32, from.1.round() as i32),
                (to.0.round() as i32, to.1.round() as i32),
            )
            .map(|steps| steps.len())
    }

    /// The test the wall-aware metric exists for.
    ///
    /// One object is nearer in a straight line but stands behind a wall;
    /// the other is farther in a straight line and directly reachable.
    /// The reachable one must win, because that is the one the agent will
    /// actually reach sooner - and because a ranking that disagrees with
    /// the agent's own pathing reads on screen as a sim that wants
    /// something and then changes its mind.
    ///
    /// **The straight-line ordering is asserted to be the opposite**, as
    /// a precondition. Without it this test would pass for an
    /// implementation that got the right answer for the wrong reason, and
    /// it would go on passing if the metric were reverted.
    ///
    /// It is deliberately about DISTANCE rather than availability: the
    /// walled-off object is genuinely reachable, and its path length is
    /// asserted, so "it lost because it was unreachable" is excluded.
    /// `an_unreachable_object_is_unavailable_rather_than_free...` below
    /// covers that case separately.
    #[test]
    fn an_object_behind_a_wall_loses_to_a_further_one_the_agent_can_walk_to() {
        // An 11x9 room with a wall running north-south at x = 6 from the
        // north edge down to y = 6, so the only way past it is round the
        // southern end at y = 7.
        //
        //   behind_wall is 2 tiles away in a straight line and 14 by path
        //   reachable   is 4 tiles away by both measures
        //
        // With the shipped fridge's advert on both, the denominators are
        // 14/0.25 + 15 + 1 = 72 against 4/0.25 + 16 = 32 by path, and
        // 2/0.25 + 16 = 24 against 32 by straight line. The two metrics
        // therefore name DIFFERENT winners, which is the whole point.
        const AGENT_AT: (f32, f32) = (5.0, 1.0);
        const BEHIND_WALL_AT: (f32, f32) = (7.0, 1.0);
        const REACHABLE_AT: (f32, f32) = (1.0, 1.0);

        let content = decisive_identical_advert_content();
        let mut sim = test_content::sim_with(11, 9, content);
        let identical = def(content, "identical");
        block(
            &mut sim,
            &[(6, 0), (6, 1), (6, 2), (6, 3), (6, 4), (6, 5), (6, 6)],
        );
        // behind_wall is spawned FIRST, so it holds the lower entity
        // index and wins any tie. A mutation that flattens the two
        // distances together - a constant metric, or one that ignores the
        // grid - therefore fails this test through the index tiebreak
        // rather than passing on a tie it never meant to create.
        let behind_wall = spawn_object(&mut sim, BEHIND_WALL_AT.0, BEHIND_WALL_AT.1, identical);
        let reachable = spawn_object(&mut sim, REACHABLE_AT.0, REACHABLE_AT.1, identical);
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, 20.0);

        sim.tick();

        // Preconditions about the GRID: both objects are reachable, and
        // the one behind the wall is much farther to walk to. Asserting
        // the exact lengths is what stops this test quietly becoming a
        // test about an unreachable object if the wall ever grows.
        assert_eq!(
            path_tiles(&sim, AGENT_AT, BEHIND_WALL_AT),
            Some(14),
            "the walled-off object must be REACHABLE, just farther; if it \
             is unreachable this test is about availability instead"
        );
        assert_eq!(path_tiles(&sim, AGENT_AT, REACHABLE_AT), Some(4));

        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        // Explicit path lengths rather than `score_of`: its `walk_tiles`
        // helper is Manhattan distance, which is the walked distance only
        // on an open grid, and this fixture is precisely the one that is
        // not.
        let by_path = |tiles: usize| {
            score_advertisement(
                deficit,
                IDENTICAL_DELTA,
                IDENTICAL_DURATION,
                tiles as f32,
                4,
            )
        };
        let by_straight_line = |at: (f32, f32)| {
            score_advertisement(
                deficit,
                IDENTICAL_DELTA,
                IDENTICAL_DURATION,
                straight_line(AGENT_AT, at),
                4,
            )
        };

        // The precondition that makes this test mean anything: measured
        // in a straight line, the object behind the wall is the NEARER
        // one and scores HIGHER, so a Euclidean implementation picks it.
        assert!(
            straight_line(AGENT_AT, BEHIND_WALL_AT) < straight_line(AGENT_AT, REACHABLE_AT),
            "the walled-off object must be nearer in a straight line, or \
             this test would pass with the metric reverted"
        );
        assert!(
            by_straight_line(BEHIND_WALL_AT) > by_straight_line(REACHABLE_AT),
            "a straight-line metric must rank the walled-off object FIRST, \
             or reverting to one would leave this test green; {} vs {}",
            by_straight_line(BEHIND_WALL_AT),
            by_straight_line(REACHABLE_AT)
        );
        // Both are live candidates on the real metric, so the winner is
        // decided by the comparison rather than by one of them being
        // ineligible.
        assert!(
            by_path(14) > action_threshold(),
            "the losing object must still clear the threshold, or this \
             test proves nothing about choosing between them; got {}",
            by_path(14)
        );
        assert!(
            by_path(4) > by_path(14),
            "walked distance must rank the reachable object higher; {} vs {}",
            by_path(4),
            by_path(14)
        );
        assert_decisive(by_path(4), by_path(14));

        assert_chose(
            &sim,
            agent,
            reachable,
            behind_wall,
            "an object one tile away through a wall must lose to a farther \
             one the agent can walk straight to; picking the walled-off \
             object means scoring measures a straight line while movement \
             measures a path",
        );
    }

    /// An object the agent cannot reach at all must score as
    /// **unavailable**, not as free and not as zero-distance, and the
    /// agent must fall back to the best object it can reach.
    ///
    /// Both halves matter and they fail differently. Scoring an
    /// unreachable object as though it were adjacent hands it the highest
    /// score in the world, so it wins every tick; the agent then has
    /// nowhere to walk and does nothing at all, forever, with the sim
    /// looking alive because needs keep decaying. That is [L17]'s failure
    /// with a wall in place of an out-of-bounds coordinate, and a lot with
    /// walls is the first configuration where it can actually happen.
    #[test]
    fn an_unreachable_object_is_unavailable_rather_than_free_and_a_runner_up_wins() {
        // An 11x7 room cut in two by a full-height wall at x = 8. The
        // eastern strip is sealed: nothing can path into it.
        const AGENT_AT: (f32, f32) = (5.0, 3.0);
        const SEALED_AT: (f32, f32) = (9.0, 3.0);
        const RUNNER_UP_AT: (f32, f32) = (2.0, 3.0);
        const SEALED_DELTA: f32 = 200.0;
        const RUNNER_UP_DELTA: f32 = 40.0;
        const DURATION: u32 = 15;

        // The SHIPPED temperature, unlike the golden-winner tests above,
        // and that is a property of this fixture rather than an
        // oversight: the sealed object is unreachable, so it never
        // becomes a candidate, and the draw is between the runner up and
        // the wander candidate that `select_action` always pushes last.
        // The wander candidate's share here is about half of
        // `choice_exploration`, its part of the exploration share, so the
        // seeded draw picks the runner up unless it lands in that last
        // sliver. Making it decisive would only obscure that the thing
        // under test here is availability, not weighting.
        let content = test_content::pack(vec![
            test_content::object("sealed", &[(NeedId::Hunger, SEALED_DELTA)], DURATION),
            test_content::object("runner_up", &[(NeedId::Hunger, RUNNER_UP_DELTA)], DURATION),
        ]);
        let mut sim = test_content::sim_with(11, 7, content);
        block(
            &mut sim,
            &[(8, 0), (8, 1), (8, 2), (8, 3), (8, 4), (8, 5), (8, 6)],
        );
        // Sealed first, so it holds the lower entity index and wins any
        // tie: a metric that collapses to a constant fails here too.
        let sealed = spawn_object(&mut sim, SEALED_AT.0, SEALED_AT.1, def(content, "sealed"));
        let runner_up = spawn_object(
            &mut sim,
            RUNNER_UP_AT.0,
            RUNNER_UP_AT.1,
            def(content, "runner_up"),
        );
        let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, 20.0);

        sim.tick();

        assert_eq!(
            path_tiles(&sim, AGENT_AT, SEALED_AT),
            None,
            "the sealed object must be genuinely unreachable or this test \
             is a second copy of the walled-distance one"
        );
        assert_eq!(path_tiles(&sim, AGENT_AT, RUNNER_UP_AT), Some(3));

        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let runner_up_score = score_of(deficit, AGENT_AT, RUNNER_UP_AT, RUNNER_UP_DELTA, DURATION);
        // The two wrong answers this test exists to exclude, asserted
        // rather than described. Scoring the sealed object as free, or at
        // its straight-line distance, both hand it the win.
        assert!(
            score_advertisement(deficit, SEALED_DELTA, DURATION, 0.0, 4) > runner_up_score,
            "an unreachable object scored as FREE must outrank the runner \
             up, or this test cannot see that mistake"
        );
        assert!(
            score_advertisement(
                deficit,
                SEALED_DELTA,
                DURATION,
                straight_line(AGENT_AT, SEALED_AT),
                4
            ) > runner_up_score,
            "an unreachable object scored at its straight-line distance \
             must outrank the runner up, or this test cannot see that one \
             either"
        );
        assert!(
            runner_up_score > action_threshold(),
            "the runner up must be worth doing on its own; got {runner_up_score}"
        );

        assert_chose(
            &sim,
            agent,
            runner_up,
            sealed,
            "an unreachable object must be unavailable rather than free, \
             and the agent must take the best object it can actually \
             reach; no target at all means the unreachable one won \
             selection and then failed to path, or the seeded draw landed \
             in the wander candidate's share",
        );
    }

    /// **The test the milestone exists for**, at the level a player would
    /// see it: a hungrier option is served more often without being
    /// served always.
    ///
    /// Both halves matter and they exclude different things.
    ///
    /// - The better object winning most of the runs is what separates
    ///   this from UNIFORM randomness, which would split them evenly.
    /// - The worse object winning some of the runs is what separates it
    ///   from ARGMAX, which would never pick it at all. **A test
    ///   asserting only the first would have passed before this task
    ///   changed anything.**
    ///
    /// Runs are separated by SEED rather than by ticking one world,
    /// because an agent chooses once and is then busy. Each run rebuilds
    /// the same world and reseeds the PRNG, so the seed is the only thing
    /// that differs between them - which is also what makes this a test
    /// of the sampling rather than of anything the world remembers.
    ///
    /// The worse object is spawned FIRST, so it holds the lower index and
    /// therefore the first probability bucket. That kills the two
    /// degenerate samplers a middling assertion would otherwise admit:
    /// "always take the first bucket" hands every run to the worse object
    /// and fails the assertion that the higher-scoring object must win
    /// most of the runs; "always take the last" hands every run to the
    /// wander candidate that `select_action` pushes after both objects,
    /// and fails the assertion that urgent recovery must dominate the
    /// broader pool.
    #[test]
    fn a_higher_scoring_object_is_chosen_more_often_and_a_lower_one_still_sometimes() {
        // 500 runs, and the arithmetic behind the assertion windows.
        // Both objects are 3 tiles away and take 15 ticks, so the
        // denominator is 12 + 15 + 1 = 28 for both. The agent spawns at
        // hunger 20 and decays to 19.896, a deficit of 0.80104 and an
        // urgency of 0.5140:
        //
        //   better  0.5140 * 39 / 28 = 0.7159
        //   worse   0.5140 * 30 / 28 = 0.5507
        //
        // A gap of 0.1652 at the shipped temperature of 0.06 is a weight
        // ratio of exp(2.753) = 15.7, so the better object should take
        // about 94% of the runs. Measured: 471 to 29. Uniform would be
        // 250 to 250 and argmax 500 to 0, and the windows below are wide
        // enough that neither is a near miss.
        //
        // **The 29 is the load-bearing number and it is not large.** The
        // alpha feel pass took the temperature from 0.15 to 0.06 and
        // this count fell from 129 to 29; a further cut to 0.03 would
        // put it near 2, at which point `wins.1 > 0` becomes a coin toss
        // over the seed range rather than an assertion. Anyone tuning
        // the temperature lower must widen the fixture's gap - move the
        // two deltas closer together - rather than accept a test that
        // passes by luck.
        const RUNS: u64 = 500;
        const BETTER_DELTA: f32 = 39.0;
        const WORSE_DELTA: f32 = 30.0;
        const DURATION: u32 = 15;
        const AGENT_AT: (f32, f32) = (8.0, 8.0);
        const WORSE_AT: (f32, f32) = (5.0, 8.0);
        const BETTER_AT: (f32, f32) = (11.0, 8.0);

        // The SHIPPED temperature, deliberately. A fixture that turned it
        // down would make the choice certain, which is exactly the thing
        // this test exists to show it is not.
        let content = test_content::pack(vec![
            test_content::object("worse", &[(NeedId::Hunger, WORSE_DELTA)], DURATION),
            test_content::object("better", &[(NeedId::Hunger, BETTER_DELTA)], DURATION),
        ]);

        let mut wins = (0u32, 0u32);
        let mut deficit = 0.0;
        for seed in 0..RUNS {
            let mut sim = test_content::sim_with(16, 16, content);
            let worse = spawn_object(&mut sim, WORSE_AT.0, WORSE_AT.1, def(content, "worse"));
            let better = spawn_object(&mut sim, BETTER_AT.0, BETTER_AT.1, def(content, "better"));
            let agent = spawn_agent(&mut sim, AGENT_AT.0, AGENT_AT.1, 20.0);
            assert!(
                worse.index() < better.index(),
                "the worse object must hold the lower index, or 'always \
                 pick the first bucket' would satisfy this test"
            );
            // Every run is the same world drawing from a different
            // stream. `sim_with` seeds from the pack, which is one shared
            // seed, so this is what makes the runs independent.
            sim.world_mut().insert_resource(SimRng::from_seed(seed));

            sim.tick();

            deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
            let Some(target) = sim.world().get::<Target>(agent) else {
                assert!(sim.world().get::<terri_core::Wander>(agent).is_some());
                continue;
            };
            if target.object == better {
                wins.0 += 1;
            } else {
                assert_eq!(target.object, worse, "an unexpected object won");
                wins.1 += 1;
            }
        }

        // Preconditions: both candidates really are live, and the better
        // one really is better, at the numbers the runs above produced.
        let better_score = score_of(deficit, AGENT_AT, BETTER_AT, BETTER_DELTA, DURATION);
        let worse_score = score_of(deficit, AGENT_AT, WORSE_AT, WORSE_DELTA, DURATION);
        assert_eq!(
            walk_tiles(AGENT_AT, WORSE_AT),
            walk_tiles(AGENT_AT, BETTER_AT),
            "the two objects must be equally far away, or distance could \
             explain the split"
        );
        assert!(
            worse_score > action_threshold(),
            "the worse object must be worth doing on its own, or it is \
             excluded rather than merely unlikely; got {worse_score}"
        );
        assert!(
            better_score > worse_score,
            "the better object must score higher; {better_score} vs {worse_score}"
        );
        assert!(
            u64::from(wins.0 + wins.1) >= RUNS * 95 / 100,
            "urgent recovery must dominate the broader pool: {wins:?}"
        );

        assert!(
            wins.0 > wins.1 * 2,
            "the higher-scoring object must win most of the runs, or \
             selection is no better than a coin toss: {wins:?}"
        );
        assert!(
            wins.1 > 0,
            "the lower-scoring object must still be chosen sometimes, or \
             this is argmax with extra steps and the milestone changed \
             nothing: {wins:?}"
        );
    }

    #[test]
    fn contention_resolves_by_entity_order_not_iteration_order() {
        // Three identical agents contend for one single-slot fridge.
        // Exactly one may win, and which one must not depend on
        // interaction history.
        //
        // This is a GOLDEN assertion: it names the winning entity. That
        // is deliberate. Do NOT "simplify" it into a two-run comparison.
        // Running the sim twice in one process compares two identical
        // answers, because bevy's iteration is deterministic for a fixed
        // archetype layout and spawn order, so a broken tiebreak would
        // simply be broken the same way twice. The same trap is
        // documented at terri-core's
        // `tie_breaking_pins_one_specific_path_among_equals`.
        //
        // The churn below is what makes `idle.sort_by_key` load-bearing.
        // An agent changes archetype every time `Target`, `Path` or
        // `Eating` is added or removed, and leaving an archetype
        // swap-removes the agent from its table while re-entering
        // appends it at the end. So after a few meals `agents.iter()`
        // yields agents in an order set by who ate last rather than by
        // spawn order. Adding and removing one component reproduces in
        // two lines what a handful of meals does naturally. Without the
        // sort, who wins a contended object becomes a function of
        // interaction history.
        let content = identical_advert_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let identical = def(content, "identical");

        // Spawn agents first so entity index ascends with spawn order.
        let agents: Vec<Entity> = (0..3)
            .map(|_| spawn_agent(&mut sim, 1.0, 1.0, 20.0))
            .collect();
        let fridge = spawn_object(&mut sim, 5.0, 5.0, identical);

        // Archetype churn. Moves the lowest-index agent to the back of
        // the table, so iteration order and index order now disagree.
        sim.world_mut().entity_mut(agents[0]).insert(Eating {
            object: identical,
            interaction: 0,
            remaining_ticks: 1,
        });
        sim.world_mut().entity_mut(agents[0]).remove::<Eating>();

        sim.tick();

        let holders: Vec<Entity> = agents
            .iter()
            .copied()
            .filter(|e| sim.world().get::<Target>(*e).is_some())
            .collect();

        // Assert non-emptiness explicitly, per lessons-learned [L3]:
        // "exactly one" must not be satisfiable by "none at all".
        assert_eq!(
            holders.len(),
            1,
            "exactly one agent may claim a single-slot object; got {holders:?}"
        );
        assert_eq!(
            holders[0], agents[0],
            "the lowest entity index must win regardless of table order; \
             a different winner means the deterministic sort is gone"
        );
        assert_eq!(
            sim.world().get::<Target>(holders[0]).unwrap().object,
            fridge,
            "the winner must target the fridge"
        );
        assert!(
            sim.world().get::<Reserved>(fridge).is_some(),
            "the winner must have reserved the fridge"
        );
    }

    /// The seed reaches selection from the CONTENT PACK, not from a
    /// constant and not from whatever `Sim::new` happened to install.
    ///
    /// Causal rather than comparative, per docs/testing-protocol.md rule
    /// 3: the two runs below differ in exactly one authored value, and
    /// the winner changes. Nothing else in the fixture moves - same
    /// objects, same positions, same adverts, same agent - so only the
    /// seed can account for it.
    ///
    /// This is what `test_content::sim_with`'s reseed line is for, and
    /// until this existed that line was invisible: every fixture carried
    /// the shipped `rng_seed`, so deleting the reseed changed nothing and
    /// the first fixture to want its own seed would have been silently
    /// ignored.
    ///
    /// Two tied objects make the seed's effect maximal and readable: the
    /// objects get equal buckets of (1 - w) / 2 each, ahead of the wander
    /// candidate's share w, so the winner is simply which of the two
    /// buckets the first draw lands in.
    #[test]
    fn the_seed_selection_draws_from_is_the_one_the_content_pack_carries() {
        /// Builds the tied two-object world on a pack seeded with `seed`,
        /// ticks once, and reports which object won and where the draw
        /// restated from `seed` fell.
        fn winner(seed: u64) -> (Entity, Entity, Option<Entity>, TiedDraw) {
            let content = test_content::pack_tuned(
                vec![identical_object()],
                Tuning {
                    rng_seed: seed,
                    ..test_content::tuning()
                },
            );
            let mut sim = test_content::sim_with(16, 16, content);
            let identical = def(content, "identical");
            let low = spawn_object(&mut sim, 5.0, 8.0, identical);
            let high = spawn_object(&mut sim, 11.0, 8.0, identical);
            let agent = spawn_agent(&mut sim, 8.0, 8.0, 20.0);
            sim.tick();
            let chosen = sim.world().get::<Target>(agent).map(|t| t.object);
            let measured = TiedDraw::measure(&sim, agent, low, high, seed);
            (low, high, chosen, measured)
        }

        // Preconditions: the shipped seed's draw must land in the first
        // tied bucket and the other seed's in the second, short of the
        // wander candidate's share, or the runs below cannot disagree for
        // the reason this test claims. The boundaries come from each run's
        // recorded decision; this is the world of
        // `a_tied_object_with_a_higher_index_stays_in_the_later_probability_bucket`,
        // which checks that selection's draw is the seeded generator's
        // first on this tick. The first is the shipped seed, so the second
        // run is the one that can only be right if the fixture's seed is
        // the one selection used.
        let shipped = test_content::tuning().rng_seed;
        const OTHER_SEED: u64 = 9;
        let (low, high, chosen, shipped_draw) = winner(shipped);
        let (other_low, other_high, other_chosen, other_draw) = winner(OTHER_SEED);
        assert!(
            shipped_draw.in_first_bucket(),
            "the shipped seed must draw into the first tied bucket; {}",
            shipped_draw.describe()
        );
        assert!(
            other_draw.in_second_bucket(),
            "the other seed must draw into the SECOND tied bucket, or both \
             runs agree, or the agent wanders, and this test proves \
             nothing; {}",
            other_draw.describe()
        );

        assert!(low.index() < high.index(), "spawn order sets the indices");
        assert_eq!(
            chosen,
            Some(low),
            "the shipped seed draws into the first tied bucket, so the \
             lower-index object must win"
        );

        assert!(
            other_low.index() < other_high.index(),
            "spawn order sets the indices"
        );
        assert_eq!(
            other_chosen,
            Some(other_high),
            "a fixture that sets its own rng_seed must actually be the \
             seed selection draws from; the lower-index object winning \
             here means the shipped seed was used instead"
        );
    }

    #[test]
    fn tied_scores_resolve_by_object_index_not_archetype_order() {
        // **The test the object sort exists for.**
        //
        // One agent, two objects whose scores are exactly equal. Equal
        // scores weigh equally, so live selection hands each of them a
        // bucket of (1 - w) / 2, ahead of the wander candidate's share w
        // that `select_action` pushes last, and the ORDER of the candidate
        // list decides which object holds the bucket a given draw lands
        // in. There is no argmax left to be unique, and no tiebreak clause
        // to make it one: `placed_objects.sort_by_key` in `select_action` is the
        // entire mechanism, and this is the test that fails without it.
        //
        // Until M1c the `objects` query iterated UNSORTED, and that was
        // safe because the score comparison plus an entity-index tiebreak
        // named one winner regardless of order. Weighted sampling removed
        // that protection - see [D-3] - and this test moved with it.
        //
        // GOLDEN assertion, for the same reason as the contention test
        // above: do NOT rewrite this as a two-run comparison. Two runs in
        // one process share one archetype layout, so they would agree
        // with each other while both being wrong.
        let content = identical_advert_content();
        let mut sim = test_content::sim_with(16, 16, content);
        let identical = def(content, "identical");

        // Mirrored about the agent at x = 8, so both are exactly 3 tiles
        // away. Spawned before the agent so object index ascends with
        // spawn order.
        let left = spawn_object(&mut sim, 5.0, 8.0, identical);
        let right = spawn_object(&mut sim, 11.0, 8.0, identical);
        let agent = spawn_agent(&mut sim, 8.0, 8.0, 20.0);

        // Archetype churn on the objects, which is how it happens for
        // real: an object leaves and re-enters the unreserved archetype
        // every time it is claimed and released. Leaving swap-removes it
        // from its table and re-entering appends it at the end, so the
        // lower-index object now iterates LAST.
        //
        // **Without this the test would pass with the sort deleted**, per
        // [L5]: a plain sequence of spawns puts every object in one
        // archetype, where table order already equals index order, so the
        // sorted and unsorted candidate lists are the same list.
        sim.world_mut().entity_mut(left).insert(Reserved);
        sim.world_mut().entity_mut(left).remove::<Reserved>();

        // The precondition that makes the churn real, read BEFORE the
        // tick because the winner gains `Reserved` and leaves the queried
        // archetype. Without it this test would silently degrade into a
        // copy of its unchurned companion above.
        let iteration_order = raw_object_order(&sim);
        let mut index_order = iteration_order.clone();
        index_order.sort_unstable();
        assert_ne!(
            iteration_order, index_order,
            "the query must yield the objects in an order that is NOT \
             index order, or the sort has nothing to do and deleting it \
             would leave this test green; got {iteration_order:?}"
        );

        sim.tick();

        // The precondition this whole test rests on: the two scores must
        // be BIT-identical, not merely close, so the two objects weigh the
        // same and the order of the candidate list is the only thing that
        // tells them apart. `decay_needs` runs before `select_action`
        // within a tick and nothing else touches hunger on a tick where
        // the agent only starts walking, so the post-tick level is exactly
        // the one scoring saw.
        let deficit = deficit_after_tick(&sim, agent, NeedId::Hunger);
        let score_left = score_of(
            deficit,
            (8.0, 8.0),
            (5.0, 8.0),
            IDENTICAL_DELTA,
            IDENTICAL_DURATION,
        );
        let score_right = score_of(
            deficit,
            (8.0, 8.0),
            (11.0, 8.0),
            IDENTICAL_DELTA,
            IDENTICAL_DURATION,
        );
        assert_eq!(
            score_left.to_bits(),
            score_right.to_bits(),
            "the two objects must score bitwise identically or this test \
             pins nothing; got {score_left} and {score_right}"
        );
        assert!(
            score_left > action_threshold(),
            "the tied score must clear the action threshold; got {score_left}"
        );
        assert_first_draw_takes_the_first_of_two_tied_buckets(&sim, content, agent, left, right);

        assert_chose(
            &sim,
            agent,
            left,
            right,
            "the lower object index must win a tied score regardless of \
             archetype order; the other object winning means the \
             candidates reached the draw in table order, so which object \
             a die roll picks depends on which objects were used recently",
        );
    }
}

#[cfg(test)]
mod personality_choice_tests {
    //! The personality multipliers as CHOICES a fixture can watch, which
    //! is what [L55] says a multiplier alone cannot provide and a
    //! behavioural test alone cannot pin. The factor arithmetic is pinned
    //! by golden values in `advertise.rs` and `terri-core`; these are the
    //! composition reaching a real decision, built so the wrong-direction
    //! mutant - `*` to `/` on the composition - lands on the other
    //! object. The key-lookup halves are NOT pinned here: both fixture
    //! objects offer one interaction at index 0, so a lookup ignoring the
    //! interaction index reads the same weight, and
    //! `a_disposition_reads_back_by_its_own_key_and_unlisted_reads_neutral`
    //! in terri-core is what covers both halves of the key.

    use super::tests::DECISIVE_TEMPERATURE;
    use crate::test_content;
    use terri_core::{
        Agent, NeedId, Needs, ObjectDefId, Personality, Position, SmartObject, Target, NEED_COUNT,
        NEED_MAX,
    };
    use terri_data::{CompiledObject, ContentPack, Tuning};

    /// Two objects with IDENTICAL adverts and durations, equidistant. An
    /// EXACT tie is not broken by any rule: `select_action` deleted its
    /// entity-index tiebreak when selection became a weighted draw, and
    /// two equal scores get equal softmax weight at every temperature -
    /// `exp(0) = 1` for both - so the winner is one draw on the seeded
    /// stream, a coin flip whose outcome is fixed by `rng_seed`. On the
    /// shipped seed it lands on `a`, and THAT measured fact - not a rule -
    /// is the baseline the personality cases below must overturn; it is
    /// asserted first because without it "the disposition won" cannot be
    /// told from "the coin landed there".
    fn chosen(personality: Option<Personality>) -> u32 {
        let content = test_content::pack_tuned(
            vec![
                test_content::object("fridge_a", &[(NeedId::Hunger, 40.0)], 15),
                test_content::object("fridge_b", &[(NeedId::Hunger, 40.0)], 15),
            ],
            terri_data::Tuning {
                choice_temperature: 0.0001,
                duration_variance: 0.0,
                ..test_content::tuning()
            },
        );
        let mut sim = test_content::sim_with(16, 16, content);
        let a = sim
            .world_mut()
            .spawn((Position { x: 5.0, y: 8.0 }, SmartObject(ObjectDefId(0))))
            .id();
        let b = sim
            .world_mut()
            .spawn((Position { x: 11.0, y: 8.0 }, SmartObject(ObjectDefId(1))))
            .id();
        let mut needs = Needs::all_at(NEED_MAX);
        needs.set(NeedId::Hunger, 20.0);
        let agent = match personality {
            Some(p) => sim
                .world_mut()
                .spawn((Agent, Position { x: 8.0, y: 8.0 }, needs, p))
                .id(),
            None => sim
                .world_mut()
                .spawn((Agent, Position { x: 8.0, y: 8.0 }, needs))
                .id(),
        };
        for _ in 0..40 {
            sim.tick();
            if let Some(target) = sim.world().get::<Target>(agent) {
                if target.object == a {
                    return 0;
                }
                if target.object == b {
                    return 1;
                }
            }
        }
        panic!("the hungry sim never chose either fridge");
    }

    #[test]
    fn a_disposition_steers_a_tie_and_a_zero_one_refuses_outright() {
        // The measured baseline: on the shipped seed, the undecorated
        // coin lands on a. Without this line, "the disposition won" is
        // indistinguishable from "the coin landed on b anyway".
        assert_eq!(
            chosen(None),
            0,
            "the shipped seed's tie coin must land on a; if a seed or rng \
             change moves this, the two personality cases below need a new \
             baseline, not deletion"
        );

        let neutral = Personality::neutral();
        let loves_b = Personality::with_dispositions(
            neutral.drain,
            neutral.satisfaction,
            vec![(ObjectDefId(1), 0, 2.0)],
        );
        assert_eq!(
            chosen(Some(loves_b)),
            1,
            "a 2.0 disposition must win the tie; a `/` in the composition \
             turns it into a penalty and this fails back to a"
        );

        let fears_a = Personality::with_dispositions(
            [1.0; NEED_COUNT],
            [1.0; NEED_COUNT],
            vec![(ObjectDefId(0), 0, 0.0)],
        );
        assert_eq!(
            chosen(Some(fears_a)),
            1,
            "a 0.0 disposition is a refusal; the authored fear must send \
             the sim to the other object even against the tie break"
        );
    }

    /// **The satisfaction multiplier steers choice between different
    /// NEEDS, so what a sim seeks agrees with what delivery will give
    /// it.** Two objects feeding two different needs, both equally short,
    /// symmetric deltas and durations; satisfaction 2.0 on energy must
    /// pull the choice to the bed against the same first-spawned tie
    /// break the test above pins.
    #[test]
    fn a_satisfaction_multiplier_steers_choice_toward_the_need_it_amplifies() {
        let content = test_content::pack_tuned(
            vec![
                test_content::object("fridge", &[(NeedId::Hunger, 40.0)], 15),
                test_content::object("bed", &[(NeedId::Energy, 40.0)], 15),
            ],
            terri_data::Tuning {
                choice_temperature: 0.0001,
                duration_variance: 0.0,
                ..test_content::tuning()
            },
        );

        // Which object does a sim short of BOTH needs pick? Undecorated,
        // the two candidates tie exactly and the winner is one draw on the
        // seeded stream - see the coin-flip note on `chosen` above.
        let picks_bed = |personality: Option<Personality>| -> bool {
            let mut sim = test_content::sim_with(16, 16, content);
            let fridge = sim
                .world_mut()
                .spawn((Position { x: 5.0, y: 8.0 }, SmartObject(ObjectDefId(0))))
                .id();
            let bed = sim
                .world_mut()
                .spawn((Position { x: 11.0, y: 8.0 }, SmartObject(ObjectDefId(1))))
                .id();
            let mut needs = Needs::all_at(NEED_MAX);
            needs.set(NeedId::Hunger, 20.0);
            needs.set(NeedId::Energy, 20.0);
            let agent = match personality {
                Some(p) => sim
                    .world_mut()
                    .spawn((Agent, Position { x: 8.0, y: 8.0 }, needs, p))
                    .id(),
                None => sim
                    .world_mut()
                    .spawn((Agent, Position { x: 8.0, y: 8.0 }, needs))
                    .id(),
            };
            for _ in 0..40 {
                sim.tick();
                if let Some(target) = sim.world().get::<Target>(agent) {
                    if target.object == bed {
                        return true;
                    }
                    if target.object == fridge {
                        return false;
                    }
                }
            }
            panic!("the sim never chose anything");
        };

        // **The measured baseline, and it is what makes the second half
        // mean anything.** On the shipped seed the undecorated coin lands
        // on the FRIDGE, so a mutant that flattened the satisfaction read
        // to a constant - the [L26] failure one slot down - recreates the
        // exact tie and lands here, where this assertion sees it, rather
        // than surviving on whichever way the coin happened to fall.
        assert!(
            !picks_bed(None),
            "the shipped seed's tie coin must land on the fridge; if a seed \
             change moves this, the steering case below needs a new \
             baseline, not deletion"
        );

        let mut personality = Personality::neutral();
        personality.satisfaction[NeedId::Energy.index()] = 2.0;
        assert!(
            picks_bed(Some(personality)),
            "energy is worth double to this sim, so the bed must beat the \
             equidistant, equally-urgent fridge - and beat the tie coin \
             that the baseline above shows falls the other way"
        );
    }

    /// **The circadian sleep drive steers choice by the HOUR**, which is
    /// the one thing the need system cannot do: energy knows how tired a
    /// sim is and nothing in it knows what time it is.
    ///
    /// Two objects feeding the same need by the same amount at the same
    /// distance, one of them tagged for sleeping. Without a rhythm they
    /// tie and the seeded coin decides; with one, the tagged candidate
    /// has to win.
    ///
    /// This is also the only test that can see the fifth factor's
    /// OPERATOR. The shipped `[circadian]` table is commented out, so in
    /// every other fixture in the suite the drive is exactly 1.0 - and
    /// `x * 1.0` and `x / 1.0` are the same number. A mutation sweep found
    /// that hole before a player would have: the multiply could have been
    /// a divide for as long as the table stayed off, and turned every
    /// authored night-time preference into a night-time aversion on the
    /// day it was switched on.
    #[test]
    fn the_sleep_drive_steers_choice_toward_the_object_tagged_for_it() {
        fn tagged_bed() -> CompiledObject {
            let mut sleeping = test_content::interaction("use_it", &[(NeedId::Energy, 40.0)], 15);
            sleeping.tags = vec!["sleep".to_string()];
            test_content::object_offering("bed", vec![sleeping])
        }
        fn objects() -> Vec<CompiledObject> {
            vec![
                test_content::object("couch", &[(NeedId::Energy, 40.0)], 15),
                tagged_bed(),
            ]
        }
        // Decisive, so the assertions below are about scoring rather than
        // about one roll of the dice - the same reasoning, and the same
        // two knobs, as every other golden-winner fixture here.
        fn knobs() -> Tuning {
            Tuning {
                choice_temperature: DECISIVE_TEMPERATURE,
                duration_variance: 0.0,
                ..test_content::tuning()
            }
        }

        let picks_bed = |content: &'static ContentPack| -> bool {
            let mut sim = test_content::sim_with(16, 16, content);
            let couch = sim
                .world_mut()
                .spawn((Position { x: 5.0, y: 8.0 }, SmartObject(ObjectDefId(0))))
                .id();
            let bed = sim
                .world_mut()
                .spawn((Position { x: 11.0, y: 8.0 }, SmartObject(ObjectDefId(1))))
                .id();
            let mut needs = Needs::all_at(NEED_MAX);
            needs.set(NeedId::Energy, 20.0);
            let agent = sim
                .world_mut()
                .spawn((Agent, Position { x: 8.0, y: 8.0 }, needs))
                .id();
            for _ in 0..40 {
                sim.tick();
                if let Some(target) = sim.world().get::<Target>(agent) {
                    if target.object == bed {
                        return true;
                    }
                    if target.object == couch {
                        return false;
                    }
                }
            }
            panic!("the sim never chose anything");
        };

        // The measured baseline. Without it, "the rhythm won" cannot be
        // told apart from "the coin landed on the bed anyway".
        assert!(
            !picks_bed(test_content::pack_tuned(objects(), knobs())),
            "with no rhythm the two candidates tie and the shipped seed's \
             coin must land on the couch; if a seed change moves this, the \
             case below needs a new baseline, not deletion"
        );

        // The clock starts at midnight and the sim decides within a few
        // ticks, so it reads the top of this curve: a bed worth roughly
        // four times its bare advert, against a couch worth exactly it.
        let nocturnal = test_content::pack_with_circadian(
            objects(),
            knobs(),
            "sleep",
            vec![(0, 4.0), (720, 0.25)],
        );
        assert!(
            picks_bed(nocturnal),
            "at midnight the sleep-tagged bed must beat the equidistant, \
             equally-urgent couch - and beat the tie coin the baseline \
             above shows falls the other way"
        );
    }
}
