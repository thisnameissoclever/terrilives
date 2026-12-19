# Mood and personality

## Mood is how they feel now {#mood}

The dock shows the selected person's current mood: Miserable, Low, Okay, Good or Great. Open [Sim details](ui-elements/#sim-details), then Overview, to see its reasons. These reasons are moodlets. A positive number raises mood; a negative one lowers it.

:::illustration sim-needs

Needs, conditions, nearby people, grief, dirt, dishes, waiting and recent events can all contribute. A pleasant activity does not guarantee a good overall mood when several other things are wrong. Read the named reasons before trying to fix the meter by repeating one favorite action.

When mood changes during play, open the [Log](ui-elements/#log) and turn on **Details + mood** to see significant changes and their causes. For example, the Log can show that a housemate's mood fell as the comfort of nearby company faded.

Each game minute, every empty need lowers mood a little and every need at {{number:need_mood.high_level}}% or higher raises it a little. Needs above {{number:need_mood.very_high_level}}% raise it faster. Needs above 0% and below {{number:need_mood.high_level}}% contribute zero. Sim details shows the accumulated effect under Mood from needs. Past effects gradually fade even as current needs add their own effects. Pausing holds the current amount, and saving and loading preserves it. Older saves keep any contribution they already contain.

:::numbers How quickly needs change mood
Each empty need costs {{number:need_mood.loss_per_hour}} mood points per game hour. Each need from {{number:need_mood.high_level}}% through {{number:need_mood.very_high_level}}% adds {{number:need_mood.gain_per_hour}} points per game hour. Each need above {{number:need_mood.very_high_level}}% adds {{number:need_mood.very_high_gain_per_hour}} points per game hour in total. The game adds these rates together and applies a fraction each game minute. The existing contribution loses about half its strength over {{number:need_mood.balance_half_life_hours}} game hours. Current needs continue to change it during that time, so the displayed total may rise or fall. This contribution stays between -100 and +100.
:::

Waiting for an occupied item lowers mood more when the activity could help a pressing need. Walking, working and talking are not the same waiting state. Removing dirt or dishes can improve mood without adding personal Hygiene, and nearby liked company can improve mood without adding Social.

Fresh mess has a grace period before ordinary mood penalties and complaints. Dishes blocking a seat are an immediate problem. See [mess and nuisance](relationships/#mess-and-nuisance) for the difference. A bad mood can make a person more likely to argue about an actual grievance; it does not invent someone to blame. See [arguments](relationships/#fights).

## Life satisfaction looks further ahead {#life-satisfaction}

Life satisfaction is a separate longer-term assessment. The dock shows its status and meter. Hover or keyboard-focus the meter for its exact score. Completed rewarding activities, hobbies, work, conditions, sustained mood and neglect can affect it.

A momentary good mood and a lasting improvement are different outcomes. Repeated bad days can reduce satisfaction, while keeping needs healthy and completing personally rewarding activities helps over time. A need benefit does not automatically mean a satisfaction reward, and an interrupted activity can retain minute-by-minute need benefits without earning its completion reward.

## Personality changes choice and need rates {#personality}

Open Overview, then Personality, habits, and bed to read the selected person's pattern. Edit opens the [character creator](ui-elements/#creator) for changes to supported traits, while honesty stays fixed per housemate. People can differ in how quickly each need falls, how strongly positive activities refill it, what they choose, sleep timing, cleanliness, shyness, and honesty.

Activity preference affects how attractive an action is. A person avoiding television is not proof that television has no Fun benefit. Preferences, travel, repetition and urgent needs all influence the next autonomous choice. Your orders can direct an activity the person would rarely choose alone. Reading also applies reading preferences and disposition traits to its Fun reward; see [books and reading](activities/#reading).

Positive refill multipliers apply to the relevant need; negative costs are not discounted by them. Need-loss multipliers affect the ongoing loss of that meter. A high refill does not imply slow loss, and a favored activity does not manufacture a new benefit.

Shyness affects privacy respect and unwanted interruptions. Cleanliness affects tolerance for mess and cleanup decisions. Honesty runs on a 1 to 100 scale and sets how rarely a housemate attempts to cheat at [household card games](relationships/#card-games). None of these is a current need meter, and shyness alone does not determine compatibility with another person.

## Traits and conditions {#traits}

Choose [Traits](ui-elements/#traits) inside Sim details to see the person's traits and their explanations.

| Kind | What it changes | What to watch |
| --- | --- | --- |
| Disposition | Pull toward or avoidance of tagged activities | Usually changes choice; reading-related dispositions also scale reading Fun and satisfaction |
| Capability | Chance of a fumble linked to a skill | Completed attempts can teach even when they fail |
| Condition | Long-term satisfaction accrual and a changing severity | Suitable completed activities can help manage it |

Conditions can contribute mood penalties. Their severity is not a need deficit or a skill level. Capability mastery comes from its matching skill. Read the actual row rather than treating every trait percentage as the same kind of number.

## Managing conditions {#conditions}

The current conditions are Low spirits, Isolated and Cooped up. Choose a person, open [Traits](ui-elements/#traits), and read the named condition and its severity. A higher severity means a stronger effect. Conditions reduce the life-satisfaction rewards the person earns from activities and can add a negative mood reason. They do not directly drain a need meter.

| Condition | What to do | What must happen |
| --- | --- | --- |
| Low spirits | Choose Handle correspondence at an available desk | The person must reach the desk and complete the correspondence activity; merely sitting there or starting it is insufficient |
| Isolated | Choose Chat with another person | Both people must meet and finish the chat; waiting for them or interrupting it does not count. Fight does not manage this condition |
| Cooped up | Choose Use the exercise bike on an available bike | The person must reach the bike and complete the exercise activity; simply going outdoors does not manage this condition |

:::illustration sim-conditions

Each completed matching activity reduces the condition's severity a little, toward zero. Management follows the activity, so its usual access, waiting and completion requirements still apply. Other activities can improve needs or mood without reducing this condition. Completing the matching activity does not remove the trait itself.

As severity falls, the condition reduces activity satisfaction less, and its mood penalty weakens. At zero severity it has no remaining penalty. A small residual severity may already be below the threshold for showing its mood reason. Conditions affect satisfaction from activities generally, not just the activity used to manage them; several active conditions can combine. See [correspondence and exercise](activities/#other-pastimes), [Chat](activities/#talk-and-fight), and [life satisfaction](#life-satisfaction).

These conditions also lower a new person's starting life satisfaction. Managing severity does not reset their score or undo that starting difference; it improves what the person can earn from activities going forward.

## Colds and flu {#illness}

Housemates can catch a cold or the flu. A cold lasts 3 to 6 game days and the flu 7 to 14. Each illness runs its course: it gets worse over its first part, holds at its worst, then eases until the housemate recovers. A housemate has one illness at a time and cannot catch another until it ends. Illness is on in new games and in older saves. [Options](ui-elements/#options) has a checkbox named Sims can catch colds and flu; unticking it ends every current illness at once and stops new ones, and it cannot be changed during [Build mode](home-and-controls/#build).

Once a day, late in the evening, each well housemate has a small chance of falling ill. The chance is higher after a day when they worked a shift. Housemates do not pass an illness to each other, and nothing treats or speeds one up yet. An illness lowers mood and life satisfaction, worries housemates who do not hate the ill person, and changes how the ill person gets through the day. See [what illness changes day to day](#illness-effects) and [sick days](the-world/#sick-days).

:::illustration household

The roster shows who is ill with a thermometer after their name, and the dock's status line adds Ill: cold or Ill: flu for the selected person. In [Sim details](ui-elements/#sim-details), the Overview mood reasons include one illness line, such as Cold, day 3, at its worst, which ends with getting worse, at its worst, or easing. The [Log](ui-elements/#log) lists Caught the flu and Recovered from a cold under Social.

An ill housemate's mood falls as the illness gets worse and recovers as it eases. A housemate who does not hate them gets a Worried about reason, such as Worried about Bill's cold. It grows over the first day or two of the illness, grows with how close the two are, and fades as the illness eases. Someone who hates the ill housemate does not worry about them. Illness also lowers life satisfaction a little each day, more for the flu than for a cold, in proportion to how bad the illness is. The Log's Details + mood filter names illness and worry as the cause of a mood change.

:::numbers How much illness lowers mood
At its worst, a cold lowers its own housemate's mood by up to 15 points and the flu by up to 30. The penalty is smaller when the illness is milder. The Worried about reason is smaller than the penalty itself and depends on how close the two housemates are.
:::

### What illness changes day to day {#illness-effects}

While a housemate has a cold or the flu, four things about their day change. Each change is strongest when the illness is at its worst and weaker when the illness is milder, so someone who has only just caught it, or is nearly better, is barely affected.

- **Some needs fall faster.** Energy, Hygiene and Comfort fall faster with either illness, and the flu also makes Fun fall faster. Hunger, Bladder and Social fall at their usual rate, so an illness never makes someone hungrier. See [why a meter keeps falling](needs/#timing-and-decay).
- **They walk more slowly.** Every tile takes longer, so trips to the fridge, the bathroom, a bed or work take longer. The pace changes in whole game minutes per tile, so a mild illness may not slow walking at all.
- **They sleep longer.** A sleep lasts longer than it would have when the person was well.
- **They are put off exercise and swimming.** When choosing what to do on their own, an ill housemate is less likely to pick the exercise bike or a swim in the pool. This changes what they choose for themselves, not what you can order them to do.

Illness also decides whether a worker goes to work. A worker who is too ill when a shift starts stays home for a [sick day](the-world/#sick-days).

:::numbers How much illness changes daily life
These are the effects at the worst of the illness. A milder illness has a smaller effect.

- Needs: with a cold, Energy falls 1.25 times as fast, Hygiene 1.15 times and Comfort 1.2 times. With the flu, Energy falls 1.6 times as fast, Hygiene 1.25 times, Comfort 1.4 times and Fun 1.15 times.
- Sleep: a sleep lasts 1.15 times as long with a cold, about an hour more out of eight, and 1.35 times as long with the flu, nearly three hours more out of eight.
- Walking: a tile takes 3 game minutes with a cold and 4 with the flu, instead of the usual 2.
- Exercise and swimming: their appeal is multiplied by 0.5 with a cold and by 0.15 with the flu.
:::

## Hobbies and skills {#hobbies-and-skills}

Hobbies identify kinds of activities the person finds particularly rewarding. Each game minute they spend doing something they love adds a little mood under Enjoying a hobby in Overview. The lift ends when they stop doing the activity. Walking there, waiting and putting a book back don't earn mood. You can save during a hobby and resume with the same lift.

:::numbers How quickly hobbies lift mood
An active hobby adds {{number:hobby_mood.points_per_minute}} mood points per game minute. The lift tops out at {{number:hobby_mood.max_points}} mood points.
:::

Completing a loved activity also increases any life-satisfaction reward it normally gives. Conditions can separately scale what the person earns. Activities still give their usual need benefits.

Skills grow through completed attempts. Cooking, Fitness and Reading have their own progress. Capability-linked skill mastery lowers the chance of relevant mishaps, including cooking problems. Skills do not universally increase speed or every need benefit. An interrupted reading session preserves progress through the book but gives no completed skill attempt.

Open Overview, then [Skills](ui-elements/#skills) to see levels and progress. [Likes and dislikes](ui-elements/#likes-and-dislikes) describes personal responses to objects and surroundings; these are distinct from learned skill.

## Repetition and overdoing it {#repetition}

Repeating the same activity on the same object makes it less appealing to autonomous choice. This habituation fades over time. It does not reduce ordinary physical need-delivery rates.

Going beyond the usual repetition range can add an Overdoing moodlet. Excessive repeated eating can also cause Feeling sick. These affect mood and long-term satisfaction even if the action continues refilling its ordinary need. Give the activity time to become appealing again instead of expecting another identical use to clear the mood reason.

Books also have title-specific familiarity. A new physical copy does not reset a person's memory of the same book. A reading pass keeps its starting novelty through its sessions, so splitting a long title into sessions does not repeatedly create a first read.

## Likes, surroundings and other people {#likes-and-dislikes}

People can like or dislike object kinds. Some reactions concern an object present in the room; others concern active use. Being near a plant or an aquarium they like lifts a person's mood, and the lift does not end when they leave the room. It fades slowly: one plant's lift is gone within about two game hours after they leave, and the biggest lift, from several plants, within about four. While it fades the mood list reads "Enjoyed the plants" or "Enjoyed the aquarium" instead of "Likes the plants here", and going back to things they like lifts the mood up to what the room gives, but never higher. Being near something they dislike never lowers mood. Strong dislike of another person's TV or radio use in the same room does lower the observer's mood, and can also reduce their feeling toward the user.

A liked person less than {{number:tuning.mood_relationship_radius}} tiles away can provide comfort based on how the observer feels about them and how close they are. As they move apart, the comfort fades gradually. It ends immediately if the observer no longer likes them or they die. Disliked people can make someone uneasy nearby. These feelings belong to the observer and need not be mutual. Compatibility is based on interests, dispositions and hobbies. It is not the same as current friendship, and changing a preference does not directly set a new opinion. See [relationship causes](relationships/#causes).

:::numbers How long company lifts mood
One person can provide up to {{number:company_mood.positive_strength}} mood points. As they move apart, that full lift takes up to {{number:company_mood.full_fade_minutes}} game minutes to fade once they are out of range. A Sim gets fewer points from a housemate they like less.
:::

## Work and mood {#work}

The Career tab separates job performance from job satisfaction. Traits, social capacity, relevant skill and mood contribute to a shift's performance. A person can perform well at a job they dislike. Weekly reviews can bring raises, promotions, demotions, warnings or eventual dismissal.

Recent career events and an enjoyable or miserable job can add moodlets. The career graph shows reviewed weeks; a pending week is not a completed review. The [review window](ui-elements/#career-review-window) shows the same weeks larger, with the score inputs behind each one. [Career controls](ui-elements/#career) show how to assign a path, quit or change that person's automatic job-search setting.

## Coming soon: creative pastimes {#coming-soon}

Gardening, knitting and painting are planned creative pastimes. Sims will gain personal satisfaction as they develop these hobbies and level up, including activities they do simply because they enjoy them. They are not current playable activities.

These hobbies will eventually produce things for the home, such as paintings, flowers and throw blankets. Some creations may be sold for money. Gardening may provide food for the fridge and reduce food spending. Exact level requirements, sale prices and food yields have not been decided, and there is no release date for these additions.
