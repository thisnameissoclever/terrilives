use terri_data::schema::ObjectsFile;

fn resolve(source: &str) -> Result<ObjectsFile, terri_data::ContentError> {
    terri_data::hierarchy::resolve(toml::from_str(source).unwrap())
}

const SHOWER: &str = r#"
[[action_template]]
id = "washing"
[action_template.properties]
label = { set = "Wash" }
duration_ticks = { set = 9.0 }
slots = { set = 1.0 }
advertises = { set = { hygiene = 11.0, energy = -3.0 } }
tags = { set = ["washing"] }
sound_action = { set = "shower_water" }
[[category]]
id = "hygiene"
label = "Hygiene"
[category.properties]
price = { set = 40.0 }
rooms = { set = ["bathroom"] }
[[category.action]]
id = "wash"
template = "washing"
[[category.action]]
id = "rinse"
template = "washing"
[[object_type]]
id = "shower"
label = "Shower"
category = "hygiene"
[object_type.properties]
price = { scale = 2.0 }
rooms = { extend = ["utility"] }
[[object_type.action]]
id = "wash"
[object_type.action.properties]
duration_ticks = { scale = 0.5 }
tags = { extend = ["private"] }
[[model]]
id = "rain"
object_type = "shower"
[model.properties]
name = { set = "Rain" }
sprite = { set = "offlineShower" }
price = { scale = 1.5 }
[[model.action]]
id = "wash"
[model.action.properties]
duration_ticks = { scale = 0.5 }
label = { set = "Take a shower" }
sound_action = { remove = true }
advertises = { scale = 2.0 }
[[model.action]]
id = "quick_rinse"
template = "washing"
[model.action.properties]
duration_ticks = { set = 1.0 }
advertises = { replace = { hygiene = 4.0 } }
tags = { replace = ["quick"] }
"#;

#[test]
fn hygiene_shower_model_resolves_values_order_and_final_duration_rounding() {
    let resolved = resolve(SHOWER).unwrap();
    let object = &resolved.object[0];
    assert_eq!(object.id, "rain");
    assert_eq!(object.price, Some(120));
    assert_eq!(
        object.metadata.as_ref().unwrap().rooms,
        ["bathroom", "utility"]
    );
    assert_eq!(object.metadata.as_ref().unwrap().type_label, "Shower");
    assert_eq!(
        object
            .interaction
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        ["wash", "rinse", "quick_rinse"]
    );
    let wash = &object.interaction[0];
    assert_eq!(
        wash.duration_ticks, 2,
        "9 * 0.5 * 0.5 rounds once; layer rounding would produce 3"
    );
    assert_eq!(wash.label.as_deref(), Some("Take a shower"));
    assert_eq!(wash.sound_action, None);
    assert_eq!(wash.tags, ["washing", "private"]);
    assert_eq!(wash.advertises["hygiene"], 22.0);
    assert_eq!(wash.advertises["energy"], -6.0);
    assert_eq!(object.interaction[1].duration_ticks, 9);
    assert_eq!(object.interaction[2].duration_ticks, 1);
    assert_eq!(object.interaction[2].tags, ["quick"]);
    assert_eq!(object.interaction[2].advertises.len(), 1);
}

#[test]
fn template_durations_are_not_rounded_or_range_checked_before_inheritance() {
    let source = SHOWER
        .replace("duration_ticks = { set = 9.0 }", "duration_ticks = { set = 0.4 }")
        .replace("duration_ticks = { scale = 0.5 }", "duration_ticks = { scale = 10.0 }")
        .replace("id = \"rinse\"\ntemplate = \"washing\"", "id = \"rinse\"\ntemplate = \"washing\"\n[category.action.properties]\nduration_ticks = { scale = 10.0 }");
    let resolved = resolve(&source).unwrap();
    assert_eq!(resolved.object[0].interaction[0].duration_ticks, 40);
    assert_eq!(resolved.object[0].interaction[1].duration_ticks, 4);
}

#[test]
fn inherited_action_removal_and_model_only_action_keep_survivor_order() {
    let source = SHOWER.replace(
        "[[model.action]]\nid = \"quick_rinse\"",
        "[[model.action]]\nid = \"rinse\"\nremove = true\n[[model.action]]\nid = \"quick_rinse\"",
    );
    let resolved = resolve(&source).unwrap();
    assert_eq!(
        resolved.object[0]
            .interaction
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        ["wash", "quick_rinse"]
    );
}

#[test]
fn review_optional_satisfaction_can_remove_an_inherited_reward() {
    let source = SHOWER
        .replace(
            "label = { set = \"Wash\" }",
            "label = { set = \"Wash\" }\nsatisfaction = { set = 3.5 }",
        )
        .replace(
            "label = { set = \"Take a shower\" }",
            "label = { set = \"Take a shower\" }\nsatisfaction = { remove = true }",
        );
    let resolved = resolve(&source).expect("an optional reward can be removed");
    assert_eq!(resolved.object[0].interaction[0].satisfaction, 0.0);
    assert_eq!(resolved.object[0].interaction[1].satisfaction, 3.5);
    let required = source
        .replace(
            "satisfaction = { remove = true }",
            "advertises = { remove = true }",
        )
        .replace("advertises = { scale = 2.0 }", "");
    assert!(resolve(&required)
        .unwrap_err()
        .to_string()
        .contains("required advertises"));
}

#[test]
fn review_legacy_objects_cannot_author_resolved_classification_metadata() {
    let object = "[[object]]\nid = \"legacy\"\nname = \"Legacy\"\nsprite = \"offlineShower\"\n";
    let legacy: ObjectsFile = toml::from_str(object).unwrap();
    assert!(legacy.object[0].metadata.is_none());
    for metadata in [
        "{ category_id = \"missing\", category_label = \"\", type_id = \"missing\", type_label = \"\", rooms = [\"Office\", \"Office\"] }",
        "{ category_id = \"hygiene\", category_label = \"Hygiene\", type_id = \"shower\", type_label = \"Shower\", rooms = [\"bathroom\"] }",
    ] {
        let source = format!("{object}metadata = {metadata}\n");
        let error = toml::from_str::<ObjectsFile>(&source).expect_err("classification must come from the resolver");
        assert!(error.to_string().contains("unknown field `metadata`"));
    }
}

#[test]
fn review_unused_action_layers_reject_unknown_semantic_references() {
    let baseline = include_str!("../../../content/objects.toml");
    let headers = [
        "[[action_template]]\nid = \"unused\"\n[action_template.properties]\n",
        "[[category]]\nid = \"unused\"\nlabel = \"Unused\"\n[[category.action]]\nid = \"partial\"\n[category.action.properties]\n",
        "[[category]]\nid = \"unused_family\"\nlabel = \"Unused family\"\n[[object_type]]\nid = \"unused\"\nlabel = \"Unused\"\ncategory = \"unused_family\"\n[[object_type.action]]\nid = \"partial\"\n[object_type.action.properties]\n",
    ];
    for header in headers {
        for (property, unknown) in [
            (
                "advertises = { set = { unknown_need = 1.0 } }",
                "unknown_need",
            ),
            (
                "advertises = { extend = { unknown_need = 1.0 } }",
                "unknown_need",
            ),
            (
                "advertises = { replace = { unknown_need = 1.0 } }",
                "unknown_need",
            ),
            ("sound_action = { set = \"not_a_sound\" }", "not_a_sound"),
            (
                "completion_sound = { set = \"not_a_completion\" }",
                "not_a_completion",
            ),
            (
                "activity = { set = \"not_an_activity\" }",
                "not_an_activity",
            ),
            (
                "visual = { set = { action = \"not_a_pose\" } }",
                "not_a_pose",
            ),
            (
                "visual = { set = { anchor = \"not_an_anchor\" } }",
                "not_an_anchor",
            ),
            (
                "visual = { set = { facing = \"not_a_facing\" } }",
                "not_a_facing",
            ),
        ] {
            let source = format!("{baseline}\n{header}{property}\n");
            let result = compile_objects(toml::from_str(&source).unwrap());
            let error = match result {
                Err(error) => error.to_string(),
                Ok(_) => panic!("unused definitions must reject {property}"),
            };
            assert!(error.contains(unknown), "{error}");
            assert!(
                error.contains("unused"),
                "error must identify its authored owner: {error}"
            );
        }
    }
}

#[test]
fn review_partial_templates_keep_model_dependent_socket_validation_at_final_resolution() {
    let baseline = include_str!("../../../content/objects.toml");
    let template = r#"
[[action_template]]
id = "partial_seated_read"
[action_template.properties]
visual = { set = { action = "read", anchor = "object_socket", facing = "socket", socket = "later_seat" } }
"#;
    let unused = format!("{baseline}{template}");
    compile_objects(toml::from_str(&unused).unwrap())
        .expect("unused templates need no duration, slots, adverts, or model-owned socket");
    let model = r#"
[[category]]
id = "test_seating"
label = "Test seating"
[[object_type]]
id = "test_chair"
label = "Test chair"
category = "test_seating"
[[object_type.action]]
id = "test_read"
template = "partial_seated_read"
[object_type.action.properties]
duration_ticks = { set = 30.0 }
slots = { set = 1.0 }
advertises = { set = { fun = 10.0 } }
[[model]]
id = "test_chair_model"
object_type = "test_chair"
[model.properties]
name = { set = "Test chair model" }
sprite = { set = "offlineChair" }
action_socket = { set = [{ id = "later_seat", x = 0.0, y = 0.0, facing = "SE" }] }
"#;
    let source = format!("{unused}{model}");
    let compiled = compile_objects(toml::from_str(&source).unwrap())
        .expect("the model supplies its socket and final required action fields");
    let chair = compiled.object(compiled.find("test_chair_model").unwrap());
    assert_eq!(
        chair.interactions[0].visual.as_ref().unwrap().socket,
        Some(0)
    );
    let invalid = source.replace("id = \"later_seat\", x", "id = \"different_seat\", x");
    assert!(matches!(
        compile_objects(toml::from_str(&invalid).unwrap()),
        Err(terri_data::ContentError::UnknownVisualSocket { .. })
    ));
}

#[test]
fn unrelated_types_share_templates_without_sharing_categories() {
    let extra = r#"
[[category]]
id = "other"
label = "Other"
[[object_type]]
id = "hose"
label = "Hose"
category = "other"
[[object_type.action]]
id = "water"
template = "washing"
[[model]]
id = "hose_model"
object_type = "hose"
[model.properties]
name = { set = "Hose model" }
sprite = { set = "hose_art" }
rooms = { set = ["office", "garden"] }
"#;
    let resolved = resolve(&format!("{SHOWER}{extra}")).unwrap();
    let hose = &resolved.object[1];
    assert_eq!(hose.metadata.as_ref().unwrap().category_id, "other");
    assert_eq!(hose.metadata.as_ref().unwrap().rooms, ["garden", "office"]);
    assert_eq!(hose.interaction.len(), 1);
    assert_eq!(hose.interaction[0].duration_ticks, 9);
    assert_eq!(hose.interaction[0].tags, ["washing"]);
}

#[test]
fn malformed_layers_are_rejected_with_author_context() {
    for (from, to, reason) in [
        (
            "object_type = \"shower\"",
            "object_type = \"missing\"",
            "unknown object type",
        ),
        (
            "category = \"hygiene\"",
            "category = \"missing\"",
            "unknown category",
        ),
        (
            "template = \"washing\"",
            "template = \"missing\"",
            "unknown action template",
        ),
        (
            "price = { scale = 1.5 }",
            "price = { scale = 1.5, set = 30.0 }",
            "conflicting operations",
        ),
        (
            "price = { scale = 1.5 }",
            "price = { scale = inf }",
            "finite",
        ),
        (
            "price = { scale = 1.5 }",
            "price = { scale = -1.0 }",
            "non-negative",
        ),
        (
            "price = { scale = 1.5 }",
            "price = { set = 1.5 }",
            "integer",
        ),
        (
            "name = { set = \"Rain\" }",
            "",
            "missing required field 'name'",
        ),
        (
            "name = { set = \"Rain\" }",
            "name = { remove = true }",
            "required field",
        ),
        (
            "sound_action = { remove = true }",
            "visual = { remove = true }",
            "absent field",
        ),
        (
            "duration_ticks = { set = 1.0 }",
            "duration_ticks = { set = 0.0 }",
            "duration_ticks",
        ),
        ("slots = { set = 1.0 }", "slots = { set = 256.0 }", "slots"),
        (
            "rooms = { extend = [\"utility\"] }",
            "rooms = { extend = [\"bathroom\"] }",
            "unique",
        ),
        (
            "rooms = { extend = [\"utility\"] }",
            "rooms = { extend = [\"Office\"] }",
            "lowercase",
        ),
    ] {
        let source = SHOWER.replace(from, to);
        let error = resolve(&source).unwrap_err().to_string();
        assert!(error.contains(reason), "expected {reason:?}, got {error:?}");
    }
}

#[test]
fn unknown_operations_and_multiple_parent_fields_are_parse_errors() {
    for source in [
        SHOWER.replace("scale = 1.5", "multiply = 1.5"),
        SHOWER.replace(
            "category = \"hygiene\"",
            "category = \"hygiene\"\nextends = [\"other\"]",
        ),
        SHOWER.replace(
            "sprite = { set = \"offlineShower\" }",
            "spite = { set = \"offlineShower\" }",
        ),
    ] {
        assert!(toml::from_str::<ObjectsFile>(&source).is_err());
    }
}

#[test]
fn invalid_unused_definitions_cannot_hide_until_a_model_uses_them() {
    let source = format!("{SHOWER}\n[[object_type]]\nid = \"broken\"\nlabel = \"Broken\"\ncategory = \"hygiene\"\n[[object_type.action]]\nid = \"oops\"\ntemplate = \"missing\"\n");
    assert!(resolve(&source).is_err());
}

fn compile_objects(
    source: ObjectsFile,
) -> Result<terri_data::ContentPack, terri_data::ContentError> {
    compile_objects_with(source, false)
}

/// `compile_objects`, optionally with every usage kind and every chain
/// step's usage mark left out, for objects authored before bills
/// (issue 298), which carry no marks of their own.
fn compile_objects_with(
    source: ObjectsFile,
    without_usage: bool,
) -> Result<terri_data::ContentPack, terri_data::ContentError> {
    let mut tuning: terri_data::schema::TuningFile =
        toml::from_str(include_str!("../../../content/tuning.toml")).unwrap();
    let mut chains: terri_data::schema::ChainsFile =
        toml::from_str(include_str!("../../../content/chains.toml")).unwrap();
    if without_usage {
        tuning.bills.uses.clear();
        tuning.bills.daily.clear();
        // Objects this old predate the exercise bike and the pool, so no
        // action carries the tags illness puts housemates off (illness
        // slice 2), and compilation would refuse them as misspelled.
        for kind in &mut tuning.illness.kinds {
            kind.activity_multipliers.clear();
        }
        for step in chains.chain.iter_mut().flat_map(|chain| &mut chain.step) {
            step.bill_uses.clear();
        }
    }
    macro_rules! content {
        ($file:literal) => {
            toml::from_str(include_str!(concat!("../../../content/", $file, ".toml"))).unwrap()
        };
    }
    terri_data::compile(
        content!("needs"),
        source,
        content!("lot"),
        toml::from_str(include_str!("../../../assets/sprites/atlas.toml")).unwrap(),
        tuning,
        content!("personalities"),
        content!("household"),
        content!("social"),
        content!("traits"),
        content!("careers"),
        chains,
        content!("voice"),
        terri_data::pack()
            .voice_clips
            .iter()
            .map(|clip| clip.duration_ticks)
            .collect(),
        content!("skills"),
    )
}

#[test]
fn shipped_migration_scopes_retirement_balance_and_seating_changes() {
    let legacy: ObjectsFile =
        toml::from_str(include_str!("fixtures/pre-hierarchy-objects.toml")).unwrap();
    // The pre-hierarchy objects carry no usage marks (issue 298), so they
    // compile with no usage kinds defined, as a published pack does.
    let legacy = compile_objects_with(legacy, true).unwrap();
    let current = terri_data::pack();
    let published = terri_data::contextual_pre_books_pack();
    // The fingerprint covers the shipped social vocabulary too; it moved
    // when Fight joined Chat in content/social.toml (fights, issue 248).
    assert_eq!(
        terri_data::content_fingerprint(&legacy),
        0x2687_0b74_cf00_e249
    );
    assert_ne!(
        terri_data::content_fingerprint(current),
        terri_data::content_fingerprint(&legacy),
        "new sitting actions belong to V6, not the published positional shape"
    );
    // The yard furniture (issue 250) appends after every published model,
    // so the published models keep their positions and are compared below.
    let (retained, appended) = current.objects.split_at(legacy.objects.len());
    assert_eq!(
        appended.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
        [
            "pool",
            "pool_lounger",
            "patio_umbrella",
            "pool_rectangular",
            "pool_above_ground_3x4",
            "pool_in_ground_5x7",
        ]
    );
    for object in appended {
        assert!(published.find(&object.id).is_none(), "{} is new", object.id);
    }
    for actual in retained {
        let expected = published.object(
            published
                .find(&actual.id)
                .expect("published model retained"),
        );
        let mut actual = actual.clone();
        actual.name = expected.name.clone();
        actual.price = expected.price;
        actual.presentation = expected.presentation.clone();
        actual.metadata = None;
        // Bills (issue 298): usage marks and the room rule are new data the
        // shipped usage-mark tests in terri-data pin, not gameplay drift.
        actual.bill_daily = expected.bill_daily.clone();
        actual.indoor_only = expected.indoor_only;
        for action in &mut actual.interactions {
            action.bill_uses.clear();
        }
        actual.seats.clear();
        actual.shelf_access.clear();
        actual.shelf_capacity = expected.shelf_capacity;
        if actual.id == "stove" {
            assert_eq!(actual.cooking_front, Some((1, 0)));
        }
        actual.cooking_front = None;
        let roles: Vec<_> = actual
            .roles
            .iter()
            .map(|r| current.roles[*r as usize].as_str())
            .collect();
        for role in &expected.roles {
            assert!(roles.contains(&published.roles[*role as usize].as_str()));
        }
        assert!(roles
            .iter()
            .all(|role| published.roles.iter().any(|r| r == role)
                || matches!(*role, "dining_seat" | "turnable_seat")));
        actual.roles = expected.roles.clone();
        let changed_seating = matches!(
            actual.id.as_str(),
            "sofa"
                | "armchair"
                | "reading_chair"
                | "chair"
                | "desk_chair"
                | "long_sofa"
                | "bookshelf"
        );
        for prior in &expected.interactions {
            if actual.id == "dining_table" && prior.id == "sit_properly" {
                assert_eq!(
                    actual
                        .interactions
                        .iter()
                        .map(|action| action.id.as_str())
                        .collect::<Vec<_>>(),
                    ["sit_properly", "take_prepared_food"],
                    "published chair-backed sitting and prepared-food orders remain stable"
                );
                continue;
            }
            let action = actual
                .interactions
                .iter()
                .find(|a| a.id == prior.id)
                .expect("every legacy action keeps its stable ID");
            if !changed_seating {
                let mut comparable = action.clone();
                comparable.recipe = None;
                comparable.media = None;
                let mut intended = prior.clone();
                use terri_data::{
                    CompiledVisual, CompiledVisualAction, CompiledVisualAnchor,
                    CompiledVisualFacing,
                };
                match (actual.id.as_str(), prior.id.as_str()) {
                    ("sink", "wash_hands") | ("kitchen_sink", "wash_up") => {
                        intended.visual = Some(CompiledVisual {
                            action: CompiledVisualAction::Wash,
                            anchor: CompiledVisualAnchor::Object,
                            facing: CompiledVisualFacing::TowardAnchor,
                            socket: None,
                        });
                    }
                    ("bathtub", "soak") => {
                        intended.visual = Some(CompiledVisual {
                            action: CompiledVisualAction::Bathe,
                            anchor: CompiledVisualAnchor::ObjectSocket,
                            facing: CompiledVisualFacing::Socket,
                            socket: Some(0),
                        });
                    }
                    _ => (),
                }
                match actual.id.as_str() {
                    // Issue 315 retuned the three bathroom actions' rates so
                    // that a use lasts until its need is full.
                    "shower" => {
                        intended.duration_ticks = 40;
                        intended.advertises = vec![(1, -20.0), (2, 110.0)];
                    }
                    "toilet" => {
                        intended.duration_ticks = 20;
                        intended.advertises = vec![(3, 135.0)];
                    }
                    "bathtub" => {
                        intended.duration_ticks = 40;
                        intended.advertises = vec![(1, -5.5), (2, 95.0), (6, 55.0)];
                    }
                    "sink" => intended.advertises = vec![(2, 22.0)],
                    "moving_box" => {
                        intended
                            .advertises
                            .iter_mut()
                            .find(|(need, _)| *need == 5)
                            .unwrap()
                            .1 = 32.0;
                        intended.duration_ticks = 75;
                        intended.satisfaction = 3.0;
                    }
                    "desk" => {
                        intended.label = "Handle correspondence".into();
                        intended
                            .advertises
                            .push((terri_core::NeedId::Social as u8, 24.));
                        intended.advertises.sort_by_key(|(need, _)| *need);
                    }
                    _ => (),
                }
                assert_eq!(comparable, intended);
            }
        }
        if changed_seating {
            assert!(actual.interactions.iter().all(|a| a.id == "sit"
                || a.id == "read"
                || expected.interactions.iter().any(|p| p.id == a.id)));
            if actual.id == "long_sofa" {
                assert_eq!(
                    actual.interactions[actual.default_interaction as usize].id, "sit",
                    "a left click on the sofa sits"
                );
            }
            actual.interactions = expected.interactions.clone();
            actual.default_interaction = expected.default_interaction;
        }
        if !changed_seating {
            assert!(actual.interactions.iter().all(|a| expected
                .interactions
                .iter()
                .any(|p| p.id == a.id)
                || matches!(
                    (actual.id.as_str(), a.id.as_str()),
                    ("fridge", "cook_dinner")
                        | ("kitchen_sink", "clean_dishes")
                        | ("dining_table", "take_prepared_food")
                )));
            actual.interactions = expected.interactions.clone();
        }
        if actual.id == "bathtub" {
            assert_eq!(actual.action_sockets.len(), 1);
            let basin = &actual.action_sockets[0];
            assert_eq!(basin.id, "basin");
            assert_eq!((basin.x, basin.y), (0.0, 0.0));
            assert_eq!(basin.facing, terri_data::CompiledSocketFacing::PositiveY);
            actual.action_sockets = expected.action_sockets.clone();
        }
        assert_eq!(
            &actual, expected,
            "unreviewed gameplay drift on {}",
            expected.id
        );
    }
}

#[test]
fn every_shipped_model_has_classification_and_seat_actions_take_capacity_from_seats() {
    let pack = terri_data::pack();
    for object in &pack.objects {
        let metadata = object
            .metadata
            .as_ref()
            .expect("all shipped models are classified");
        assert!(
            !metadata.rooms.is_empty(),
            "{} has a store room association",
            object.id
        );
        assert!(metadata.rooms.windows(2).all(|pair| pair[0] < pair[1]));
    }
    for (id, type_id, type_label, seats) in [
        ("reading_chair", "armchair", "Armchair", 1),
        ("armchair", "armchair", "Armchair", 1),
        ("sofa", "ottoman", "Ottoman", 1),
        ("long_sofa", "sofa", "Sofa", 3),
        ("chair", "dining_chair", "Dining chair", 1),
        ("desk_chair", "office_chair", "Office chair", 1),
    ] {
        let object = pack.object(pack.find(id).unwrap());
        let metadata = object.metadata.as_ref().unwrap();
        assert_eq!(metadata.type_id, type_id);
        assert_eq!(metadata.type_label, type_label);
        assert_eq!(object.seats.len(), seats, "{id}");
        assert!(object.sleep_places.is_empty());
    }
    let mut seat_actions = 0;
    for object in &pack.objects {
        for action in &object.interactions {
            if let Some(capacity) = action.seat_use.capacity(object.seats.len()) {
                assert_eq!(action.slots, capacity, "{}.{}", object.id, action.id);
                seat_actions += 1;
            }
        }
    }
    assert!(
        seat_actions > 0,
        "the shipped pack has seat actions to check"
    );
}

/// The original yard models retain their types, footprints and actions.
/// Sit seats one person on the lounger's single seat.
#[test]
fn yard_furniture_declares_its_types_footprints_and_the_lounger_sit() {
    use terri_data::{Footprint, SeatUse};

    let pack = terri_data::pack();
    for (id, type_label, width, depth, actions) in [
        ("pool", "Pool", 2, 2, &["hop_in"][..]),
        ("pool_lounger", "Pool lounger", 1, 2, &["sit"][..]),
        ("patio_umbrella", "Patio umbrella", 1, 1, &[][..]),
    ] {
        let object = pack.object(pack.find(id).expect("shipped yard model"));
        let metadata = object.metadata.as_ref().unwrap();
        assert_eq!(metadata.category_id, "outdoor", "{id}");
        assert_eq!(metadata.type_label, type_label, "{id}");
        assert_eq!(metadata.rooms, ["yard"], "{id}");
        assert_eq!(object.footprint, Footprint { width, depth }, "{id}");
        assert_eq!(
            object
                .interactions
                .iter()
                .map(|action| action.id.as_str())
                .collect::<Vec<_>>(),
            actions,
            "{id}"
        );
    }
    let lounger = pack.object(pack.find("pool_lounger").unwrap());
    let sit = &lounger.interactions[0];
    assert_eq!(sit.label, "Sit");
    assert_eq!(sit.seat_use, SeatUse::One);
    assert_eq!(sit.slots, 1);
    assert_eq!(sit.duration_ticks, 40);
    assert_eq!(lounger.seats.len(), 1);
}

#[test]
fn the_yard_catalogue_offers_both_new_pools_and_retains_the_legacy_models() {
    use terri_data::{Facing, Footprint};

    let pack = terri_data::pack();
    let square_id = pack.find("pool").expect("saved square pool model");
    let rectangle_id = pack
        .find("pool_rectangular")
        .expect("saved rectangle pool model");
    let lodge_id = pack
        .find("pool_above_ground_3x4")
        .expect("larger above-ground pool model");
    let in_ground_id = pack
        .find("pool_in_ground_5x7")
        .expect("in-ground pool model");
    let square = pack.object(square_id);
    let rectangle = pack.object(rectangle_id);
    let lodge = pack.object(lodge_id);
    let in_ground = pack.object(in_ground_id);
    assert_eq!(square.price, Some(1200));
    assert_eq!(rectangle.price, square.price);
    assert_eq!(lodge.price, Some(1500));
    assert_eq!(in_ground.price, Some(2400));
    for model in [square, rectangle, lodge, in_ground] {
        assert_eq!(model.bill_daily, square.bill_daily);
        assert_eq!(model.interactions, square.interactions);
        assert_eq!(model.display_name(), "Pool");
        assert_eq!(model.base_facing, Facing::SouthEast);
    }
    let offered: Vec<_> = pack
        .catalogue()
        .filter(|(_, model, _)| model.display_name() == "Pool")
        .map(|(id, _, _)| id)
        .collect();
    assert_eq!(offered, [lodge_id, in_ground_id]);
    for (model, sizes) in [
        (square, [(2, 2), (2, 2), (2, 2), (2, 2)]),
        (rectangle, [(3, 2), (2, 3), (3, 2), (2, 3)]),
        (lodge, [(4, 3), (3, 4), (4, 3), (3, 4)]),
        (in_ground, [(7, 5), (5, 7), (7, 5), (5, 7)]),
    ] {
        for (facing, (width, depth)) in Facing::ALL.into_iter().zip(sizes) {
            assert!(model.supports(facing), "{} {facing:?}", model.id);
            assert_eq!(model.footprint_at(facing), Footprint { width, depth });
        }
    }
}

/// The lounger's one seat and its two approach tiles in every facing,
/// from an origin of (10, 20) so a transposed origin cannot pass. The
/// lounger is authored facing south-west with its backrest on the first
/// tile; the seat is the center of the second tile, facing a long side.
/// Both long sides provide approaches. Approaches are offsets from the origin
/// tile, and a seat facing names the lot direction as the content does:
/// SE is +x, NW is -x, SW is +y and NE is -y.
#[test]
fn pool_lounger_seat_and_approaches_turn_with_the_lounger() {
    use terri_data::{CompiledPlacementSocket, CompiledSocketFacing as Seat, Facing};

    let pack = terri_data::pack();
    let lounger = pack.object(pack.find("pool_lounger").unwrap());
    assert_eq!(lounger.base_facing, Facing::SouthWest);
    for (facing, (x, y), seat_facing, mut approaches) in [
        (
            Facing::SouthWest,
            (0.0, 1.0),
            Seat::PositiveX,
            vec![(1, 0), (1, 1), (-1, 0), (-1, 1)],
        ),
        (
            Facing::SouthEast,
            (1.0, 0.0),
            Seat::NegativeY,
            vec![(0, -1), (1, -1), (0, 1), (1, 1)],
        ),
        (
            Facing::NorthWest,
            (0.0, 0.0),
            Seat::PositiveY,
            vec![(0, 1), (1, 1), (0, -1), (1, -1)],
        ),
        (
            Facing::NorthEast,
            (0.0, 0.0),
            Seat::NegativeX,
            vec![(-1, 0), (-1, 1), (1, 0), (1, 1)],
        ),
    ] {
        assert_eq!(
            lounger.seat_at(0, 10.0, 20.0, facing),
            Some(CompiledPlacementSocket {
                x: 10.0 + x,
                y: 20.0 + y,
                facing: seat_facing,
            }),
            "{facing:?}"
        );
        let mut actual = lounger.seat_approaches_at(0, facing).unwrap();
        actual.sort_unstable();
        approaches.sort_unstable();
        assert_eq!(actual, approaches, "{facing:?}");
    }
}

#[test]
fn model_metadata_and_seats_survive_pack_serialization() {
    let pack = terri_data::pack();
    let bytes = postcard::to_allocvec(pack).unwrap();
    let decoded: terri_data::ContentPack = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(&decoded, pack);
    let mut changed = decoded;
    changed.objects[0].metadata.as_mut().unwrap().type_label = "Edited label".into();
    let seat = changed.find("long_sofa").unwrap();
    changed.objects[seat.0 as usize].seats[0].x += 0.1;
    assert_eq!(
        terri_data::content_fingerprint(&changed),
        terri_data::content_fingerprint(pack),
        "V1 remains frozen; current seat geometry is checked by V6 claim validation"
    );
}

#[test]
fn hierarchy_results_still_pass_existing_action_validation() {
    let source = include_str!("../../../content/objects.toml");
    let extra = SHOWER
        .replace("id = \"hygiene\"", "id = \"test_hygiene\"")
        .replace("category = \"hygiene\"", "category = \"test_hygiene\"")
        .replace("id = \"shower\"", "id = \"test_shower\"")
        .replace("object_type = \"shower\"", "object_type = \"test_shower\"")
        .replace(
            "duration_ticks = { set = 9.0 }",
            "duration_ticks = { set = 96.0 }",
        )
        .replace(
            "duration_ticks = { set = 1.0 }",
            "duration_ticks = { set = 22.0 }",
        );
    let source = format!("{source}\n{extra}");
    let compiled = compile_objects(toml::from_str(&source).unwrap()).unwrap();
    let object = compiled.object(compiled.find("rain").unwrap());
    assert_eq!(object.interactions[0].duration_ticks, 24);
    assert_eq!(object.interactions[0].advertises, [(1, -6.0), (2, 22.0)]);
    let invalid = source.replace("hygiene = 11.0", "unknown_need = 11.0");
    assert!(matches!(
        compile_objects(toml::from_str(&invalid).unwrap()),
        Err(terri_data::ContentError::UnknownNeed { .. })
    ));
}

#[test]
fn malformed_physical_seats_fail_content_compilation() {
    let baseline = include_str!("../../../content/objects.toml");
    for (from, to) in [
        ("id = \"seat_2\"", "id = \"seat_1\""),
        ("x = 0.25", "x = -0.35"),
        ("x = 0.25", "x = inf"),
        ("x = 0.25", "x = 30.0"),
        ("approaches = [[1, 1]]", "approaches = [[0, 0]]"),
        ("approaches = [[1, 1]]", "approaches = []"),
        (
            "facing = \"SW\", approaches",
            "facing = \"west\", approaches",
        ),
    ] {
        assert!(baseline.contains(from));
        let source = baseline.replace(from, to);
        assert!(
            compile_objects(toml::from_str(&source).unwrap()).is_err(),
            "accepted {from} -> {to}"
        );
    }
}

#[test]
fn hierarchy_sources_accept_models_without_legacy_objects() {
    let source = r#"
[[category]]
id = "hygiene"
label = "Hygiene"
[[object_type]]
id = "shower"
label = "Shower"
category = "hygiene"
[[model]]
id = "rain"
object_type = "shower"
[model.properties]
name = { set = "Rain" }
sprite = { set = "shower_art" }
"#;
    let parsed = toml::from_str::<ObjectsFile>(source);
    assert!(
        parsed.is_ok(),
        "a hierarchy is a complete content source: {parsed:?}"
    );
}
#[test]
fn shelf_access_is_inherited_validated_and_rotates_from_base_facing() {
    let source = include_str!("../../../content/objects.toml");
    let resolved = resolve(source).unwrap();
    let shelf = resolved
        .object
        .iter()
        .find(|o| o.id == "bookshelf")
        .unwrap();
    assert_eq!(shelf.shelf_access, vec![(1, 0)]);
    for offsets in [vec![], vec![(0, 0)], vec![(1, 1)], vec![(1, 0), (1, 0)]] {
        let mut authored: ObjectsFile = toml::from_str(source).unwrap();
        authored = terri_data::hierarchy::resolve(authored).unwrap();
        authored
            .object
            .iter_mut()
            .find(|o| o.id == "bookshelf")
            .unwrap()
            .shelf_access = offsets;
        assert!(compile_objects(authored).is_err());
    }
    let pack = terri_data::pack();
    let shelf = pack.object(pack.find("bookshelf").unwrap());
    for (facing, expected) in [
        (terri_core::Facing::SouthEast, (1, 0)),
        (terri_core::Facing::SouthWest, (0, 1)),
        (terri_core::Facing::NorthWest, (-1, 0)),
        (terri_core::Facing::NorthEast, (0, -1)),
    ] {
        assert_eq!(shelf.shelf_approaches_at(facing), vec![expected]);
    }
    let mut authored: ObjectsFile = toml::from_str(source).unwrap();
    authored
        .model
        .iter_mut()
        .find(|m| m.id == "bookshelf")
        .unwrap()
        .properties
        .shelf_access
        .extend = Some(vec![(0, 1)]);
    let resolved = terri_data::hierarchy::resolve(authored).unwrap();
    assert_eq!(
        resolved
            .object
            .iter()
            .find(|o| o.id == "bookshelf")
            .unwrap()
            .shelf_access,
        vec![(1, 0), (0, 1)]
    );
}

#[test]
fn canonical_type_is_the_only_hierarchical_presentation_authority() {
    let authored = SHOWER.replace(
        "sprite = { set = \"offlineShower\" }",
        "sprite = { set = \"offlineShower\" }\ndescription = { set = \"A plain corner unit.\" }",
    );
    let resolved = resolve(&authored).unwrap();
    let presentation = resolved.object[0].presentation.as_ref().unwrap();
    assert_eq!(presentation.object_type, "Shower");
    assert_eq!(presentation.description, "A plain corner unit.");
    let conflicting = authored.replace("description = { set = \"A plain corner unit.\" }", "presentation = { set = { object_type = \"Wrong\", description = \"A plain corner unit.\" } }");
    assert!(toml::from_str::<ObjectsFile>(&conflicting).is_err());
}

#[test]
fn seat_comfort_inherits_category_type_and_model_operations() {
    let source = SHOWER
        .replace(
            "price = { set = 40.0 }",
            "price = { set = 40.0 }\nseat_comfort_per_tick = { set = 0.2 }",
        )
        .replace(
            "price = { scale = 2.0 }",
            "price = { scale = 2.0 }\nseat_comfort_per_tick = { scale = 2.0 }",
        )
        .replace(
            "price = { scale = 1.5 }",
            "price = { scale = 1.5 }\nseat_comfort_per_tick = { scale = 1.5 }",
        );
    assert!((resolve(&source).unwrap().object[0].seat_comfort_per_tick - 0.6).abs() < 0.00001);
    let removed = source.replace(
        "seat_comfort_per_tick = { scale = 1.5 }",
        "seat_comfort_per_tick = { remove = true }",
    );
    assert_eq!(
        resolve(&removed).unwrap().object[0].seat_comfort_per_tick,
        0.
    );
}

#[test]
fn every_resolved_sitting_or_reclining_action_has_no_passive_fun() {
    let pack = terri_data::pack();
    for object in &pack.objects {
        for action in &object.interactions {
            if !action.book_reading
                && matches!(
                    action.activity,
                    Some(
                        terri_data::CompiledActivity::Sitting
                            | terri_data::CompiledActivity::Lounging
                    )
                )
            {
                assert!(
                    !action.advertises.iter().any(|(need, delta)| *need as usize
                        == terri_core::NeedId::Fun.index()
                        && *delta > 0.),
                    "{} {}",
                    object.id,
                    action.id
                );
            }
        }
    }
}

fn bench(seat_use: &str, slots: &str) -> terri_data::schema::ObjectsFile {
    toml::from_str(&format!(
        r#"
[[category]]
id = "other"
label = "Other"
[[object_type]]
id = "bench"
label = "Bench"
category = "other"
[object_type.properties]
seat = {{ set = [{{ id = "left", x = 0.0, y = 0.0, facing = "SE", approaches = [[0, 1]] }}, {{ id = "right", x = 1.0, y = 0.0, facing = "SE", approaches = [[1, 1]] }}] }}
[[object_type.action]]
id = "sit"
[object_type.action.properties]
seat_use = {{ set = "{seat_use}" }}
duration_ticks = {{ set = 40.0 }}
advertises = {{ set = {{ comfort = 20.0 }} }}
{slots}
[[model]]
id = "bench"
object_type = "bench"
[model.properties]
name = {{ set = "Bench" }}
sprite = {{ set = "bench" }}
"#
    ))
    .expect("bench fixture parses")
}

#[test]
fn seat_actions_take_capacity_from_seats_and_refuse_an_authored_count() {
    for (seat_use, capacity) in [("one", 2), ("all", 1)] {
        let resolved = terri_data::hierarchy::resolve(bench(seat_use, "")).unwrap();
        assert_eq!(resolved.object[0].seat.len(), 2);
        assert_eq!(
            resolved.object[0].interaction[0].slots, capacity,
            "{seat_use}"
        );
        let refused = terri_data::hierarchy::resolve(bench(seat_use, "slots = { set = 2.0 }"));
        assert!(
            matches!(&refused, Err(terri_data::ContentError::InvalidHierarchy { reason, .. }) if reason.contains("seats")),
            "{seat_use}: {refused:?}"
        );
    }
}

#[test]
fn a_seat_action_may_remove_a_count_inherited_from_its_template() {
    let source = r#"
[[action_template]]
id = "perch"
[action_template.properties]
duration_ticks = { set = 40.0 }
slots = { set = 1.0 }
advertises = { set = { comfort = 20.0 } }
[[category]]
id = "other"
label = "Other"
[[object_type]]
id = "bench"
label = "Bench"
category = "other"
[object_type.properties]
seat = { set = [{ id = "left", x = 0.0, y = 0.0, facing = "SE", approaches = [[0, 1]] }, { id = "right", x = 1.0, y = 0.0, facing = "SE", approaches = [[1, 1]] }] }
[[object_type.action]]
id = "sit"
template = "perch"
[object_type.action.properties]
seat_use = { set = "one" }
SLOTS
[[model]]
id = "bench"
object_type = "bench"
[model.properties]
name = { set = "Bench" }
sprite = { set = "bench" }
"#;
    let resolve = |slots: &str| {
        terri_data::hierarchy::resolve(toml::from_str(&source.replace("SLOTS", slots)).unwrap())
    };
    assert!(
        resolve("").is_err(),
        "an inherited count on a seat action is refused"
    );
    let resolved = resolve("slots = { remove = true }").unwrap();
    assert_eq!(resolved.object[0].interaction[0].slots, 2);
}

#[test]
fn a_type_names_the_action_a_left_click_starts() {
    let pack = terri_data::pack();
    let sofa = pack.object(pack.find("long_sofa").unwrap());
    let sit = sofa
        .interactions
        .iter()
        .position(|action| action.id == "sit")
        .unwrap();
    assert_ne!(
        sit, 0,
        "the sofa's first action is not Sit, so the default is doing work"
    );
    assert_eq!(sofa.default_interaction as usize, sit);
    let tv = pack.object(pack.find("television").unwrap());
    assert_eq!(
        tv.default_interaction, 0,
        "an unnamed default is the first action"
    );

    let source = |default: &str| {
        toml::from_str::<terri_data::schema::ObjectsFile>(&format!(
            r#"
[[category]]
id = "other"
label = "Other"
[[object_type]]
id = "box"
label = "Box"
category = "other"
[object_type.properties]
default_action = {{ set = "{default}" }}
[[object_type.action]]
id = "kick"
[object_type.action.properties]
duration_ticks = {{ set = 40.0 }}
slots = {{ set = 1.0 }}
advertises = {{ set = {{ fun = 1.0 }} }}
[[object_type.action]]
id = "open"
[object_type.action.properties]
duration_ticks = {{ set = 40.0 }}
slots = {{ set = 1.0 }}
advertises = {{ set = {{ fun = 2.0 }} }}
[[model]]
id = "box"
object_type = "box"
[model.properties]
name = {{ set = "Box" }}
sprite = {{ set = "box" }}
"#
        ))
        .unwrap()
    };
    let resolved = terri_data::hierarchy::resolve(source("open")).unwrap();
    assert_eq!(resolved.object[0].default_action.as_deref(), Some("open"));
}

#[test]
fn bookcase_reading_refuses_an_authored_count() {
    let source = |slots: &str| {
        toml::from_str::<terri_data::schema::ObjectsFile>(&format!(
            r#"
[[category]]
id = "other"
label = "Other"
[[object_type]]
id = "shelf"
label = "Shelf"
category = "other"
[[object_type.action]]
id = "read"
[object_type.action.properties]
book_reading = {{ set = true }}
duration_ticks = {{ set = 40.0 }}
advertises = {{ set = {{ fun = 1.0 }} }}
{slots}
[[model]]
id = "shelf"
object_type = "shelf"
[model.properties]
name = {{ set = "Shelf" }}
sprite = {{ set = "shelf" }}
"#
        ))
        .unwrap()
    };
    let resolved = terri_data::hierarchy::resolve(source("")).unwrap();
    assert_eq!(resolved.object[0].interaction[0].slots, 1);
    let refused = terri_data::hierarchy::resolve(source("slots = { set = 1.0 }"));
    assert!(
        matches!(&refused, Err(terri_data::ContentError::InvalidHierarchy { reason, .. }) if reason.contains("copies")),
        "{refused:?}"
    );
}

/// Bills (issue 298, [WB-usage]): `bill_uses` resolves through the
/// template, type and model layers like every other action collection, so
/// a model can extend or replace what its type inherited.
#[test]
fn resolves_bill_uses_through_template_type_and_model_layers() {
    let source = r#"
[[action_template]]
id = "washing"
[action_template.properties]
duration_ticks = { set = 9.0 }
slots = { set = 1.0 }
advertises = { set = { hygiene = 11.0 } }
bill_uses = { set = ["water"] }
[[category]]
id = "hygiene"
label = "Hygiene"
[[object_type]]
id = "shower"
label = "Shower"
category = "hygiene"
[[object_type.action]]
id = "wash"
template = "washing"
[object_type.action.properties]
bill_uses = { extend = ["heat"] }
[[model]]
id = "plain"
object_type = "shower"
[model.properties]
name = { set = "Plain" }
sprite = { set = "offlineShower" }
[[model]]
id = "cold"
object_type = "shower"
[model.properties]
name = { set = "Cold" }
sprite = { set = "offlineShower" }
[[model.action]]
id = "wash"
[model.action.properties]
bill_uses = { replace = ["water"] }
[[model]]
id = "dry"
object_type = "shower"
[model.properties]
name = { set = "Dry" }
sprite = { set = "offlineShower" }
[[model.action]]
id = "wash"
[model.action.properties]
bill_uses = { set = [] }
"#;
    let resolved = resolve(source).unwrap();
    let uses = |model: &str| {
        resolved
            .object
            .iter()
            .find(|object| object.id == model)
            .unwrap()
            .interaction[0]
            .bill_uses
            .clone()
    };
    assert_eq!(uses("plain"), ["water", "heat"]);
    assert_eq!(uses("cold"), ["water"]);
    assert!(uses("dry").is_empty());
    let refused = resolve(&source.replace(
        "bill_uses = { extend = [\"heat\"] }",
        "bill_uses = { remove = true }",
    ));
    assert!(
        matches!(&refused, Err(terri_data::ContentError::InvalidHierarchy { reason, .. }) if reason.contains("collections")),
        "{refused:?}"
    );
}

/// Bills (issue 298, [WB-usage] and [WB-beds]): `bill_daily` and
/// `indoor_only` resolve through the category, type and model layers, and
/// a model that says nothing inherits both.
#[test]
fn resolves_bill_daily_and_indoor_only_through_category_type_and_model_layers() {
    let source = r#"
[[category]]
id = "sleeping"
label = "Sleeping"
[category.properties]
indoor_only = { set = true }
bill_daily = { set = ["warmer"] }
[[object_type]]
id = "bed"
label = "Bed"
category = "sleeping"
[object_type.properties]
bill_daily = { extend = ["lamp"] }
[[model]]
id = "plain"
object_type = "bed"
[model.properties]
name = { set = "Plain" }
sprite = { set = "offlineBed" }
[[model]]
id = "camp"
object_type = "bed"
[model.properties]
name = { set = "Camp" }
sprite = { set = "offlineBed" }
indoor_only = { set = false }
bill_daily = { replace = [] }
[[category]]
id = "outdoor"
label = "Outdoor"
[[object_type]]
id = "bench"
label = "Bench"
category = "outdoor"
[[model]]
id = "bench"
object_type = "bench"
[model.properties]
name = { set = "Bench" }
sprite = { set = "offlineBench" }
"#;
    let resolved = resolve(source).unwrap();
    let object = |id: &str| resolved.object.iter().find(|o| o.id == id).unwrap();
    assert!(object("plain").indoor_only);
    assert_eq!(object("plain").bill_daily, ["warmer", "lamp"]);
    assert!(!object("camp").indoor_only);
    assert!(object("camp").bill_daily.is_empty());
    assert!(!object("bench").indoor_only, "absent means false");
    assert!(object("bench").bill_daily.is_empty());
}

/// Bills (issue 298, [WB-tuning]): no usage mark or room rule enters the
/// content fingerprint, so neither the fingerprint nor the saved action
/// manifest moves with them. The shipped pack carries marks, so clearing
/// them is a real change the fingerprint could see.
#[test]
fn bill_marks_do_not_move_the_content_fingerprint() {
    let pack = terri_data::pack();
    let mut cleared = pack.clone();
    let mut marks = 0;
    for object in &mut cleared.objects {
        marks += object.bill_daily.len() + usize::from(object.indoor_only);
        object.bill_daily.clear();
        object.indoor_only = false;
        for action in &mut object.interactions {
            marks += action.bill_uses.len();
            action.bill_uses.clear();
        }
    }
    for chain in &mut cleared.chains {
        for step in &mut chain.steps {
            marks += step.bill_uses.len();
            step.bill_uses.clear();
        }
    }
    assert!(marks > 0, "the shipped pack must carry marks to clear");
    assert_ne!(&cleared, pack);
    assert_eq!(
        terri_data::content_fingerprint(&cleared),
        terri_data::content_fingerprint(pack)
    );
}
