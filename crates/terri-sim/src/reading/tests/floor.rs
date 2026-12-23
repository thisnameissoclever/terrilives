//! Late book returns and floor books
//! (`docs/specs/2026-11-19-late-book-returns.md`). Owner ruling 2026-11-17:
//! at the lateness limit a reader still returning a book drops it where they
//! stand and leaves; housemates pick up floor books and shelve them on their
//! own.
use super::*;
use terri_core::books::BookCopy;

/// The fixture's shift: a day shift starting at this tick, every day.
const START: u64 = 400;

/// The reading fixture with a far armchair, a front door and a job for the
/// reader, with the career's random events off. Returns the fixture's
/// values with the far armchair in place of the near seat.
fn working_reader(limit: u32) -> (Sim, Entity, Entity, Entity, String) {
    let (mut sim, person, shelf, _near, title) = fixture("armchair");
    let mut pack = sim.world().resource::<Content>().0.clone();
    pack.lot.front_door = Some((0, 0));
    pack.tuning.work_lateness_limit_ticks = limit;
    pack.tuning.work_lateness_ramp_ticks = pack.tuning.work_lateness_ramp_ticks.min(limit.max(1));
    pack.tuning.career_search_chance = 0.0;
    pack.tuning.career_review_noise = 0.0;
    pack.tuning.career_fire_base = 0.0;
    pack.tuning.career_demote_base = 0.0;
    pack.tuning.career_promote_base = 0.0;
    pack.tuning.career_raise_base = 0.0;
    pack.careers[0].shift_start = START as u32;
    pack.careers[0].shift_ticks = 480;
    pack.careers[0].working_days = 0b1111111;
    let content = Content(Box::leak(Box::new(pack)));
    sim.world_mut().insert_resource(content);
    let far = sim.spawn_object(
        Position { x: 17.0, y: 16.0 },
        content.0.find("armchair").unwrap(),
    );
    sim.world_mut().entity_mut(person).insert(Career(0));
    issue(
        &mut sim,
        SimCommand::SetCareerAutonomy {
            change: false,
            search: false,
        },
    );
    sim.flush_commands();
    (sim, person, shelf, far, title)
}

/// Turns a player's reading into the housemate's own: the journey loses its
/// order, as an autonomous reading has none, so nothing a player asked for
/// holds the departure.
fn make_autonomous(sim: &mut Sim, person: Entity) {
    let world = sim.world_mut();
    world.get_mut::<IntentQueue>(person).unwrap().clear();
    world
        .resource_mut::<crate::player_actions::PlayerActions>()
        .orders
        .retain(|(owner, _), _| *owner != person);
    world
        .entity_mut(person)
        .remove::<crate::player_actions::FrontOrder>();
    world.get_mut::<ReadingJourney>(person).unwrap().order = None;
}

/// Reads at `seat` until the reading has begun, makes it the housemate's
/// own, and runs to the tick before the shift starts.
fn reading_at_the_start(sim: &mut Sim, person: Entity, seat: Entity, title: &str) {
    read(sim, person, seat, title, false);
    until(sim, person, ReadingStage::Read);
    make_autonomous(sim, person);
    sim.world_mut().resource_mut::<SimClock>().tick = START - 1;
    assert_eq!(
        stage(sim, person),
        Some(ReadingStage::Read),
        "reading before the start"
    );
    sim.tick();
    assert_eq!(now(sim), START);
    assert!(
        matches!(
            stage(sim, person),
            Some(ReadingStage::Return | ReadingStage::WaitingReturn)
        ),
        "the shift start sent the reader back to the bookcase"
    );
}

fn now(sim: &Sim) -> u64 {
    sim.world().resource::<SimClock>().tick
}
fn away(sim: &Sim, person: Entity) -> bool {
    sim.world().get::<Commuting>(person).is_some() || sim.world().get::<AtWork>(person).is_some()
}
fn copy(sim: &Sim) -> BookCopy {
    sim.book_copies()[0].clone()
}

/// Ticks until the worker is away and returns the first tick seen away.
fn departure(sim: &mut Sim, person: Entity, within: u64) -> u64 {
    for _ in 0..within {
        sim.tick();
        if away(sim, person) {
            return now(sim);
        }
    }
    panic!("did not leave within {within} ticks of {}", now(sim));
}

/// A second housemate with nothing to do: every need full, no job.
fn idle_housemate(sim: &mut Sim, at: (f32, f32)) -> Entity {
    let id = sim.world_mut().resource_mut::<SimIdAllocator>().issue();
    sim.world_mut()
        .spawn((
            Agent,
            id,
            Position { x: at.0, y: at.1 },
            Needs::all_at(100.0),
            IntentQueue::default(),
            Personality::default(),
            Relationships::default(),
            Satisfaction::from_value(0.0),
        ))
        .id()
}

/// Rewrites the first copy in the library with `edit`, validated as a load
/// would, so a test can lay a book on the floor as a save may hold it.
fn edit_copy(sim: &mut Sim, edit: impl FnOnce(&mut BookCopy)) {
    let mut saved = sim.world().resource::<BookLibrary>().state().clone();
    edit(&mut saved.copies[0]);
    let library = with_book_world(sim.world(), |context| {
        BookLibrary::from_saved(saved, context)
    })
    .expect("a valid floor book");
    sim.world_mut().insert_resource(library);
}

fn on_the_floor(copy: &BookCopy) -> bool {
    matches!(copy.location, BookLocation::Lot { .. }) && copy.borrower.is_none()
}

/// [LB-cap]: the walk back to the bookcase is longer than the allowance.
/// The worker walks back from the start, and on the start plus the limit
/// leaves the book on the floor where they stand and departs that tick,
/// keeping the book's home.
#[test]
fn a_reader_still_returning_at_the_limit_leaves_the_book_and_departs_at_the_limit() {
    let (mut sim, person, shelf, far, title) = working_reader(25);
    purchase(&mut sim, Some(shelf), &title);
    let home = copy(&sim).home;
    reading_at_the_start(&mut sim, person, far, &title);
    let mut returning = false;
    let mut last_position = None;
    for _ in 0..200 {
        let before = *sim.world().get::<Position>(person).unwrap();
        sim.tick();
        if away(&sim, person) {
            last_position = Some(before);
            break;
        }
        returning |= matches!(
            stage(&sim, person),
            Some(ReadingStage::Return | ReadingStage::WaitingReturn)
        );
    }
    assert!(
        returning,
        "the case under test: the worker walked the book back first"
    );
    assert_eq!(now(&sim), START + 25, "left on the tick the allowance ends");
    let book = copy(&sim);
    assert!(
        on_the_floor(&book),
        "the book is left on the floor: {book:?}"
    );
    assert_eq!(book.home, home, "the floor book keeps its home");
    let at = last_position.unwrap();
    assert_eq!(
        book.location,
        BookLocation::Lot { x: at.x, y: at.y },
        "where the worker stood"
    );
    assert!(sim.world().get::<ReadingJourney>(person).is_none());
}

/// The cap is exact: one tick before the limit the worker is still at home
/// with the book in hand.
#[test]
fn the_book_is_still_in_hand_one_tick_before_the_limit() {
    let (mut sim, person, shelf, far, title) = working_reader(25);
    purchase(&mut sim, Some(shelf), &title);
    reading_at_the_start(&mut sim, person, far, &title);
    while now(&sim) < START + 24 {
        sim.tick();
    }
    assert!(!away(&sim, person));
    assert!(matches!(copy(&sim).location, BookLocation::Carried(_)));
    sim.tick();
    assert!(away(&sim, person));
    assert!(on_the_floor(&copy(&sim)));
}

/// A return that ends inside the allowance shelves the book first, as
/// before: the near armchair's walk back is short.
#[test]
fn a_return_inside_the_limit_shelves_the_book_before_leaving() {
    let (mut sim, person, shelf, _far, title) = working_reader(60);
    let near = sim.spawn_object(
        Position { x: 5.0, y: 5.0 },
        sim.world()
            .resource::<Content>()
            .0
            .find("armchair")
            .unwrap(),
    );
    purchase(&mut sim, Some(shelf), &title);
    reading_at_the_start(&mut sim, person, near, &title);
    let left = departure(&mut sim, person, 200);
    assert!(left < START + 60, "left at {left}, inside the allowance");
    assert!(matches!(copy(&sim).location, BookLocation::Shelf(_)));
}

/// A limit of 0 keeps the return unbounded, as a world from a pack
/// published before the lateness knobs always had.
#[test]
fn a_limit_of_zero_keeps_the_book_return_unbounded() {
    let (mut sim, person, shelf, far, title) = working_reader(0);
    purchase(&mut sim, Some(shelf), &title);
    reading_at_the_start(&mut sim, person, far, &title);
    let left = departure(&mut sim, person, 300);
    assert!(
        left > START + 25,
        "the long walk back ran to the end: {left}"
    );
    assert!(matches!(copy(&sim).location, BookLocation::Shelf(_)));
}

/// [LB-floor]: an idle housemate walks to a book on the floor, picks it up
/// and puts it back in its home slot through the ordinary return.
#[test]
fn an_idle_housemate_shelves_a_floor_book() {
    let (mut sim, person, shelf, _seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    sim.world_mut()
        .entity_mut(person)
        .insert(Needs::all_at(100.0));
    let home = copy(&sim).home;
    edit_copy(&mut sim, |book| {
        book.location = BookLocation::Lot { x: 15.0, y: 12.0 }
    });
    let mut picked = false;
    for _ in 0..1500 {
        sim.tick();
        picked |= stage(&sim, person) == Some(ReadingStage::Return);
        if matches!(copy(&sim).location, BookLocation::Shelf(_)) {
            break;
        }
    }
    assert!(picked, "the housemate carried it back");
    assert_eq!(copy(&sim).location, BookLocation::Shelf(home.unwrap()));
    assert!(copy(&sim).borrower.is_none());
    assert!(sim.world().get::<ReadingJourney>(person).is_none());
}

/// Two idle housemates and one floor book: only one ever sets off for it,
/// once, and the other never claims it, so there is no race and no back and
/// forth.
#[test]
fn two_idle_housemates_never_race_for_one_floor_book() {
    let (mut sim, first, shelf, seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    // Nothing else to do: with the armchair gone both housemates are idle.
    sim.world_mut().despawn(seat);
    sim.world_mut()
        .entity_mut(first)
        .insert(Needs::all_at(100.0));
    let second = idle_housemate(&mut sim, (1.0, 2.0));
    edit_copy(&mut sim, |book| {
        book.location = BookLocation::Lot { x: 15.0, y: 12.0 }
    });
    let tile = (15, 12);
    let heading = |sim: &Sim, person: Entity| {
        sim.world().get::<Target>(person).is_none()
            && sim
                .world()
                .get::<Path>(person)
                .is_some_and(|path| path.steps.last() == Some(&tile))
    };
    let mut set_off = [0, 0];
    let mut was = [false, false];
    let mut carried_by = std::collections::BTreeSet::new();
    for _ in 0..1500 {
        sim.tick();
        for (n, person) in [first, second].into_iter().enumerate() {
            let now = heading(&sim, person);
            if now && !was[n] {
                set_off[n] += 1;
            }
            was[n] = now;
            if sim.world().get::<ReadingJourney>(person).is_some() {
                carried_by.insert(n);
            }
        }
        assert!(
            !(was[0] && was[1]),
            "both housemates headed for the one book"
        );
        if matches!(copy(&sim).location, BookLocation::Shelf(_)) {
            break;
        }
    }
    assert!(matches!(copy(&sim).location, BookLocation::Shelf(_)));
    assert_eq!(
        set_off.iter().sum::<u32>(),
        1,
        "one walk to the book: {set_off:?}"
    );
    assert_eq!(carried_by.len(), 1, "one housemate carried it");
}

/// A sleeper, a worker at work and a housemate busy with an interaction
/// never pick up a book they stand on; a free housemate does.
#[test]
fn a_sleeping_working_or_busy_housemate_never_picks_up_a_floor_book() {
    let (mut sim, person, shelf, _seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    let pack = sim.world().resource::<Content>().0;
    let bed = pack.find("bed").unwrap();
    let sleep = pack
        .object(bed)
        .interactions
        .iter()
        .position(|a| a.tags.iter().any(|t| t == "sleep"))
        .unwrap_or(0) as u32;
    let now = now(&sim);
    sim.world_mut().entity_mut(person).insert(Eating {
        object: bed,
        interaction: sleep,
        remaining_ticks: 100,
    });
    assert!(
        !super::super::floor::free_to_tidy(sim.world(), person, now),
        "asleep"
    );
    sim.world_mut()
        .entity_mut(person)
        .remove::<Eating>()
        .insert(AtWork {
            remaining_ticks: 100,
        });
    assert!(
        !super::super::floor::free_to_tidy(sim.world(), person, now),
        "at work"
    );
    sim.world_mut().entity_mut(person).remove::<AtWork>();
    assert!(
        super::super::floor::free_to_tidy(sim.world(), person, now),
        "free"
    );
    let at = *sim.world().get::<Position>(person).unwrap();
    edit_copy(&mut sim, |book| {
        book.location = BookLocation::Lot { x: at.x, y: at.y }
    });
    sim.world_mut().entity_mut(person).insert(Eating {
        object: bed,
        interaction: sleep,
        remaining_ticks: 100,
    });
    crate::reading::floor::pick_up_arrivals(sim.world_mut());
    assert!(on_the_floor(&copy(&sim)), "a sleeper leaves it");
    sim.world_mut()
        .entity_mut(person)
        .remove::<Eating>()
        .insert(Needs::with(NeedId::Hunger, 0.0));
    crate::reading::floor::pick_up_arrivals(sim.world_mut());
    assert!(on_the_floor(&copy(&sim)), "a critical need comes first");
    sim.world_mut()
        .entity_mut(person)
        .insert(Needs::all_at(100.0));
    crate::reading::floor::pick_up_arrivals(sim.world_mut());
    assert_eq!(
        stage(&sim, person),
        Some(ReadingStage::Return),
        "a free housemate takes it"
    );
}

/// A book an older save left on the floor with no home is given a free
/// slot and shelved.
#[test]
fn a_floor_book_with_no_home_is_given_a_slot_and_shelved() {
    let (mut sim, person, shelf, _seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    sim.world_mut()
        .entity_mut(person)
        .insert(Needs::all_at(100.0));
    edit_copy(&mut sim, |book| {
        book.home = None;
        book.location = BookLocation::Lot { x: 12.0, y: 4.0 };
    });
    for _ in 0..1500 {
        sim.tick();
        if matches!(copy(&sim).location, BookLocation::Shelf(_)) {
            break;
        }
    }
    let book = copy(&sim);
    assert!(matches!(book.location, BookLocation::Shelf(_)), "{book:?}");
    assert_eq!(book.location, BookLocation::Shelf(book.home.unwrap()));
}

/// A book a reader dropped by dying is shelved by the housemate left.
#[test]
fn a_book_dropped_by_a_death_is_shelved_by_a_housemate() {
    let (mut sim, reader, shelf, seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    let other = idle_housemate(&mut sim, (1.0, 2.0));
    read(&mut sim, reader, seat, &title, false);
    until(&mut sim, reader, ReadingStage::Read);
    sim.tick();
    sim.world_mut()
        .entity_mut(reader)
        .insert((SimName("Reader".into()), Needs::with(NeedId::Hunger, 0.0)));
    let threshold = sim.world().resource::<Content>().0.tuning.death_after_ticks;
    sim.world_mut()
        .resource_mut::<terri_core::save::SavedMortality>()
        .counts = vec![(reader.index_u32(), threshold - 1)];
    sim.tick();
    assert!(sim.world().get_entity(reader).is_err());
    assert!(on_the_floor(&copy(&sim)));
    for _ in 0..1500 {
        sim.tick();
        if matches!(copy(&sim).location, BookLocation::Shelf(_)) {
            break;
        }
    }
    assert!(matches!(copy(&sim).location, BookLocation::Shelf(_)));
    assert!(sim.world().get_entity(other).is_ok());
}

/// The fixture with its only book on the floor at (15, 12) and a reader
/// with every need full, the start of every floor book walk below.
fn floor_world() -> (Sim, Entity) {
    let (mut sim, person, shelf, _seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    sim.world_mut()
        .entity_mut(person)
        .insert(Needs::all_at(100.0));
    edit_copy(&mut sim, |book| {
        book.location = BookLocation::Lot { x: 15.0, y: 12.0 }
    });
    (sim, person)
}

#[test]
fn floor_book_claims_require_a_position_and_a_housemate_identity() {
    for remove_identity in [true, false] {
        let (mut sim, person) = floor_world();
        let book_tile = Position { x: 15.0, y: 12.0 };
        let incomplete = idle_housemate(&mut sim, (book_tile.x, book_tile.y));
        if remove_identity {
            sim.world_mut().entity_mut(incomplete).remove::<SimId>();
            let saved = sim.save_snapshot_v28();
            sim.load_snapshot_v28(saved.clone()).unwrap();
            assert_eq!(sim.save_snapshot_v28(), saved);
        } else {
            sim.world_mut().entity_mut(incomplete).remove::<Position>();
        }
        sim.world_mut()
            .entity_mut(person)
            .insert(AtWork { remaining_ticks: 1 });
        crate::reading::floor::claim(sim.world_mut());
        crate::reading::floor::pick_up_arrivals(sim.world_mut());
        assert!(on_the_floor(&copy(&sim)));
        assert!(sim.world().get::<Path>(incomplete).is_none());
        assert!(stage(&sim, incomplete).is_none());

        sim.world_mut()
            .entity_mut(person)
            .remove::<AtWork>()
            .insert(book_tile);
        crate::reading::floor::pick_up_arrivals(sim.world_mut());
        assert!(stage(&sim, person).is_some());
        assert_eq!(
            copy(&sim).borrower,
            sim.world().get::<SimId>(person).copied()
        );
    }
}

/// Whether a world has reached the state a save is taken in.
type Reached = fn(&Sim, Entity) -> bool;

/// A save on the way to a floor book and a save on the way back to the
/// bookcase each load into a second world that then runs beside an
/// uninterrupted one, tick for tick with equal hashes, until well after the
/// book is back on its shelf.
#[test]
fn a_save_mid_walk_and_mid_return_continues_identically() {
    let phases: [(&str, Reached); 2] = [
        ("on the way to the book", |sim, person| {
            sim.world().get::<Target>(person).is_none()
                && sim
                    .world()
                    .get::<Path>(person)
                    .is_some_and(|path| path.steps.last() == Some(&(15, 12)))
        }),
        ("on the way back", |sim, person| {
            stage(sim, person) == Some(ReadingStage::Return)
                && sim.world().get::<Path>(person).is_some()
        }),
    ];
    for (name, reached) in phases {
        let (mut uninterrupted, person) = floor_world();
        for _ in 0..1500 {
            if reached(&uninterrupted, person) {
                break;
            }
            uninterrupted.tick();
        }
        assert!(reached(&uninterrupted, person), "never {name}");
        let saved = uninterrupted.current_v19_view();
        let (mut loaded, _) = floor_world();
        loaded.load_current_v19_view(saved).unwrap();
        assert_eq!(
            loaded.world_hash(),
            uninterrupted.world_hash(),
            "{name}: on load"
        );
        let mut after_shelving = None;
        for tick in 0..1500 {
            uninterrupted.tick();
            loaded.tick();
            assert_eq!(
                loaded.world_hash(),
                uninterrupted.world_hash(),
                "{name}: tick {tick} after the load"
            );
            if after_shelving.is_none()
                && matches!(copy(&uninterrupted).location, BookLocation::Shelf(_))
            {
                after_shelving = Some(tick + 20);
            }
            if after_shelving == Some(tick) {
                break;
            }
        }
        assert!(after_shelving.is_some(), "{name}: the book was shelved");
        assert_eq!(copy(&loaded).location, copy(&uninterrupted).location);
    }
}

/// Replaces the earlier seed-12 search from
/// `docs/specs/2026-11-19-late-book-returns-verification.md`, which drifted to
/// a one-tick guard margin as household schedules changed. This builds the
/// late return directly in the shipped household by expanding the south yard,
/// placing an armchair far from the shipped bookcase, and asserting both
/// Casey's shift-start precondition and a wide uncapped departure margin.
fn shipped_casey_late_return_world(capped: bool) -> (Sim, Entity, SimId, u64, u64) {
    let mut sim = Sim::new_from_shipped_lot();
    sim.world_mut()
        .insert_resource(Funds::from_dollars(1_000_000));
    let mut pack = sim.world().resource::<Content>().0.clone();
    let limit = u64::from(pack.tuning.work_lateness_limit_ticks);
    let day_ticks = u64::from(pack.tuning.day_ticks);
    if !capped {
        pack.tuning.work_lateness_limit_ticks = 0;
    }
    let content = Content(Box::leak(Box::new(pack)));
    sim.world_mut().insert_resource(content);

    let casey = sim
        .world_mut()
        .query::<(Entity, &SimName)>()
        .iter(sim.world())
        .find(|(_, name)| name.0 == "Casey")
        .map(|(entity, _)| entity)
        .expect("the shipped household has Casey");
    let casey_id = *sim.world().get::<SimId>(casey).unwrap();
    sim.world_mut().entity_mut(casey).insert(Career(0));
    issue(
        &mut sim,
        SimCommand::SetCareerAutonomy {
            change: false,
            search: false,
        },
    );
    sim.flush_commands();

    sim.begin_build().unwrap();
    for _ in 0..4 {
        issue(&mut sim, SimCommand::BuyLand { side: 1 });
        sim.flush_commands();
        assert!(
            sim.world()
                .resource::<crate::placement::LotEditState>()
                .last_land_result
                .unwrap()
                .reason
                .is_none(),
            "south land expansion succeeds"
        );
    }
    let armchair = content.0.find("armchair").unwrap();
    issue(
        &mut sim,
        SimCommand::BuyObject {
            definition: armchair.0,
            x: 18,
            y: 52,
            facing: content.0.object(armchair).base_facing,
        },
    );
    sim.flush_commands();
    assert!(
        sim.world()
            .resource::<crate::placement::LotEditState>()
            .last_purchase_result
            .unwrap()
            .reason
            .is_none(),
        "far armchair placement succeeds"
    );
    let review = sim
        .prepare_build_commit(crate::rooms::RoomChoices::default())
        .unwrap();
    sim.commit_build_with_access_ack(review.token).unwrap();
    sim.end_build().unwrap();

    let far = sim
        .world_mut()
        .query::<(Entity, &SmartObject, &Position)>()
        .iter(sim.world())
        .find(|(_, obj, pos)| {
            obj.0 == armchair && pos.x.round() as u32 == 18 && pos.y.round() as u32 == 52
        })
        .map(|(entity, _, _)| entity)
        .expect("far armchair exists after Build confirm");
    let shelf = sim
        .world_mut()
        .query::<(Entity, &SmartObject)>()
        .iter(sim.world())
        .find(|(_, obj)| content.0.object(obj.0).shelf_capacity > 0)
        .map(|(entity, _)| entity)
        .expect("the shipped household has a bookcase");
    let title = sim
        .book_copies()
        .iter()
        .find(|copy| matches!(copy.location, BookLocation::Shelf(_)))
        .map(|copy| copy.title_id.clone())
        .unwrap_or_else(|| {
            let first = content.0.books[0].id.clone();
            purchase(&mut sim, Some(shelf), &first);
            first
        });

    let residents: Vec<Entity> = sim
        .world_mut()
        .query_filtered::<Entity, With<Agent>>()
        .iter(sim.world())
        .collect();
    for resident in &residents {
        sim.world_mut()
            .entity_mut(*resident)
            .insert(Needs::all_at(80.0));
    }

    read(&mut sim, casey, far, &title, false);
    until(&mut sim, casey, ReadingStage::Read);
    make_autonomous(&mut sim, casey);

    let (shift_start, _) = crate::shifts::next_start(sim.world(), content.0, casey, now(&sim), 7)
        .expect("Casey has a scheduled shift within seven days");
    for resident in residents {
        sim.world_mut()
            .entity_mut(resident)
            .insert(Needs::all_at(80.0));
    }
    sim.world_mut().resource_mut::<SimClock>().tick = shift_start - 1;
    assert_eq!(
        stage(&sim, casey),
        Some(ReadingStage::Read),
        "Casey is reading right before her shift starts"
    );
    assert!(
        sim.book_copies().iter().any(
            |copy| matches!(copy.location, BookLocation::Carried(holder) if holder == casey_id)
        ),
        "Casey is holding a book right before her shift starts"
    );

    sim.tick();
    assert_eq!(now(&sim), shift_start);
    assert!(
        sim.book_copies().iter().any(
            |copy| matches!(copy.location, BookLocation::Carried(holder) if holder == casey_id)
        ),
        "Casey is still carrying her book at shift start"
    );
    assert!(
        matches!(
            stage(&sim, casey),
            Some(ReadingStage::Return | ReadingStage::WaitingReturn)
        ),
        "Casey started returning her book at shift start"
    );
    (sim, casey, casey_id, shift_start, limit.max(day_ticks))
}

#[test]
fn shipped_household_casey_leaves_at_the_limit_and_her_book_is_shelved() {
    let (mut capped, casey, _casey_id, shift_start, day_ticks) =
        shipped_casey_late_return_world(true);
    let limit = u64::from(
        capped
            .world()
            .resource::<Content>()
            .0
            .tuning
            .work_lateness_limit_ticks,
    );
    let left = departure(&mut capped, casey, limit + 200);
    assert_eq!(left, shift_start + limit, "Casey left at the limit");
    let dropped = capped
        .book_copies()
        .iter()
        .find(|copy| on_the_floor(copy))
        .map(|copy| copy.id)
        .expect("Casey's book is on the floor");
    let mut shelved = None;
    for _ in 0..day_ticks {
        capped.tick();
        let book = capped
            .book_copies()
            .iter()
            .find(|copy| copy.id == dropped)
            .unwrap();
        if matches!(book.location, BookLocation::Shelf(_)) {
            shelved = Some(now(&capped));
            break;
        }
    }
    shelved.expect("a shipped housemate shelved the dropped book within a day");

    let (mut uncapped, uncapped_casey, uncapped_casey_id, uncapped_start, _) =
        shipped_casey_late_return_world(false);
    let uncapped_book = uncapped
        .book_copies()
        .iter()
        .find(|copy| {
            matches!(copy.location, BookLocation::Carried(holder) if holder == uncapped_casey_id)
        })
        .map(|copy| copy.id)
        .expect("Casey is carrying her book at shift start");
    let uncapped_left = departure(&mut uncapped, uncapped_casey, limit + 400);
    assert!(
        uncapped_left >= uncapped_start + limit + 30,
        "expected at least a 30-tick guard margin without the cap; left at {uncapped_left} vs limit {}",
        uncapped_start + limit
    );
    let returned = uncapped
        .book_copies()
        .iter()
        .find(|copy| copy.id == uncapped_book)
        .expect("Casey's book still exists");
    assert!(
        matches!(returned.location, BookLocation::Shelf(_)),
        "without the cap, Casey shelves her book before leaving; got {:?}",
        returned.location
    );
}

/// A critical need comes before a floor book, and so does an open shift:
/// neither housemate sets off for it, while the same housemate with every
/// need full and no shift does.
#[test]
fn a_crisis_or_an_open_shift_comes_before_a_floor_book() {
    let (mut sim, person, shelf, _seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    edit_copy(&mut sim, |book| {
        book.location = BookLocation::Lot { x: 15.0, y: 12.0 }
    });
    let heads_for_the_book = |sim: &mut Sim| {
        crate::reading::floor::claim(sim.world_mut());
        let walking = sim
            .world()
            .get::<Path>(person)
            .is_some_and(|path| path.steps.last() == Some(&(15, 12)));
        sim.world_mut().entity_mut(person).remove::<Path>();
        walking
    };
    sim.world_mut()
        .entity_mut(person)
        .insert(Needs::with(NeedId::Hunger, 0.0));
    assert!(!heads_for_the_book(&mut sim), "a crisis comes first");
    sim.world_mut()
        .entity_mut(person)
        .insert(Needs::all_at(100.0));
    let id = *sim.world().get::<SimId>(person).unwrap();
    let tick = now(&sim);
    sim.world_mut()
        .resource_mut::<crate::attendance::Attendance>()
        .shifts
        .insert(
            id,
            terri_core::save_v17::SavedScheduledShift {
                sim: id.0,
                career: 0,
                start_tick: tick,
                end_tick: tick + 480,
                worked_ticks: 0,
                accounted_tick: tick,
                pay_cents: 0,
                settled: false,
                legacy: false,
            },
        );
    assert!(!heads_for_the_book(&mut sim), "an open shift comes first");
    sim.world_mut()
        .resource_mut::<crate::attendance::Attendance>()
        .shifts
        .remove(&id);
    assert!(heads_for_the_book(&mut sim), "a free housemate goes for it");
}

/// Illness slice 2, decided rule 6: a worker kept home sick for an open
/// shift is not due at work, so they tidy a floor book.
#[test]
fn a_worker_home_sick_tidies_a_floor_book() {
    let (mut sim, person, shelf, _seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    edit_copy(&mut sim, |book| {
        book.location = BookLocation::Lot { x: 15.0, y: 12.0 }
    });
    sim.world_mut()
        .entity_mut(person)
        .insert(Needs::all_at(100.0));
    let id = *sim.world().get::<SimId>(person).unwrap();
    let tick = now(&sim);
    sim.world_mut()
        .resource_mut::<crate::attendance::Attendance>()
        .shifts
        .insert(
            id,
            terri_core::save_v17::SavedScheduledShift {
                sim: id.0,
                career: 0,
                start_tick: tick,
                end_tick: tick + 480,
                worked_ticks: 0,
                accounted_tick: tick,
                pay_cents: 0,
                settled: false,
                legacy: false,
            },
        );
    sim.world_mut()
        .resource_mut::<crate::attendance::SickDays>()
        .mark_home(id, tick, 2);
    crate::reading::floor::claim(sim.world_mut());
    assert!(
        sim.world()
            .get::<Path>(person)
            .is_some_and(|path| path.steps.last() == Some(&(15, 12))),
        "the worker home sick sets off for the book"
    );
}

/// Review finding R2: a worker kept home sick whom the player has sent to
/// work, but who has not left yet, is due at work again, so a floor book
/// does not hold them.
#[test]
fn a_worker_home_sick_but_sent_to_work_leaves_a_floor_book() {
    let (mut sim, person, shelf, _seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    edit_copy(&mut sim, |book| {
        book.location = BookLocation::Lot { x: 15.0, y: 12.0 }
    });
    sim.world_mut()
        .entity_mut(person)
        .insert(Needs::all_at(100.0));
    let id = *sim.world().get::<SimId>(person).unwrap();
    let tick = now(&sim);
    let mut attendance = sim
        .world_mut()
        .resource_mut::<crate::attendance::Attendance>();
    attendance.shifts.insert(
        id,
        terri_core::save_v17::SavedScheduledShift {
            sim: id.0,
            career: 0,
            start_tick: tick,
            end_tick: tick + 480,
            worked_ticks: 0,
            accounted_tick: tick,
            pay_cents: 0,
            settled: false,
            legacy: false,
        },
    );
    attendance.bind_manual_trip(id, tick);
    sim.world_mut()
        .resource_mut::<crate::attendance::SickDays>()
        .mark_home(id, tick, 2);
    crate::reading::floor::claim(sim.world_mut());
    assert!(
        sim.world().get::<Path>(person).is_none(),
        "the worker sent to work leaves the book"
    );
}

/// Illness slice 2, [IL-work] item 1: a reader kept home sick when the
/// shift starts keeps reading instead of taking the book back to leave.
#[test]
fn a_reader_kept_home_sick_keeps_reading() {
    let (mut sim, person, shelf, far, title) = working_reader(60);
    let mut pack = sim.world().resource::<Content>().0.clone();
    crate::test_content::with_sick_day_kind(&mut pack);
    sim.world_mut()
        .insert_resource(Content(Box::leak(Box::new(pack))));
    let id = *sim.world().get::<SimId>(person).unwrap();
    // A one-day course is at its worst from minute 360 to minute 1368.
    crate::illness::start(
        sim.world_mut(),
        id,
        crate::test_content::SICK_DAY_KIND,
        0,
        1,
    );
    purchase(&mut sim, Some(shelf), &title);
    read(&mut sim, person, far, &title, false);
    until(&mut sim, person, ReadingStage::Read);
    make_autonomous(&mut sim, person);
    sim.world_mut().resource_mut::<SimClock>().tick = START - 1;
    for _ in 0..30 {
        sim.tick();
        assert_eq!(
            stage(&sim, person),
            Some(ReadingStage::Read),
            "still reading at {}",
            now(&sim)
        );
        assert!(!away(&sim, person));
    }
    assert!(sim
        .world()
        .resource::<crate::attendance::SickDays>()
        .kept_home_rows()
        .any(|(sim, start, _)| sim == id && start == START));
}

/// [LB-cap] item 1: a journey cut off at the limit ends through the same
/// request a shift start makes, so a reader stopped mid-reading keeps the
/// life satisfaction the reading had earned, and the book still ends on the
/// floor.
#[test]
fn a_reader_cut_off_mid_reading_keeps_the_satisfaction_earned() {
    let (mut sim, person, shelf, seat, title) = fixture("armchair");
    purchase(&mut sim, Some(shelf), &title);
    read(&mut sim, person, seat, &title, false);
    until(&mut sim, person, ReadingStage::Read);
    for _ in 0..30 {
        sim.tick();
    }
    let earned = sim
        .world()
        .get::<ReadingJourney>(person)
        .unwrap()
        .earned_satisfaction;
    assert!(earned > 0.0, "the reading has earned something");
    let before = sim.world().get::<Satisfaction>(person).unwrap().value();
    crate::reading::floor::put_down_and_end(sim.world_mut(), person);
    let after = sim.world().get::<Satisfaction>(person).unwrap().value();
    assert!(
        after > before,
        "the earned satisfaction was paid: {before} to {after}"
    );
    assert!(on_the_floor(&copy(&sim)));
    assert!(sim.world().get::<ReadingJourney>(person).is_none());
}

/// [LB-floor]: a book whose bookcase cannot be reached from it is never
/// picked up. A wall across the lot leaves the bookcase on one side and the
/// housemate and the book on the other; before the check a tidier would
/// pick the book up and stand waiting to return it forever.
#[test]
fn a_book_that_cannot_reach_its_bookcase_is_never_picked_up() {
    let (mut sim, person) = floor_world();
    wall_across_the_lot(&mut sim);
    sim.world_mut()
        .entity_mut(person)
        .insert(Position { x: 2.0, y: 15.0 });
    for _ in 0..600 {
        sim.tick();
        assert!(on_the_floor(&copy(&sim)), "the book stays on the floor");
        assert!(sim.world().get::<ReadingJourney>(person).is_none());
        let heading_for_it = sim
            .world()
            .get::<Path>(person)
            .is_some_and(|path| path.steps.last() == Some(&(15, 12)));
        assert!(!heading_for_it, "nobody sets off for it");
    }
}

/// [LB-floor]: a book on a tile nobody can reach is never claimed, and the
/// housemate goes on with their day. The bookcase and the housemate share
/// one side of the wall; the book lies on the other.
#[test]
fn a_book_on_an_unreachable_tile_is_never_claimed() {
    let (mut sim, person) = floor_world();
    wall_across_the_lot(&mut sim);
    for _ in 0..600 {
        sim.tick();
        assert!(on_the_floor(&copy(&sim)));
        assert!(sim.world().get::<ReadingJourney>(person).is_none());
    }
}

/// Blocks every tile of row 8, splitting the 20 by 20 fixture lot into the
/// bookcase's side (rows 0 to 7) and the far side (rows 9 to 19).
fn wall_across_the_lot(sim: &mut Sim) {
    for x in 0..20 {
        sim.world_mut()
            .resource_mut::<TileGrid>()
            .set_blocked(x, 8, true);
    }
}

/// A worker whose shift starts within the lateness limit, or who has a
/// departure an older save deferred, does not start tidying; the same
/// worker earlier in the day does.
#[test]
fn a_worker_due_soon_or_with_a_deferred_departure_does_not_tidy() {
    let (mut sim, person, _shelf, _far, _title) = working_reader(60);
    sim.world_mut().resource_mut::<SimClock>().tick = START - 30;
    assert!(
        !super::super::floor::free_to_tidy(sim.world(), person, START - 30),
        "the shift starts in 30 minutes"
    );
    sim.world_mut().resource_mut::<SimClock>().tick = START - 120;
    assert!(
        super::super::floor::free_to_tidy(sim.world(), person, START - 120),
        "two hours before the shift"
    );
    sim.world_mut().entity_mut(person).insert(PendingShift {
        scheduled_tick: START - 120,
        career: 0,
    });
    assert!(
        !super::super::floor::free_to_tidy(sim.world(), person, START - 120),
        "a deferred departure"
    );
}
