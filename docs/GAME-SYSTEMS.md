# Game systems: inventory, build status, and proposals

Originally written 2026-09-21. Status reconciled on 2026-09-30 against main at `5ac34ca`, current content and commands, and merged PRs through #141. This document lists requested, planned and proposed systems. Completed slices are distinguished from unfinished full systems. Accepted proposals carry build status; undecided proposals remain proposals.

[FEATURES.md](FEATURES.md) still owns milestone scope and shipped evidence. This document owns the system-by-system view: what each system is, how complete it is, and what it needs before work can start.

**Next build: communal activities and activity-specific seating [S-communal-activities], [S-activity-seating].** The owner requested them on 2026-10-01, including missing sitting poses. Edit Sims [B-edit-sims] and the first skills slice [S-skills] shipped on 2026-10-05. The remaining order is a recommendation.

## How to read the status

Status follows implemented code and content, with merge evidence in FEATURES.md. The former percentage estimates have been removed: they were subjective and did not track shipped slices consistently. Each row now names what is built. A partial system can contain several completed slices without being complete as a whole.

| Label | Meaning |
|---|---|
| Not started | No code and no content. At most a paragraph in a plan. |
| Foundation only | A data type, a number on screen, or an engine hook exists, and the player cannot do anything with it yet. |
| Partial | The player can use a first slice. Most of the described system is missing. |
| Substantial | The system works in normal play. What remains is content volume or named extensions. |
| Complete | Nothing further is planned. |

Entry IDs use a word slug, such as `[S-pets]`, so that parallel branches cannot collide on a shared counter. `S` marks a requested or planned system, `P` marks a system this document proposes, and `F` marks a shared foundation that several systems need.

## Status at a glance

### Systems the owner asked for on 2026-09-21

| ID | System | Status | Shipped scope |
|---|---|---|---|
| [S-skills] | Skills | Partial | Cooking, Fitness and Reading, learned by doing, read by the fumble roll and listed in Sim details; shipped 2026-10-05 |
| [S-pets] | Pets as full characters | Not started | None |
| [S-household-events] | Random household events and messes | Partial | Meals, attributed dishes and cleanup |
| [S-money] | Money: deep earning and spending | Partial | Wages, purchases, sale proceeds and monthly household bills |
| [S-catalogue] | Furniture and visual asset volume | Partial | Authored object models, reviewed replacements and recolour controls |
| [S-household-size] | More people in the house | Partial | Six-member capacity, creation and removal by death |
| [S-build] | Build mode: buying, walls, rooms, and a bigger house | Partial | Placement, buying/selling, walls, rooms, floors and windows |

### Systems the owner added in a second round on 2026-09-21

| ID | System | Status | Shipped scope |
|---|---|---|---|
| [S-sensitivities] | Sensory and social sensitivities | Not started | None |
| [S-acclimation] | Overdoing it, novelty, and acclimation | Partial | Action habituation; part one, overdoing and feeling sick, shipped on 2026-10-06 |
| [S-deep-traits] | Behaviour traits with hidden sub-traits | Foundation only | Existing trait kinds and personality multipliers |
| [S-sim-details] | An expandable details panel for each Sim | Partial | Collapsed personality factors, sleep rhythm and activity repetition in Overview; existing Traits and People panels |
| [S-advanced-controls] | An advanced controls toggle | Not started | None |
| [S-bed-assignment] | Assigning a Sim to a bed | In progress | Local runtime, saves, controls and place-specific routing; occupied visuals remain |

The owner also accepted and expanded four proposals in that round: [P-nuisance], [P-mood-feedback], [P-health], and [P-upkeep]. The table under "Proposed additional systems" records each decision.

### Systems already planned in the docs and not fully built

| ID | System | Status | Shipped scope |
|---|---|---|---|
| [S-traits] | Traits | Substantial | 15 traits, panel, wording and creation choices |
| [S-moods] | Moods and moodlets | Substantial | Derived moodlets, grief, waiting and satisfaction feedback |
| [S-chains] | Multi-step activities | Partial | Cooking dinner and resumable chain engine |
| [S-relationship-dynamics] | Relationship causes and consequences | Partial | Directional feelings, chat and living-person decay |
| [S-family] | Family relationships and kinship | Partial | Saved ties, People labels, stronger positive family effects and reduced negative effects; ties survive death |
| [S-careers] | Jobs and careers, with player-directed career paths | Partial | Eight career paths with weekly reviews, held day, early, late and night shifts, and wages |
| [S-create-a-sim] | Create-a-sim and appearance | Partial | New housemate: name, personality, traits and family tie |
| [S-life-stages] | Life stages and aging | Not started | None |
| [S-birth-genetics] | Pregnancy, birth, and genetics | Not started | None |
| [S-death] | Death and its consequences | Partial | Deprivation, warning, setting, removal, records and grief |
| [S-outside] | A playable outside | Partial | Yard, street commute and daylight |
| [S-emergencies] | Fires, emergencies, and disasters | Not started | None |
| [S-town] | Town, neighbours, and other households | Not started | None |
| [S-ghosts] | Ghosts shared between players | Not started | None |
| [S-calendar] | Calendar and weekly schedules | Partial | Weekdays, weekends, working days, seasons and seven-day billing months |
| [S-action-animation] | Action animation coverage | Partial | Walking, conversation, eating, sitting, reading, fish, cycling and bunk sleep |
| [S-object-facing] | Object facing and layered depth | Partial | Supported rotation complete; depth layers partial |
| [S-audio] | Sound, ambience, music, and voices | Partial | Audio foundation and activity cues; broader sound content remains |

### Later owner requests, through 2026-10-01

| Feature | Status | Boundary |
|---|---|---|
| [B-edit-sims] | Shipped 2026-10-05 | Existing names, personalities, traits and family ties |
| [S-communal-activities] | Planned; next build | Liked Sims prefer compatible shared activities; existing shared meals and relationship rewards are foundations |
| [S-activity-seating] | Partial; next build, with [S-communal-activities] | Armchair sitting and seated reading exist; seat preferences and remaining sitting poses are planned |
| [B-gender] | Not started | Gender and saved appearance choices; new bodies and clothing need art |
| [B-object-affinities] | Partial; first slice shipped 2026-10-06 | Each Sim's likes and dislikes for plants, the aquarium, the television and the radio, room mood and being bothered by another's use; colour, editing, the general nuisance field and pets remain |
| [B-colour-preferences] | Not started | Colour-family preferences, distinct from shipped recolour controls |

FEATURES.md records their requested behaviour and unresolved design choices.

### Systems that are built and carry the rest

These work in normal play today. They appear here because every new system must plug into them.

| System | Status | What exists |
|---|---|---|
| Needs | Substantial | Seven needs: hunger, energy, hygiene, bladder, social, fun, comfort. Each decays at its own rate. Personality, being at work, and being asleep each scale the decay. A toilet, shower or bath used until it finishes fills its need to 100. [Needs and their interactions](NEEDS-INTERACTIONS.md) explains every reward, cost, condition and justification. |
| Autonomy | Substantial | Each person scores every available action by how urgent the need is, how much the action helps, and how long it takes. The choice is weighted-random from a seeded generator, so the same save replays identically. |
| Habituation | Substantial | Repeating the same action on the same object lowers its appeal, which recovers with time. This makes people rotate between objects; it does not reduce ordinary need delivery. |
| Sleep rhythm | Substantial | A daily sleep-drive curve, a personal offset per personality, and an exhaustion ramp that guarantees a tired person eventually sleeps. |
| Player orders | Substantial | Unlimited stored orders per person, front or back placement, incoming conversations and current/queued action cards. Each order completes or has an explicit cancellation or failure reason. The display reads only the visible prefix. |
| Time | Substantial | Pause and three speeds. One tick is one game minute and a day is 1,440 ticks. The HUD shows a day number and a time. |
| Save and load | Substantial | Save format version 5, with older versions still loadable. One browser save slot, daily autosave and New game; family, mortality, waiting, instinct and bounded life satisfaction persist. |
| Pathfinding | Substantial | Shortest-path walking on one floor, through rooms and the yard to the street. Walls sit on tile edges. Current lot edges, ground and object approaches determine reachability. |
| HUD | Substantial | Roster, needs, mood, relationships, career, action cards, audio, saves, help and compact controls. Speed sits below Time and Funds; Build and Exit build sit at the sidebar's bottom. |
| Tuning file | Complete | Every system-wide tunable number lives in `content/tuning.toml`. Numbers that belong to one piece of content, such as a job's pay or an object's benefit, live in that content file. The build rejects invalid values in both. New systems follow the same split. |
| Content compiler | Substantial | The build refuses content with a broken reference, an unreachable interaction point, or inconsistent tuning. |

## Shared foundations to build first

Several requested systems need the same missing pieces. Building each piece once, before the systems that use it, avoids building it three times in three shapes.

### [F-entity-lifecycle] Adding and removing characters while the game runs

**Status: Partial.** A character can be added while the game runs: the New housemate form moves a named person in with a chosen personality and traits ([CS-slice-housemate]), and a debug stress-test tool can add bare characters with no name, personality, traits, or job.

Death now removes a character without freeing its entity index. The index is retired, and a saved death record preserves the person's identity. Removal releases the person's reservation, conversations, incoming queued orders and selection. Cleanup also releases an action if its owner loses Needs or its target loses SmartObject. Moving out, visitors and babies still need their own lifecycle rules.

### [F-creature] A character model that is not only human

**Status: Not started.** Today a character has exactly seven human needs, a human body, and human actions. Pets need their own need list, their own actions, their own body and animation set, and their own rules for which objects they can use.

The work is to separate "a thing that has needs, makes choices, walks, and has relationships" from "a human". Humans and each pet species then become content definitions on top of that shared base.

### [F-event-scheduler] A deterministic event scheduler

**Status: Not started.** No scheduled world event happens by chance. The seeded random generator is used for five things today: action choice, action length, where an idle person wanders, which voice clips a conversation plays, and the cooking fumble roll. There is no table of possible events, no per-event chance, and no cooldown.

Pet accidents, breakages, visitors, bills, and emergencies all need one scheduler. It must draw from the seeded random generator, save its cooldowns, and enter the world hash, because determinism is a hard rule in this project. The clock already exposes an hourly boundary that nothing uses, and that boundary is the natural place to roll for events.

### [F-object-state] Objects and tiles that carry state

**Status: Partial.** Meals and snacks leave attributed dish piles on counters and tables. Prepared portions, cleanup claims and room visits are saved and hashed. Usage-driven floor and surface grime and bin waste have scoped chores and weekly assignments. General wear and breakage remain unbuilt. See [MC-dishes].

Owned books have persistent copy identities and exactly one location: household
inventory, a shelf slot, a borrower or the lot. Borrowed copies reserve their
home slot until return. Physical seating claims are shared across sitting,
reading, dining and media, separately from sleeping-place ownership. Saved
journeys retain pickup, reading and return obligations; death leaves a
recoverable copy rather than deleting it.

Messes on the floor, a litter box that fills, a food bowl that empties, a sink that breaks, and a bin that overflows all need mutable state on objects or tiles. That state must be saved and hashed like everything else.

### [F-task-willingness] A willingness gate for unpleasant tasks

**Status: Partial.** Dish cleanup balances a saved cleanliness personality value against current needs. Autonomous chores yield to critical energy, hunger or bladder; explicit player orders retain priority. A shared mood-based refusal rule for all unpleasant tasks remains unbuilt. See [MC-willingness].

The proposal is one general rule. A task can declare a minimum mood and a maximum tiredness, and a person below the bar refuses the task, both on their own and when ordered. The same rule then serves cleaning, repairs, chores, homework, and exercise. Mood already changes life satisfaction under [MW-satisfaction]; task refusal remains unbuilt.

A task can also name the kind of unpleasantness it involves. A Sim who is sensitive to smells is less willing to clean up a dog mess than one who is not; [S-sensitivities] supplies that value.

### [F-notifications] A notification feed

**Status: Foundation only.** The HUD has four one-line status messages, for saves, orders, keyboard targeting, and build mode. Each is visible text that a screen reader also announces, and each shows only its latest message. There is no feed or history that tells the player "the dog made a mess in the kitchen" or "the rent is due".

Every event-driven system needs this feed, with a way to jump the camera to the place concerned.

The activity log, opened by the Log button, records events a feed can reuse: finished actions, chats and fights, annoyances, chores, skill levels, weekly reviews, career changes and deaths, each as a numeric record with the people involved. It keeps them only for the current session and shows them as a filtered list, not as notifications; the feed itself, with channels, muting and camera jumps, remains unbuilt. See [the activity log specification](specs/2026-10-18-activity-log.md).

**Owner direction, 2026-09-21.** The feed reports significant things that happened. The owner's examples: two Sims have an actual fight, a Sim is promoted, a Sim becomes despondent. Many trigger conditions across every system should produce notifications.

Each notification carries a channel, a type, and the Sim it concerns. A channel is a broad area, such as relationships, work, mood, money, pets, or the house. A type is one specific trigger, such as "promoted". The player can mute any one Sim, any one channel, or any one type, and the mutes are saved with the player's other preferences.

The feed keeps a history the player can scroll back through. A muted notification is still recorded in that history, so that muting hides an interruption without deleting what happened. Notifications are presentation: they read the simulation and never change it, which keeps them out of the world hash.

## Systems the owner asked for

### [S-skills] Skills

**Status: Partial. The first slice shipped on 2026-10-05.**

**What exists.** `content/skills.toml` defines three skills, Cooking, Fitness and Reading, with ten levels each. Every person holds one practice number per skill. Each completed interaction, chain step or conversation that carries a skill's activity tag adds that skill's practice to every participant, whether the attempt passed or failed; an interrupted attempt adds nothing. A ladder in `content/tuning.toml` turns practice into a level and progress: level 1 costs `skill_level_cost` (0.1) practice, and each later level costs `skill_level_growth` (1.0, a flat ladder until the owner tunes it) times the one before. Mastery, the share of the ladder climbed, sets the fumble chance of a person who wears the matching capability trait ("Can't cook", "Out of shape" or "Slow reader"). Removing that trait keeps the skill, and the person stops fumbling. Practice is saved with the household, and a save written before skills existed seeds it once from the capability traits it holds. Sim details lists each skill's level and progress in a collapsed Skills section in Overview, and the Traits panel's "Skill" percentage shows the matching skill's mastery. The contract is [the skills spec](specs/2026-10-05-skills.md).

**What is missing.** Consequences. Higher skill should give better outcomes, such as tastier meals that fill more hunger and faster repairs. Some actions and chains should unlock at a level. Careers should read skills for performance and promotion, and the ghost design already assumes that ghosts teach skills. More skills, and a fuller skills panel beyond the Overview list if the owner wants one, are also open.

**Design note.** The capability trait's competence number became the skill instead of remaining a second, parallel mechanism. The trait now decides who can fumble; the skill decides how often. Cooking mastery also sets how often a meal burns when it leaves the hob, from 0.12 with no practice to one in five hundred at the top of the ladder; a burnt meal is thrown away, the cook starts again from the fridge and carries a Burnt dinner moodlet for four game hours ([burnt meals](specs/2026-10-16-burnt-meals.md)).

**Depends on.** Nothing. Outcomes and unlocks can build on the shipped slice now.

### [S-pets] Pets as full characters

**Status: Not started.** No pet code exists. One pet sound is ready: a cat purr the owner chose on 2026-10-06, kept unused in `assets/audio/future/cat-purr/` with a README on adopting it. The aquarium is a piece of furniture with a "Watch the fish" action; no fish is simulated. [FEATURES.md](FEATURES.md) names pets in one paragraph under `[B-pets]`.

**The target.** A pet is a full character with the same depth as a person. It has its own needs, personality, preferences, relationships, and autonomous behaviour. It is never furniture.

**Pet needs.** Each species defines its own list. A dog might have hunger, energy, bladder, play, attention, and exercise. A cat might swap exercise for territory or scratching. The needs decay and drive choices through the same autonomy engine that people use.

**Pet personality and affinity.** Each pet has authored personality values, such as energy level, noisiness, affection, and obedience. Each pet holds a directional relationship toward every person and every other pet, and each person holds one back. A person also has a standing affinity per species, so one housemate can love dogs and merely tolerate cats.

**Pet behaviours that affect people.** Barking is the owner's worked example. A barking dog annoys every person within range, and the annoyance is stronger the closer the person is. Annoyance lowers that person's relationship toward the dog and adds a negative moodlet. This needs the nuisance field proposed in [P-nuisance], so that barking, a loud television, and a smoke alarm all use one mechanism.

Other behaviours in the same family: scratching furniture, begging at the table, waking a sleeping person, greeting someone at the door, sleeping on a bed, following a favourite person, fighting or playing with another pet, and hiding from a disliked person.

**Pet events.** The owner's second example: the dog fouls the floor. The event leaves a mess on a tile. The mess lowers comfort for anyone in the room until a person cleans it. A person can clean it only if they pass the willingness gate in [F-task-willingness]. Cleaning slightly lowers the cleaner's relationship toward the dog.

The chance of the accident should follow from the simulation and not be a flat dice roll. A dog with a full bladder that nobody has walked or let out is the dog that has the accident. That makes the event a consequence the player can prevent.

**Pet care duties.** Dogs need walks. Cats need a clean litter box. Both need a filled food bowl and water. Both benefit from play, grooming, and training. Each duty is an action a person performs, with a willingness gate, a relationship gain toward the pet, and a consequence when nobody does it. Walking a dog needs somewhere to walk, which means [S-outside], or a first version where the walk leaves through the front door the way a work shift does.

**Later parts.** Adoption and a household pet limit. Training that changes behaviour over time. Pet life stages, illness, and death. Species and breed appearance. Pets meeting other pets once a town exists.

**Depends on.** [F-creature], [F-entity-lifecycle], [F-event-scheduler], [F-object-state], [F-task-willingness], [F-notifications], and [P-nuisance]. It also needs a full new art and animation set per species, which is the largest cost in the whole entry.

### [S-household-events] Random household events and messes

**Status: Partial, domestic first slice.**

**What exists.** Cooking and snacks leave visible, attributed dishes. Sims can collect and wash them at the kitchen sink; Sims lose mood near visible messes and may clean them. Foreign messes also lower directional affinity toward their creator. Diners sit at clean available chair settings or stand near a full or dirty table; dirty settings can prompt extra cleanup after eating. These are activity consequences rather than random events. The existing personal-hygiene sink interaction remains separate.

**What is missing.** The owner described this system through pets, and it is broader than pets. It covers things that happen to the household and demand a response: a pet accident, a spilled meal, dirty dishes left on the table, a full bin, a blocked toilet, a broken shower, a tripped fuse, a leaking tap.

Each event has a cause in the simulation where possible, a visible result in the world, a cost while it is ignored, and an action that resolves it. This entry is the everyday tier. [S-emergencies] is the dangerous tier and should use the same scheduler.

**Depends on.** [F-event-scheduler], [F-object-state], [F-task-willingness], [F-notifications].

### [S-money] Money: deep earning and spending

**Status: Partial.** The owner raised the target for this system on 2026-09-21, so the same code now covers a smaller share of it. Since PR 96 the household has something to spend on.

**What exists.** Shared Funds are saved and shown in the HUD. Tim's office job pays $180 per completed shift, a night shift pays 15 percent more, purchases charge the object's price, and sales refund the tuned fraction of that price. Sales shipped in PR 101. Building walls, rooms and floors does not yet charge Funds.

Since issue 298 the household pays four bills on the first day of each seven-day month: rent from the base charge and the lot's indoor and outdoor tiles, electricity and water from a base charge and counted use, and transportation from a base charge and a fare per shift worked. Bills are paid from Funds automatically, oldest first; an unpaid bill becomes overdue after five days, gains a daily late fee up to a cap, and gives every housemate the Behind on bills moodlet. The Bills row and panel show what is due. Nothing is shut off. See `docs/specs/2026-10-18-wages-and-bills.md`.

Book purchases deduct the title's price and create one owned copy atomically.
Short, standard and long titles cost 6, 10 and 14 Funds. Furniture prices and
action benefits belong to resolved model definitions. A higher price needs an
identifiable advantage, which may trade speed, footprint or another benefit for
comfort, capacity, convenience or an explicit cosmetic premium. The catalogue
balance pass keeps wages and global need decay fixed.

**What is missing.** Costs for walls, floors and lot expansion, plus the recurring costs and income routes below. Purchase prices, sale refunds, rent and utility bills already work.

Recurring costs: a mortgage, groceries, and pet food and vet fees. Consequences for not paying beyond late fees and the moodlet, such as a shut-off utility or a repossessed object. The Funds number was deliberately built to allow a negative balance for this reason.

A household ledger in the HUD, so the player can see where money went. Per-person money is a later question; shared household funds is the right first version.

**Owner direction, 2026-09-21.** Earning and spending both need to be much deeper than one pay packet and a price list. The two lists below are the target.

**Ways to earn.** Wages from the career system in [S-careers], which is the main source and varies by job, level, and performance. Bonuses, overtime, and a raise on promotion. Side income from skills: selling paintings, writing, baked goods, repairs for neighbours, or garden produce. Freelance and gig work taken by the job, for people without a fixed career.

Selling owned objects at a depreciated price. Rent paid by a lodger, once [S-household-size] lets one move in. Windfalls and losses from events: a tax refund, an inheritance, a fine, a scam. Benefits or a pension for a person with no job, so that an unemployed household declines slowly and does not stop dead.

**Ways to spend.** Objects, walls, floors, and lot expansion through [S-build]. Rent or a mortgage, charged on a calendar period. Utility bills that follow what the household ran: long showers, lights left on, the television. Groceries and takeaway through [P-food]. Pet food, vet fees, and adoption fees through [S-pets].

Paid services through [P-services]: a cleaner, a repair person, a dog walker. Repairs and replacements through [P-upkeep]. Training courses and books that raise a skill faster. Medical costs through [P-health]. Leisure spending that buys fun or satisfaction, such as a night out, a holiday, or a gift that raises a relationship. Debt: an overdraft or a loan with interest, and consequences that escalate from a warning to a shut-off utility to a repossessed object.

**Balance is the hard part.** The economy works only if a typical household sits near break-even, so that a better job, a raise, or a cheaper habit is a decision the player feels. Every price and wage belongs in its content file, every system-wide rate belongs in the tuning file, and the headless trace tool that already reports funds over simulated days is the way to measure a change before shipping it.

**Depends on.** [S-careers] for income. [S-build] for buying and selling. [S-calendar] for pay days and billing periods. [F-notifications] for bills and warnings. [S-skills] for side income.

### [S-catalogue] Furniture and visual asset volume

**Status: Partial.**

**What exists.** The catalogue supplies the starting household's furniture, appliances, lighting and decoration. Objects can offer direct actions or participate as stations in a longer activity, such as cooking. The fridge offers a snack and a meal whose label follows the time of day; the kitchen sink supports handwashing and dishwashing. Dirty surfaces offer Clean up, and visible dish piles offer Do dishes. Tables offer chair-backed sitting and collection of an eligible prepared portion. The asset workflow converts authored models and fitted character poses into game sprites.

**Owner direction, 2026-10-05.** Build a category -> type -> model content hierarchy with reusable action templates and explicit extensions, overrides, and removal. Compile inherited values before play. Room associations organize the store independently and never limit placement. Keep categories mostly hidden; show familiar types and distinct model names. Bunk bed is a separate physical type; a reading-specialist armchair remains an Armchair model.

**Content contract.** The compiled catalogue follows that hierarchy. A category
is a broad family, a type is a familiar physical kind, and a model is a specific
product. Seating includes armchairs, sofas, dining chairs, office chairs and
ottomans; reading specialization does not create another type. Bunk beds retain
a distinct type because their stacked sleeping places and access differ from
ordinary beds. Both reuse sleeping behavior. Office is a room association,
not a family of shared actions. Other is an acceptable category without implicit
behavior. Room associations may be multiple and neither grant actions nor
restrict placement outdoors or in another room.

The catalogue must support many models of each type, such as a substantial fridge range, with different prices, capacity, benefits, costs, action durations, and unique actions. Higher prices need meaningful advantages but need not improve every dimension. Specialized products and trade-offs matter. Model flavor text describes the product's quality and character; functional buying details state the actual values. Advanced side-by-side comparisons remain a follow-up using the same resolved metadata as the store.

The approved first implementation also includes owned books and shared seating. Its contract is [object models, books, and seating](superpowers/plans/2026-10-05-object-models-books-seating.md). The contract records scope and acceptance; it does not establish publication.

**What is missing.** Volume, in several directions. More objects per need, at several quality and price tiers, so that buying a better bed means something. Several actions per object as the normal case. Objects for every new system: pet bowls, pet beds, a litter box, a lead hook, skill objects such as an easel or a workbench, a phone, outdoor furniture.

Floor-covering choices and furniture recolour controls are shipped; distinct floor art and final palettes remain open. More wall, door and window styles and more hairstyles, clothing and bodies remain. Furniture with art for all four directions can be rotated; the aquarium has a fixed direction. Additional object layers remain part of the visual pipeline work.

**The real constraint.** Each new object currently passes through modelling, rendering to sprites, a primary review, an adversarial review, and integration into the sprite sheet. The catalogue grows only as fast as that pipeline runs. Making the pipeline faster per object is worth more than any single object.

**Depends on.** Pipeline capacity. [S-object-facing] for rotation.

### [S-owned-books] Owned books and personal reading memory

**Status: Implemented.** Books are individual physical copies with saved locations, reserved home slots and borrowing claims. New households receive three distinct titles. Older bookless households still receive five starter titles once during conversion. Buy book and Sell book appear on bookcases and their selected Build controls. Purchases choose a title automatically and use a random free slot on a bookcase with the fewest reserved books. Unshelved inventory fills available bookcases automatically; overflow remains in inventory until space is available. A borrowed copy keeps its home reservation.

Reading prefers an unfinished title, then an unread title, then the completed title read longest ago. Equal last-read times prefer the lower repeat penalty. Only reachable, unborrowed copies compete, including copies on other bookcases. Choices retain their normal weighting within the preferred group. The preview shows a title and progress only when that group has one title; otherwise it shows Read book.

Each Sim has stable genre tastes and title-specific preferences. Their bookmark and familiarity follow the title, so another physical copy cannot reset enjoyment. A normal book takes roughly three sessions. Reading fetches a copy, chooses suitable seating, preserves progress, and returns the book before another activity even when interrupted. Copy ownership and physical seat ownership survive saves and must not conflict.

Rereading immediately yields 20% of fresh entertainment and satisfaction. Without further reading, enjoyment recovers to 60% after 365 simulation days and full benefit after 730. First-time unread content retains its novelty across sessions. Seat comfort does not depend on whether the book is familiar.

**Depends on.** [S-catalogue] for model definitions and store metadata, [F-object-state] for physical ownership, and [S-activity-seating] for shared seats. Elapsed simulation days suffice; the calendar interface is not required.

### [S-household-size] More people in the house

**Status: Partial.**

**What exists.** The content format accepts up to six household members and rejects a seventh. The roster, the people panel, and the save format all handle six. The shipped household has three people, Tim, Bill, and Casey, and all three share one face, hairstyle, and body and differ only by shirt colour.

**Also completed.** New housemate moves a person in during play, optionally as a partner, parent, child or sibling. Death removes a member and frees household capacity, including a valid empty household that can be repopulated.

**What is missing.** Moving an existing person between households, moving out ([CS-slice-move-out]), births, adoption and capacity above six. Creating a new partner is supported; moving an existing off-lot partner in is not.

The shipped yard and room tools already let the player build more house and buy facilities. Appearance variety still belongs to [S-create-a-sim]. Whether six is the right household ceiling remains an open design question; the separate thousand-character rendering measurement does not settle household design.

**Depends on.** [F-entity-lifecycle], [S-create-a-sim], [S-build].

### [S-build] Build mode: buying, walls, rooms, and a bigger house

**Status: Partial.**

Rooms provides Select rooms for naming and Build room for rectangle construction.
Detection covers irregular enclosures and purchased land. Open-plan spaces form one
room; all unenclosed owned ground shares Outside. Name edits and automatic room
changes apply only at Confirm. Splits, merges, and lost enclosures receive a review
showing proposed identities and chore responsibilities. Back to build keeps the
draft; Cancel restores the last confirmed batch. The native transaction supplies
committed save bytes while editing. See [room identity and naming](specs/2026-10-17-room-identities.md).

Floor-cleaning eligibility follows material independently of enclosure. Boards,
Tiles, Carpet, and Outdoor patio are cleanable indoors and outdoors. Outdoor
counters and tables also receive duties; grass and the street do not receive floor
cleaning. Outside does not create lot-wide indoor privacy or affinity effects.

**What exists.** Build mode pauses the game and holds edits in a draft. Players can move, rotate, buy or sell furniture, paint floors, and change ordinary walls, doorways and windows. Confirm checks placement and saves the draft. If edits cut off ground, people or usable object approaches, the game highlights the affected area and offers Confirm or Return to build mode. Structural conflicts such as a wall crossing furniture still prevent confirmation. Saves contain only confirmed edits.

**Completed slices.** Buy mode (PR 96), walls (95), whole rooms (97), vertical hinged doors (98), front-door reachability (99), catalogue need filtering (100), sales (101), compact build controls (102), rotated lighting (103), placed and purchased colourways (104, 105), the larger yard lot (106), street (107), visible build walls (112), floating placement controls (113), daylight (116), windows (126) and floor painting (128). These are merged features, not branch-only work. FEATURES.md records the individual merge and play evidence.

The 2026-09-30 corrections show furniture only at its preview position. Successful
Confirm and Cancel both clear selection. Sales allow removal of the last appliance;
impossible unfinished recipes abandon without payout. Active commitments still
prevent sales. Bookcase backs meet a tile edge in each supported rotation. Scope
and local evidence are in `docs/specs/2026-09-30-gameplay-ui.md`.

The 2026-10-01 local implementation adds nine window models, whole-span window edits, authored floor materials and matching beveled walls. The Windows chooser supports both axes and retains its selected model. Final owner acceptance and publication remain separate; see the architecture verification record.

**What remains.**

1. Wall-painting controls, additional finish choices and room-wide floor painting.
2. Horizontal hinged-door art and final recolour palettes.
3. Lots of other starting sizes. The player can buy strips of land beside the shipped 20 by 16 lot with the Land tool since land expansion (`specs/2026-10-17-land-expansion.md`).
4. Multiple floors and stairs; pathfinding, rendering and the camera assume one floor.
5. Roofs and exterior presentation under [S-outside].
6. Undo/redo and building costs under [S-money].

**Depends on.** [S-money] for prices. [S-catalogue] for things worth buying. [S-object-facing] for rotation.

## Systems the owner added in a second round on 2026-09-21

### [S-sensitivities] Sensory and social sensitivities

**Status: Not started.** No Sim has any sensitivity value today.

**The target.** Each Sim has a sensitivity value in each of four primary categories: visual, auditory, olfactory, and social. The social category measures how much the presence and attention of other people wears on the Sim, which the owner also called antisocial and confirmed as the intended meaning on 2026-09-21. The category list is content, so more can be added later.

**How the values are set.** Each value is drawn at random when the Sim is created. The draw comes from the game's seeded random generator and the result is saved, so the same new game always produces the same household. The player can change any value at any time once [S-advanced-controls] is switched on. Such a change is a recorded player command, like an order, so replays still agree.

**How the values are used.** Every nuisance in [P-nuisance] declares how much of it reaches each category. The owner's example: a dog mess is mostly a smell and partly a sight. A Sim's annoyance is the strength of the nuisance where they stand, multiplied by their sensitivity in each category it touches.

A more sensitive Sim is annoyed more, keeps a greater distance from the source, and is less willing to be the one who deals with it. The first effect feeds moodlets and relationships. The second feeds where the Sim chooses to walk and which objects they prefer. The third feeds [F-task-willingness].

**Depends on.** Nothing to store and show the values. [P-nuisance] to give them an effect. The two should ship together, as the owner suggested.

### [S-acclimation] Overdoing it, novelty, and acclimation

**Status: Partial: part one shipped on 2026-10-06; part two (novelty from purchases) open.**

**What exists.** Repeating the same action on the same object makes it less appealing each time autonomy chooses. Each completed use lowers the appeal, the appeal recovers with time away, and it never falls below 45% of its full value. This is tracked separately for each Sim and each action on each kind of object, so two identical chairs count as one.

Part one, specified in [OD-model] and [OD-moodlets] of `docs/specs/2026-10-06-overdoing-it.md`, lets repetition keep building past that saturation point. Each action above it shows an `Overdoing {activity}` moodlet that costs more mood with each further use, and a Sim who keeps eating shows `Feeling sick` for a few hours; the effect on the need is unchanged, and time away clears both moodlets. Autonomy does not yet read mood, so a Sim can still choose an action it is overdoing; that feedback is [P-mood-feedback] work. Nothing in the game is new or old yet.

**Owner direction, part one: overdoing it.** The 45% floor goes away for mood. A Sim who keeps repeating an action, even one they once liked, eventually loses happiness from it, and loses more the longer they keep going.

An action's effect on its need is separate from its effect on happiness. Eating always reduces hunger. Eating again and again when not hungry lowers happiness and eventually makes the Sim feel sick. The first version of feeling sick can be a temporary condition with a moodlet; the full version belongs to [P-health].

**Owner direction, part two: new things.** Buy mode now supplies the purchase event, but the novelty boost is not built. The proposal gives every Sim a positive happiness boost when something new is bought, sized by item and colour affinity. Item affinity now exists as each Sim's value for each kind of thing, and a hated plant or aquarium already lowers mood in its room ([OA-values] and [OA-presence] in `docs/specs/2026-10-06-object-affinities.md`). Decide before implementation whether buying a kind a Sim hates gives any boost. Colour affinity is still unbuilt ([B-colour-preferences]).

Being near the new thing keeps boosting the Sim for a while. The boost fades as the Sim grows used to the thing. It can return only after the Sim has spent long enough away from the thing, or has stopped doing the activity for long enough. The rate of fading belongs to each pairing of one Sim and one item, and it follows from that Sim's preferences.

**The floor for possessions is zero.** A thing a Sim has owned and lived beside for a long time stops bringing joy. It does not start causing unhappiness, at least not in most cases. Overdoing an action is the case that does go negative.

**The consequence the owner wants.** Keeping Sims above a baseline happiness takes continual novelty. The player either keeps buying new things and getting rid of old ones, or keeps giving Sims new experiences. Experiences join the same mechanism once there is a broader world to have them in. This treadmill suits the game's satirical tone, and it gives [S-money] a permanent reason to spend.

**Design notes.** Both halves are one mechanism: a familiarity value held by each Sim toward each object and each activity, rising with exposure and falling with absence. The existing per-action value is the start of it. Selling an old object needs a price, so [S-build] must let the player sell.

The game has two values a player might call happiness: mood, which moves minute to minute, and satisfaction, which is the long-term life score. The boosts and losses here are mood effects, delivered as moodlets, and satisfaction follows mood slowly through [P-mood-feedback]. The owner confirmed this reading on 2026-09-21.

**Depends on.** Part one depends on nothing. Part two depends on buy mode in [S-build], item properties in [S-catalogue], and affinities from [S-deep-traits].

### [S-deep-traits] Behaviour traits with hidden sub-traits

**Status: Foundation only.**

**What exists.** Fifteen traits across three kinds, and three personality types with multipliers on need decay, activity benefits and attraction. The Traits panel shows assigned traits. Every Sim also holds one value from -1 to 1 for each kind of thing they can love or hate (plants, the aquarium, the television and the radio), drawn when they are created, saved, and shown as Loves to Hates in the Likes and dislikes section of Sim details ([OA-values] and [OA-hud] in `docs/specs/2026-10-06-object-affinities.md`). They are graded values of the kind this entry describes, without hidden parts. Numeric novelty-seeking, empathy and hidden sub-traits remain unbuilt.

**Owner direction.** The behaviour systems need to become much deeper, fed by a large set of traits. Each visible trait, such as novelty-seeking, is broken down into sub-traits that work under the hood. The owner's example: two Sims who both score eight for novelty-seeking should not have the same appetite for skydiving.

**The shape this implies.** A visible trait is a summary of several hidden values. Novelty-seeking might summarise appetite for physical risk, for new places, for new people, for new food, and for new possessions. Each action and item declares which hidden values it appeals to. The visible score is what the player sees first; the hidden values are what the autonomy engine reads.

Traits named so far by the owner's direction: novelty-seeking, which a poor mood raises, and empathy, which decides who can help a despondent Sim. Sensitivities in [S-sensitivities], item and colour affinities in [S-acclimation], tidiness in [P-chores], and species affinity in [S-pets] are all the same kind of value and should live in one model.

**Relation to [S-traits].** The three existing trait kinds remain. This entry adds a fourth kind, a graded value with hidden parts, and it moves the personality multipliers under the same model over time.

**Depends on.** Nothing to start. [S-sim-details] to show the values. [S-create-a-sim] to let the player set them.

### [S-sim-details] An expandable details panel for each Sim

**Status: Partial.** Overview contains a collapsed Personality, habits, and bed section, and a collapsed Skills section that lists each skill's level and progress to the next level ([S-skills]). It shows shyness, the seven personal need-drain and positive-refill factors, signed sleep rhythm in game minutes, and recent activity repetition with named meters and text percentages. Repetition follows the activity type across identical objects, including chains; it changes appeal, not the need refill. Bed assignment adds Assign and Clear controls with place-specific routing and a covered double-bed display. The flyout starts compact and expands when these details need more space. Needs, mood and moodlets, relationships, satisfaction, job, activity and Traits retain their existing panels. The broader make-up view and editing remain future work. See [the first slice](specs/2026-09-30-sim-details.md) and [bed assignment](specs/2026-10-01-bed-assignment.md).

**Owner direction.** Each Sim gets a details panel that the player can expand. It shows everything about the Sim, innate and temporary: sensitivities, traits and their hidden parts, affinities, skills, habits, familiarity with things, current moodlets, and anything later systems add. It presents them as many small bars, numbers, and similar marks, and it should be attractive to look at in the way good data graphics are.

**Design notes.** The panel can ship early with the data that already exists: needs, how fast each need falls for this Sim, how used they are to each object, relationship values, the cooking competence, the sleep rhythm offset, and satisfaction. Each later system then adds its rows. Innate values and temporary values should look different at a glance. Every bar needs a text value too, so the panel works with a screen reader and at phone width.

With [S-advanced-controls] on, the same panel is where the player edits a value.

**Depends on.** Nothing. It grows with every other system.

### [S-advanced-controls] An advanced controls toggle

**Status: Not started.** The only comparable thing today is a read-only developer overlay reached through a web address option.

**Owner direction.** A toggle in the game's settings. When it is on, the player can change values that are normally fixed, starting with each Sim's sensitivities. When it is off, those values are visible and locked.

**Design notes.** Every edit is a recorded player command, so that a replay of the same commands produces the same world. The toggle itself is a player preference and changes nothing in the simulation. It is a natural home for later options of the same kind, such as editing traits, setting a need, or setting Funds.

**Depends on.** [S-sim-details] for the place to edit.

### [S-bed-assignment] Assigning a Sim to a bed

**Status: Implemented.** Owner-aware reservation release, assignment, simultaneous
double-bed admission, save migration, assignment controls and place-specific
approach paths are implemented. The covered double-bed display supports either
sleeper or both in all four facings; the sleeping poses are static. The starting
house has a bunk and a double bed.
See `docs/specs/2026-10-01-bed-assignment.md` and the routing/lifecycle evidence in
`docs/assets/review-evidence/bed-assignment/navigation.md`.

An unassigned living Sim automatically claims a reachable unassigned sleeping place on a simulation tick. Existing assignments remain in place. A double bed provides two places and the supported lower bunk one. Only a Sim without an assigned bed receives the -20 No assigned bed mood condition. The condition subtracts mood points; it does not directly change Comfort or life satisfaction. Sustained mood contributes to life satisfaction through the existing mechanism.

**Owner direction.** The player can assign a Sim to a bed. The Sim then prefers that bed when tired, and other Sims leave it alone when they have a choice.

**Design notes.** This is the first slice of [P-ownership], and it should be built as that system's general rule applied to beds. A double bed has two places, so the assignment is to a sleeping place within the bed. An assigned Sim whose bed is unreachable or taken still sleeps somewhere else; exhaustion always wins.

**Depends on.** Nothing.

## Systems already planned in the docs and not fully built

### [S-traits] Traits

**Status: Substantial.** The engine supports three kinds of trait: a preference that makes certain actions more attractive, a competence that can fail, read from the matching skill, and a condition with a severity that the person manages over time. Fifteen traits exist as of PR 87: nine preferences, three competences and three conditions. Each household member has three or four, and the selected person's panel lists them with one sentence each and a percentage for a competence or a severity. Four of the fifteen belong to nobody yet. Plain affinity wording shipped in PR 109, and New housemate already lets the player choose up to four traits (PR 110). Editing existing Sims is next. The owner voice pass and random assignment for autonomously generated people remain open.

### [S-moods] Moods and moodlets

**Status: Substantial.** The HUD shows an overall mood and a list of moodlets for the selected person. They include an accumulated need contribution, active conditions, nearby relationships, occupied-item waiting, missing bed assignments, death records and visible dirty dishes in the room. Grief lasts 10 to 60 game days according to affinity at death (PR 141). Sustained mood changes life satisfaction, and waiting for an occupied item adds a penalty scaled by the relevant need. The missing part is feedback into behaviour, which [F-task-willingness] and [P-mood-feedback] describe and which the owner has made a priority, and moodlets from events, memories, and surroundings.

Future facial expressions and unique animations should reflect both current mood and overall life satisfaction. The owner requested this direction on 2026-10-01; expression states remain unbuilt. [Life satisfaction](specs/2026-10-01-life-satisfaction.md) defines the implemented score and meter.


### [S-chains] Multi-step activities

**Status: Partial.** The engine runs an activity made of several steps across several objects, with a carried item, and resumes it after an interruption. Meals now use six stages across fridge, counter, stove and dining table. Snacks use three stages at fridge and counter. Dish cleanup visits each actual dirty surface and then the kitchen sink. Hungry friends can claim up to three extra portions and eat with the cook. Physical chairs and clean settings determine who sits; other diners stand near the table or use a reachable counter. Station roles, walking, interruption and player-order priority remain shared mechanisms. Laundry, coffee, a morning routine and pet care remain candidates.

### [S-relationship-dynamics] Relationship causes and consequences

**Status: Partial.** Each person holds a separate feeling toward every other person. Completed chats, pleasant proximity and recognized shared activities can improve affinity; incompatible preferences create friction. Time slowly fades feelings toward living people, while affinity toward a dead person is preserved for grief. Chat refills Social even with disliked partners; affinity scales the benefit and family adds a small bonus. Topics follow the initiator's interests, with enjoyment of socializing favoring shared interests. Those interests are the activities a person enjoys and five subjects: trains, bicycling, gardening, the weather and, for someone with a job, work. A subject's interest comes from the person's traits, skills, likes and job satisfaction plus a fixed personal variation. It is not saved and does not enter compatibility, so subjects change only what people chat about. See [richer topics](specs/2026-11-22-richer-topics.md). A completed chat that is not a fight may teach each side the other's true preference for its topic, with a chance that rises with sociability from `topic_memory_remember_floor`; the memory fades over `topic_memory_fade_days` game days and is saved. The initiator weighs topics by what they remember, blended with a guess that is closer to the truth for a more sociable person, and only a remembered dislike holds a topic back. The listener's true preference still decides how the chat goes (issue 359). Busy recipients can be approached and waited for. Shared TV or radio use, simultaneous seated eating at the same table, and eligible shared reading, exercise or aquarium watching can also refill Social with actual company; letter writing provides Social while alone, while solo media and empty-table sitting do not. The shipped waiting moodlet does not implement the relationship penalty in [H12]. See [Sim interpersonal relations](SIM-RELATIONSHIPS.md) for the implemented rules and the remaining relationship work.

- `[H12]` A small penalty toward someone when you have to wait for an object they are using.
- `[H13]` Implemented: slow drift while sharing a room, positive for compatible personalities and negative for incompatible ones.
- `[H14]` Autonomous friendly conversations above a positive threshold, and fights below a negative one. Fights shipped with issue 248: a person at or below the tuned threshold starts one on their own only over a chore the other person missed and left undone, and the player can order one from the right-click menu ([fights](specs/2026-10-16-fights.md)).
- `[H15]` Extroversion changing how readily a person starts either.

Also missing: more direct social actions than chat, group conversations, and a romance axis. Media interactions use their authored slot capacity; conversation groups remain separate work.

### [S-family] Family relationships and kinship

**Status: Partial.** A newcomer can arrive as somebody's partner, parent, child or sibling, the tie is saved with the house, and the relationship list says it beside the feeling. Ties name each person by SimId, so they stay with the people they join. Family and partners receive stronger positive opinion changes, reduced negative changes and an independent Social bonus during eligible company. There is no family tree view or relative outside the household. `[B-family-relationships]` in [FEATURES.md](FEATURES.md) and `docs/specs/2026-09-22-family.md` plan the rest. Ties survive death, and affinity-based bereavement is shipped under [S-death]. Genetics, inheritance and additional family-specific consequences remain open.

### [S-careers] Jobs and careers, with player-directed career paths

**Status: Partial.** The owner raised the target for this system on 2026-09-21; `docs/specs/2026-10-17-careers.md` (issue 249) delivers the paths, the reviews, the autonomy and the Career tab.

**Work priority and attendance.** Player orders take priority over work. A new
order that delays or interrupts work asks for confirmation. A worker returns
home to perform it and can resume within the original shift window. Pay and
shift rewards reflect actual office time; missing more than two hours deducts
ten performance points per further hour. The Career tab explains the actual
attendance and deduction. See [player orders](specs/2026-10-17-player-orders.md).

**Work lateness and Bladder at work.** A housemate whose Hunger or Energy is
critical when the shift starts deals with it first and leaves for work late,
at most 60 game minutes after the scheduled start and never after the shift's
end. A running meal or sleep that raises the need finishes first within that
hour. While late, the share of their choices that relieve the need rises to
99 percent. Bladder never delays a departure. At work, Hunger, Bladder and
Social refill halfway on Low or Critical arrival, or when decay would make
them Critical during the shift. Player orders still come first and lateness still costs pay and
performance. See [work lateness](specs/2026-11-16-work-lateness.md).

**What exists.** Eight career paths in `content/careers.toml`, each four titled levels with their own pay range, need cost and reward, a standard shift and other shifts offered by weight; a `Career` component still names one level, and each person holds one of its shifts, drawn at a hire or chosen by the player ([shifts and more career paths](specs/2026-10-18-shifts-and-careers.md)). A night worker's sleep rhythm moves to the day, and early and late workers' by an hour or two. A person leaves through a reachable open lot edge and returns through a reachable opening. Attendance determines paid time, with 15 percent more pay for a night shift; issue 298 raised every level's pay by half ([wages and bills](specs/2026-10-18-wages-and-bills.md)). Each shift is scored from the job's fit to the person's traits and social capacity, their skill and their mood; the first tick of each week reviews every employed person on the week's scores and can promote (always with a raise), give a raise, demote or, from the third poor week in a row, dismiss, with moodlets for each event, a warning from the second poor week, and a job satisfaction that reads the fit. An unemployed person looks for work on weekday mornings, choosing a path by chance weighted by fit, and a poorly fitted one may change path at a review, each behind a setting that is on by default. `SimCommand::AssignCareer`, `AssignCareerShift`, `ChangeShift`, `QuitCareer` and the settings commands direct it. Schema fourteen saves it, schema twenty-one saves each held shift, and loading schema twenty-one or earlier raises saved pay to the new wages. The Career row in Sim details shows the title with its shift, working days and hours, green after three good reviews in a row and red after three poor, with an information control that shows the review graph; the Career tab shows the path, level, pay and range, schedule, the week so far, the last review, the factors, the streaks, the warning and the graph, and offers the paths and shifts to assign, a Change shift control and a Quit control; Options holds the career change checkbox, and the Career tab holds each person's job search box.

**Owner direction, 2026-09-21.** The player must be able to direct each person's career choices, and every career must be a path with levels.

**Career paths.** Several careers defined in content, each a ladder of named levels. Each level sets its own title, hours, working days, pay, need costs, and the skills and mood it expects. The careers should differ in kind: steady and dull, well paid and exhausting, badly paid and satisfying, irregular shifts, night work. That difference is what makes the choice interesting, and it suits the game's satire of workplaces.

**Player direction.** A way to look for work, through a phone, a computer, or a newspaper, that shows the openings available today. The player picks one and the person applies. An application can succeed or fail on skills, traits, and work history. The player can also tell a person to quit, to ask for a raise, to go part-time, or to change career, and changing career should cost some seniority.

The player can set how a person works each shift: work hard, work normally, slack off, or socialise with colleagues. Each choice trades need costs against performance and workplace relationships. A person left without direction makes their own career choices from their traits and wants, as they do with everything else.

**Performance and promotion.** A performance value per person that rises and falls with each shift. It reads the person's mood and needs on arrival, their relevant skills, their traits, whether they turned up on time, and the effort setting. Enough performance over time earns a promotion to the next level. Poor performance earns a warning, then a demotion or dismissal.

**Work events.** Shift outcomes beyond the pay packet: a good day, a bad day, a bonus, a reprimand, a colleague who becomes a friend or an enemy. While the job remains off-screen, a short text choice during the shift can carry these, with each option trading risk against reward. Decision `[D15]` in [ARCHITECTURE.md](ARCHITECTURE.md) already requires that these outcomes pass through one interface, so that a workplace the player can watch can replace the off-screen version later.

**The rest of a working life.** Days off, sick days, and holidays, which need [S-calendar]. Unemployment, with its effect on money and satisfaction. Retirement and a pension, once [S-life-stages] exists. School for children and teenagers, as the same mechanism with grades in place of pay. A career history per person, which [P-memories] and [S-ghosts] both read.

**A career panel in the HUD.** Current job and level, pay, hours and working days, performance, what the next promotion needs, and the actions listed above.

**Already written down elsewhere.** `[B-jobs-careers]` in [FEATURES.md](FEATURES.md) lists the same scope in one paragraph, and `[D15]` plans workplaces the player can watch, with colleagues who are stable characters.

**Depends on.** [S-skills] first, because applications, performance, and promotion all read skills. [S-calendar] for pay days and days off; working days already come from its weekdays. [F-notifications] for job offers, promotions, and warnings. [P-services] or an equivalent object for the job search. [S-money] is the other half of this system and the two should be designed together.

### [S-create-a-sim] Create-a-sim and appearance

**Status: Partial.** A New housemate form lets the player name a person, choose one of the three personalities and up to four traits, choose a family tie, and move them in during play ([CS-slice-housemate] in `docs/specs/2026-09-22-create-a-sim.md`). The Edit button opens the same form for a living person's name, personality, traits and family ties ([B-edit-sims], shipped 2026-10-05). Every person still uses one approved face, hairstyle, and body, and there are no body, face, hair, or clothing options to choose from ([CS-slice-looks]). The shipped household is still authored in a content file. This blocks [S-household-size] from feeling real, and genetics later. On 2026-09-21 the owner called a character creator important. It should also set the values from [S-deep-traits] and [S-sensitivities], with a button that draws them at random.

### [S-life-stages] Life stages and aging

**Status: Not started.** Sims have no age and do not change life stage; deprivation can still kill them. The plan lists baby, toddler, child, teen, adult and elder. Each stage needs its own art, animation and permitted actions. Ages, lifespan tuning and older-save migration require design before [DE-slice-age].

### [S-birth-genetics] Pregnancy, birth, and genetics

**Status: Not started.** Depends on [S-family], [S-life-stages], [S-create-a-sim], and [F-entity-lifecycle].

### [S-death] Death and its consequences

**Status: Partial.** [DE-slice-neglect] implements deprivation deaths, on by default for new and migrated worlds, with an Options command, row warnings, saved death records, retired entity indices and affinity-based grief. Stronger affinity at death produces stronger, longer grief; hatred produces none. Aging, ghosts, bodies, memorials and inheritance remain unbuilt. See [B-death] in [FEATURES.md](FEATURES.md).

### [S-outside] A playable outside

**Status: Partial.** Yard and street merged in PRs 106 and 107. Workers and newcomers use reachable open lot edges. Doorways and windows let outdoor daylight reach rooms. The store sells a pool with Hop in, a pool lounger with Sit and a decorative patio umbrella (issue 250, `docs/specs/2026-10-17-outdoor-furniture.md`). Roofs, more outdoor objects and activities, and outdoor ambience remain planned. See [B-outside].

### [S-swim-laps] Exercise swimming

**Status: Requested future enhancement.** Add a Swim laps pool action with a dedicated lap-swimming animation and exercise effects. Keep recreational Hop in and exercise swimming as distinct actions. This enhancement is deferred beyond the recreational pool and bathing update.

### [S-emergencies] Fires, emergencies, and disasters

**Status: Not started.** `[B-emergencies-disasters]` in [FEATURES.md](FEATURES.md) plans a general incident system, with fire and smoke as the first case. It should share [F-event-scheduler] with [S-household-events].

### [S-town] Town, neighbours, and other households

**Status: Not started.** This is milestone M3: several lots, a neighbourhood map, households that live their own lives off-screen, and visits between them. `[B-neighborhood-dynamics]` in [FEATURES.md](FEATURES.md) adds household-to-household relationships. The engine design for simulating distant households cheaply is decided in [ARCHITECTURE.md](ARCHITECTURE.md) and unbuilt.

### [S-ghosts] Ghosts shared between players

**Status: Not started.** This is milestone M4 and the game's signature feature. A dead person exports a record that appears as a ghost in other players' towns, haunts places, teaches skills, and leaves unfinished business. It depends on [S-death], [S-skills], [S-town], a sync service, and moderation tools, plus the owner's legal and policy items in [TIM-TODO.md](TIM-TODO.md).

### [S-calendar] Calendar and weekly schedules

**Status: Partial: weekdays, weekends and working days shipped on 2026-10-06; seasons shipped on 2026-10-17 (issue 251); dates and scheduled events open.** The clock shows the day number, the weekday, the season and the time, and a new game starts on a Monday in Spring. Each career lists its working days, so the office job rests on weekends; see `docs/specs/2026-10-06-calendar.md`. Four seven-day seasons make a 28-day year, and the yard's grass takes a seasonal tint; the season has no gameplay effect yet; see `docs/specs/2026-10-17-seasons.md`. Bills run on seven-day months that start on day 1, so every month starts on a Monday; see [WB-calendar] in `docs/specs/2026-10-18-wages-and-bills.md`. There are no dates or named months. Pay days, birthdays, bin day and scheduled visits still need them.

### [S-weather-preferences] Weather preferences and longer-term variation

**Status: Owner-requested future work, October 19, 2026. Not implemented.** Each Sim should prefer warmer or cooler weather. Weather that matches or conflicts with that preference should slightly raise or lower overall mood. Keep this effect small; the request does not add weather damage, need loss or survival mechanics. The preference model, numerical strength and presentation need a design before implementation.

Weather should also vary more from month to month and year to year. Current weather already varies by day; the requested change adds longer-term variation. The only months in the calendar are seven-day billing months, the same length as a season, so monthly variation requires a calendar decision rather than reusing either. Do not assign a release date or priority from the phrase "Coming soon" in player documentation.

See [the calendar](#s-calendar-calendar-and-weekly-schedules) for the current season cycle. The [player guide's weather section](player/the-world.md#weather) separates current visual weather from these coming features.

### [S-creative-hobbies] Creative hobbies, progression and things made at home

**Status: Owner-requested future work, October 19, 2026. Not implemented.** Add gardening as a hobby, alongside creative hobbies such as knitting and painting. Sims should gain personal satisfaction from developing these hobbies and leveling up, even when an activity has no practical household benefit.

Hobby progression should eventually let Sims make things the household can display or use: paintings, flowers, throw blankets and other suitable creations. Selling creations, such as paintings, is a potential source of money. Growing food is a potential way to stock the fridge and reduce food spending. These are requested future possibilities, not current inventory, sale or food-cost mechanics.

Design progression, satisfaction rewards, output quality, storage, placement, ownership, selling and food consumption together. Exact level requirements, prices, crop yields, crafting materials and the choice of additional hobbies remain undecided. Link the player guide's hobby overview to Activities, home decoration, money and food where those systems become available.

### [S-communal-activities] Prefer activities with liked housemates

**Status: Planned; next build, requested 2026-10-01.**
Shared meals and relationship rewards for some simultaneous activities provide
foundations. Choosing compatible activities in order to spend time with liked
Sims remains planned work.

TV and radio admit one viewer for each free seat in view of the device, plus
up to the device's own count of standing viewers. Each viewer holds a distinct
seat or standing spot; viewers on different seats may share an approach tile.
A viewer whose seat becomes unusable keeps watching standing only within that
count, and otherwise stops. Social benefit requires simultaneous
use with a participant the receiving Sim likes. The physical chair supplies
Comfort; standing media use does not acquire a chair's benefit.

Published builds accepted some multiple-user TV continuations before normal
admission supported them. Current loading preserves those source-admissible
continuations and validates capacity and distinct destinations before ownership
reconciliation. Tightening validation alone
would reject an already accepted household state or lose a participant's progress.
Keep that compatibility decision separate from strict book-copy and physical-seat
ownership.

Sims who like each other should prefer joining or starting activities they can
share: watching the same TV, listening to the radio together, reading alongside
each other, and other suitable activities. This is a preference, subject to each
Sim's needs, activity interests and player orders. Define which activities can
share a source and which need separate objects or places; do not turn every
interaction into a communal activity. Joining must respect available capacity
and reachable positions. Coordinate this with [S-activity-seating].

### [S-activity-seating] Prefer suitable seats for stationary activities

**Status: Partial; requested 2026-10-01 for the same early delivery.** Armchair
sitting and seated reading already have poses and animations. TV and radio users
can use suitable seats; each free seat in view admits a viewer, and the device's
own count limits standing viewers. General seat preferences
and the remaining seat and activity combinations are planned.

Sims should prefer suitable available seats when eating, reading, watching TV
or listening to the radio or another source. A seat must be reachable and
appropriate to the activity: eating needs a usable dining place, and watching
or listening must preserve access to the source. This is an activity-specific
preference, not a rule to sit for every interaction. Watching fish requires
remaining near the fish tank; it must not send the Sim to an unrelated chair.

The approved shared-seating work adds ordinary sitting and owned-book reading across Armchair, Sofa, Dining chair, Office chair, and Ottoman. Physical seats are shared across actions, including dining and the existing seated TV/radio behavior. The three-cushion sofa seats three, while existing chairs and the ottoman seat one. Reclining claims the sofa. A reading-specialist armchair improves reading comfort and entertainment rates by 1.25 relative to the standard armchair, without increasing reading speed. Autonomous preference remains affected by travel, availability, personality, and seeded randomness. Reading in beds and broader communal preferences remain later extensions.

Include missing sitting poses and animations in this early slice
[S-action-animation], [A-animations]. Reuse existing sitting and seated-reading
art where appropriate. Add poses for the remaining seats and activities, with
credible seat contact, bent knees, planted feet and sensible facing. Review
them with the actual furniture; reaching a seat or displaying a Sitting label
alone does not establish a convincing seated pose.

### [S-action-animation] Action animation coverage

**Status: Partial.** Walking, food transport, talking, standing and seated eating, cooking, washing dishes, mopping floors, wiping counters and tables, emptying bins, sitting in the armchair and on other seats, seated reading, standing reading, watching the fish, cycling, seated television and radio use, seated desk work on a chair placed against the desk and facing it, using the toilet, taking a bath, showering, washing hands at either sink (with the prepare clip's busy hands until a dedicated clip ships), opening the fridge and reaching inside to get ingredients or a snack, and lower-bunk sleeping are animated. Showering includes washing movements and translucent steam over the chest and pelvis; its nominal duration is 90 game minutes before the existing duration variation. Double-bed sleeping, sofa lying, and ordinary standing idle are static poses. Further systems need their own motion, including walking a dog, petting a cat, and repairing a sink. On 2026-09-21 the owner asked for far more animations across the whole game.

### [S-object-facing] Object facing and layered depth

**Status: Partial.** Supported rotation and its saved direction are complete: 29 of 30 catalogue objects support four directions; the aquarium supports one. The bunk proves foreground layering over a person. Other moving or covering parts still need authored splits and review. [B-facing] distinguishes completed rotation from remaining depth work.

### [S-audio] Sound, ambience, music, and voices

**Status: Partial.** Footsteps, a rejected-order cue, 12 recorded conversation clips, a recorded snore while anyone sleeps, and cues for eating, reading, and exercise are in. Footsteps use a quieter peak amplitude without changing pitch or cadence. Showering, handwashing and kitchen washing-up play provisional flowing-water recordings owned by the object in use. Door opening is silent; closing plays a filtered 0.32-second thunk. Toilet audio plays a recorded flush after completed use; cancellation does not trigger it. The Cook step plays a provisional first-party synthetic cooking texture through the same object-owned player. Continuous indoor background noise is excluded from the sound design. Outdoor ambience, music, alarms and non-conversation voices remain future work. Pets add barking, meowing, purring, and whining to this list. On 2026-09-21 the owner asked for far more sounds across the whole game.

The [sound improvement backlog](FEATURES.md#remaining-sound-improvements) owns the
audio implementation priorities, sound-selection constraints and deferred work.

## Proposed additional systems

These began as proposals. The decisions below remain in force; they are not all approved work. Accepted items are still unbuilt except for the shipped mood-to-satisfaction and waiting slices in [P-mood-feedback].

| ID | Decision on 2026-09-21 |
|---|---|
| [P-nuisance] | Accepted, and extended with per-Sim sensitivities in [S-sensitivities]. |
| [P-upkeep] | Accepted, and moved to the end of the build order. |
| [P-mood-feedback] | Accepted and expanded. The owner called it a big one. |
| [P-health] | Accepted. The owner asked for a health and medical system. |
| [P-ownership] | First slice accepted as [S-bed-assignment]. The rest is undecided. |
| [P-chores], [P-wants], [P-memories], [P-visitors], [P-food], [P-services], [P-room-quality] | Undecided. |

### [P-nuisance] Noise and nuisance with distance falloff

Something in the world emits a nuisance of a given kind and strength. Every character in range receives it, weaker with distance and blocked or reduced by walls. The owner's barking example needs exactly this. Built once as a general field, it also covers a loud television while someone sleeps, a smoke alarm, a bad smell from a mess or a full bin, and a crying baby. The lighting system already spreads light across tiles and stops it at walls, so the spreading logic has a working model to copy.

**Owner direction, 2026-09-21.** Each nuisance states how much of it reaches each sensory category. A dog mess is mostly a smell and partly a sight; barking is a sound. Each Sim reacts according to their own sensitivity in those categories, which [S-sensitivities] defines, so the same bark annoys one housemate and barely registers with another. A sensitive Sim also keeps further away from the source and is less willing to be the one who cleans it up.

### [P-upkeep] Dirt, wear, breakage, and repair

Objects get dirty with use and break with a chance that rises with wear. A dirty or broken object works worse or not at all. People clean and repair, and repair is a natural skill. This gives money something recurring to pay for, gives skills a purpose, and makes a cheap object differ from an expensive one. It builds on [F-object-state] and overlaps [S-household-events]; the two should be designed together.

**Owner direction, 2026-09-21.** Build this last. Messes from events and pets come earlier through [S-household-events]; wear, breakage, and repair wait until the end of the order.

### [P-chores] Chores and who does them

Indoor floor grime, table and counter grime, dirty dishes and food-preparation
waste create actual chores. Player orders clean a fixed dish pile, a continuing
dish surface, one room's reachable dirty floor tiles, a surface, or a bin.
The Chores panel on the main bottom bar shows weekly assignments and saved daily
outcomes. Wiping duties group counter or table surfaces within each room and
follow build-mode changes. Automatic assignments default to enabled. Assignment
balances work and chore preference and gives more weight to people without
jobs. Responsibility, commitment history, cleanliness, mood and needs govern
daily willingness. Pending duties get more pressing as midnight approaches,
and Sims can reconsider when needs recover. Having no job raises the odds of
doing chores, especially when the person can't reach another awake housemate.
Any critical need pauses that boost. Chore preference also governs enjoyment.

Completion credits the actual performer. Housemates can appreciate fulfilled
duties or resent avoidable neglect through bounded directional relationship
effects. Unavailable owners and clean days do not incur neglect penalties.
Profiles, assignments, decisions and active work survive save/load. See the
[chores specification](specs/2026-10-04-chores-and-weekly-board.md).
Pet chores, laundry, player-selected standing assignments and paid services
remain extensions.

### [P-mood-feedback] Mood that changes behaviour

**Status: Partial.** Mood-to-satisfaction and occupied-item frustration are complete. The behaviour, performance and despondency proposals below remain unbuilt.

Sustained mood now changes life satisfaction in either direction under [MW-satisfaction]. Occupied-item waiting lowers mood more strongly when the relevant need is low. Beyond this and the proposed willingness gate, a bad mood could make a person choose comfort actions over productive ones, snap at others in conversation, work worse, and learn slower. A good mood could do the reverse. Those effects on choices, conversations, work and learning remain unbuilt.

**Owner direction, 2026-09-21.** Mood should affect nearly everything. Once careers exist it affects performance at work, how much the Sim earns, and how likely a promotion is.

A poor mood raises novelty-seeking: an unhappy Sim goes looking for something new or fun. That holds only down to a threshold. Below it the Sim becomes despondent, stops seeking anything, and cannot recover alone in the ordinary way. Only another Sim with high empathy can help bring them out of it.

A despondent Sim keeps a small chance of finding the motivation to go and do something fun unprompted. That chance is above zero and far below the normal rate. It is drawn from the seeded random generator like every other chance in the game.

**Design notes.** Despondency is a state with its own entry and exit rules, and it should be saved. Helping a despondent Sim is a social action that only a Sim above an empathy threshold will offer or succeed at, and empathy comes from [S-deep-traits]. A household with no empathetic member needs another way out, such as a visitor or paid help through [P-health]; otherwise one bad week can end a game. Becoming despondent is one of the owner's named triggers for [F-notifications].

### [P-wants] Wants and short-term goals

Each person holds a few small current wants drawn from their traits, hobbies, relationships, and recent events: "talk to Bill", "buy a better bed", "get the dog to stop barking". Fulfilling a want pays satisfaction, and ignoring it costs a little. This would give the player direction and another satisfaction source alongside hobbies, work, need neglect and sustained mood.

### [P-memories] Life events and memories

A per-person log of notable things that happened: a promotion, a fight, the day the dog arrived, a death in the house. Memories produce long-lasting moodlets and colour relationships. The ghost design already requires "notable life events" in the record a dead person exports, so this log must exist before [S-ghosts]. It costs far less to start recording early than to reconstruct a life afterwards.

### [P-visitors] Visitors and guests

People who are not in the household come to the door: friends, a neighbour with a complaint about the barking, a delivery, a repair person, a date. This is the first step toward [S-town] and needs only the front door, not a whole neighbourhood. It needs [F-entity-lifecycle] and reuses everything a person already is.

### [P-food] Food, groceries, and meal quality

The fridge remains bottomless. Meals now have longer cooking stages, time-of-day labels, visible preparation and eating dishes, and up to three extra portions for hungry friends with strong positive affinity. Cooking competence affects every portion. Grocery costs, stock, equipment quality, spoilage and unrestricted leftovers remain proposals. See [MC-actions] and [MC-sharing].

### [P-services] A phone and paid services

A phone or computer through which the household orders food, hires a cleaner, a repair person, or a dog walker, adopts a pet, and looks for a job. Each service converts money into relief from a chore. That trade is what makes the economy a set of decisions and not a rising number.

### [P-health] Illness and injury

People and pets can get sick or hurt, from neglect, from events, or by chance. Illness lowers needs faster, blocks some actions, and needs rest, medicine, or a paid visit. It is the step between "needs are low" and [S-death], and gives death a visible warning period.

**Owner direction, 2026-09-21.** The game needs a health and medical system. Feeling sick from overeating, described in [S-acclimation], is the first cause. The medical half covers medicine, rest, a doctor or vet visit that costs money, and help for a despondent Sim in a household where nobody has the empathy to give it. The first cause now exists as the temporary `Feeling sick` moodlet from [S-acclimation], shipped on 2026-10-06; it has no illness state, symptoms or treatment, and decay alone ends it.

**Illness, slice 1 (issue 380).** [The illness design](specs/2026-11-28-illness.md) gives housemates colds and flu. Once a day a well housemate may fall ill, more often on a day they worked a shift. The illness runs a course of whole days, lowers the ill housemate's mood, worries the housemates who do not hate them, and lowers life satisfaction while it lasts. A household setting switches common illnesses off. Saves carry illness from schema 37, the admin edit commands can start and end one, and the approved values come from the measurements in [the verification record](specs/2026-11-28-illness-verification.md). The browser shows illness on the roster, the household panel's status line, the Overview mood reasons, the Log, and Options, and shows the death warning in its own box above the dock ([the strings](player-visible-strings.md)). Contact spread, effects on needs and work, serious illness, and treatment are later slices.

**Illness, slice 2.** [The slice 2 plan](superpowers/plans/2026-11-30-illness-slice-2.md) adds the effects on daily life and work. An ill housemate's energy, hygiene and comfort fall faster, and fun too with the flu; they sleep longer, walk more slowly and choose exercise and swimming less, each in proportion to the illness's severity. A worker ill enough when a shift starts stays home for a sick day, which pays nothing and counts half of the shift's full score in the weekly review; Go to work still sends them. Saves carry sick days from schema 38. The values were measured in [the slice 2 verification record](specs/2026-11-30-illness-slice-2-verification.md). The interface for sick days is not built yet.

### [P-room-quality] Room quality

Each room gets a score from its size, its lighting, its decoration, and any mess or broken object in it. The score feeds the comfort need and moodlets for whoever is in the room. This is what makes decorative objects, of which there are already 9, worth buying. Two inputs are missing today. The domestic system now derives room membership from wall boundaries, including doorways, without treating furniture as room boundaries. A general room-quality score still needs its own inputs. The light field exists only in the renderer, so the simulation cannot read it yet.

### [P-ownership] Personal belongings and territory

A bed, a chair, or a room can belong to one person. The armchair has no owner today. Using someone else's belongings lowers their feeling toward you. Cats in particular would claim furniture. It is a small system, and it produces household friction of a kind a player will recognise. The owner asked for its first slice, [S-bed-assignment], on 2026-09-21.

## A suggested build order

**Communal activities, activity-specific seating and missing sitting poses are
next**, by owner request on 2026-10-01. Edit Sims [B-edit-sims] and the first
skills slice [S-skills] shipped on 2026-10-05. The remaining order is a
recommendation, subject to
design and owner choice. Each step must deliver playable behaviour, not isolated
infrastructure. FEATURES.md owns the same current priority.

1. **Communal activities and seating [S-communal-activities], [S-activity-seating].**
   Prefer compatible activities with liked Sims and suitable seats for eating,
   reading, TV and listening. Keep location-bound activities at their objects,
   including watching fish near the tank. Deliver missing sitting poses and
   animations in this slice rather than leaving them in the later art backlog.
2. **Object and colour affinities [B-object-affinities], [B-colour-preferences].** The first object-affinities slice shipped on 2026-10-06: each Sim holds a value for plants, the aquarium, the television and the radio, the first two lift the mood of a Sim who likes them in their room, a lift that fades slowly after the Sim leaves (a dislike never lowers mood), and a Sim who dislikes the television or the radio is bothered when another Sim uses it in the same room. Colour preferences remain, with editing the values, the general nuisance field [P-nuisance] and pets.
3. **[S-skills] consequences and [S-sim-details].** The first skills slice
   shipped on 2026-10-05. Give skills better outcomes and unlocks, and show
   existing and newly added values in the details panel.
4. **[S-calendar] and [F-notifications].** Weekdays and working days shipped on
   2026-10-06, and seasons shipped on 2026-10-17. Dates, pay days and a
   history with channels and mutes remain.
   Buying, selling and their Funds changes are already done.
5. **[S-acclimation] part two.** Part one, negative mood from overdoing
   activities and feeling sick from overeating, shipped on 2026-10-06. A fading
   novelty boost from purchases remains; purchase and sale mechanisms no longer
   block it.
6. **[S-deep-traits], remaining [P-mood-feedback], and [S-advanced-controls].**
   Mood already affects satisfaction. Behaviour, performance and despondency
   remain, with empathy and recovery rules designed before implementation.
7. **[S-careers] and remaining [S-money].** Design career paths, job search,
   performance, bills and a ledger together. A phone or other job-search surface
   needs its own agreed slice; [P-services] remains an undecided broader proposal.
8. **[S-household-events].** Deliver object state, event scheduling and willingness
   through a playable mess-and-clean loop.
9. **[S-sensitivities] and [P-nuisance].** A loud television near a sleeper can
   prove the first slice; affinities should share its model where appropriate.
10. **Further character lifecycle and [F-creature].** Creation and death are
    complete. Visitors are a proposed human test case, pending acceptance;
    nonhuman needs and behaviour remain separate work required by pets.
11. **[S-pets], one species first.** Build on the care, nuisance and lifecycle
    mechanisms above, with the species art and animation they need.
12. **Remaining creation, household, building and outside slices.** Gender and
    appearance, moving out, larger households, bed assignment, roofs, further
    exterior work and other lot sizes. The wall/room tools, yard, street, floors,
    windows, New housemate and Edit are already shipped. Bed assignment can move earlier.
13. **[P-health].** The full health and medical system, including recovery options.
14. **[P-upkeep]**, last, as the owner directed. Event and pet messes precede wear,
    breakage and repair.

Aging [DE-slice-age] is the next death slice, but its ages, lifespans and migration
rules are not designed. It is not ahead of communal activities. Birth/genetics, town, ghosts,
memorials and inheritance remain later scope with their documented dependencies.
Deprivation death and its grief follow-ups are complete, not future build steps.

[S-catalogue], [S-action-animation] and [S-audio] continue alongside these systems.
Art and owner acceptance are separate from completed code slices. No art, policy
or proposal is approved merely by appearing in this order.

The main risk in this plan is art throughput, not engineering. Nearly every system above needs new objects, new character animations, or a whole new species, and each of those passes through the same review pipeline. A pet species is the largest single art commitment in this document.

## Domestic interactions, 2026-09-30

[Meals, dishes and cleanup](specs/2026-09-30-meals-and-cleanup.md) owns the implemented domestic slice and its verification. [Sim interpersonal relations](SIM-RELATIONSHIPS.md) owns how personality, needs, mood, satisfaction and directional affinity compose, including support through shared food and friction from attributed messes. The status updates above describe local implementation; they do not claim a release.

## [VA-status] Varied autonomy and self-preservation

Each new game starts with fresh browser cryptographic entropy. Saved games retain
their RNG state and subsequent choices. Each person has a saved integer
Self-preservation instinct from 0 through 100, displayed in Traits without taking
an optional slot. New housemate defaults to Random and offers a manual slider.
The authored starter people also draw independently across the full range.

All physically eligible actions retain positive selection probability. Needs,
personality, traits, relationships, habituation, travel and duration weight those
choices. Comfortable people vary their decisions more and retain appeal for Fun
and Social even at full meters. Very low instinct can neglect critical needs;
higher values increase urgency and penalize delays toward hunger or energy death.
This does not change need decay, restoration or death timing. See [VA-choice].

## [S-admin-panel] Admin panel

The admin panel lets the player set any housemate's needs, life satisfaction, repetition, timed moodlets, likes, skills, traits and job details, set how housemates feel about each other, start a fight, set household funds, edit, pay, add and delete bills, and skip ahead by hours. It exists for play-testing and for players who want to correct a household; it changes no rule of the simulation. Mood stays derived and cannot be set.

Each edit writes a state the game already saves, then checks the world the way the save loader would, so a change that would make an unloadable world is refused whole. The full design, refusal codes and the decisions the owner made are in [the admin panel plan](specs/2026-11-20-admin-panel.md). Player instructions are in the [player guide](player/ui-elements.md#admin-panel).
