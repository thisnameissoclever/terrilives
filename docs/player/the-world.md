# The world

## Days, weeks and seasons {#calendar}

The household clock shows the day and weekday, time, then season and weather. A new game starts on Day 1, Monday, in Spring. Weekdays run Monday through Sunday and continue as the household clock advances.

Spring, Summer, Autumn and Winter follow in that order. Each currently lasts seven game days, making a year four weeks long. The calendar has no months. Job schedules use named working days rather than assuming every career takes the weekend off.

Pause freezes game time. Speed changes how quickly the clock advances, including activity progress and weather animation. Loading a household restores its clock and the corresponding season.

Switching tabs or minimizing the browser does not itself pause the household. Browser power-saving can still suspend a background tab, and the game does not make up that lost time. See [time controls](home-and-controls/#camera-and-speed).

:::numbers Numbers and limits
A game day has {{number:tuning.day_ticks}} game minutes. Each season lasts {{number:tuning.days_per_season}} days and there are four seasons per year. At normal speed (`1x`), one real second advances three game minutes; higher speeds (`2x` and `6x`) run more game minutes per second. Reading the guide or an open Options panel does not itself stop time.
:::

## Weather you can see {#weather}

Most weather periods are mild. Summer can have a hot period, Autumn can have breezy falling leaves, and Winter can have snow. Spring stays mild. The clock names the current condition even when reduced motion hides particles.

Autumn leaves flutter down and remain on outdoor ground for a while before fading.

:::illustration weather-autumn-grounded

Snow falls during its event and does not accumulate. Grass stays green with a subtle seasonal color shift. House flooring, street surfaces and laid floor coverings keep their own colors.

:::illustration weather-winter-snow

Weather is currently visual. Heat, snow and leaves do not change needs, mood, work, chores or plant growth. Leaves are not dirty dishes or floor grime and do not create a cleaning duty. The effect appears outdoors rather than over the cutaway interior.

:::numbers Numbers and limits
Current weather events last {{number:tuning.weather.event_hours}} game hours. On a 0 to 1 probability scale, a Summer day has chance {{number:tuning.weather.event_day_chance.1}} of a hot period, Autumn {{number:tuning.weather.event_day_chance.2}} of leaf fall, and Winter {{number:tuning.weather.event_day_chance.3}} of snow. Events begin between {{number:tuning.weather.earliest_hour}}:00 and {{number:tuning.weather.latest_hour}}:00. This is a chance per day, not a guarantee for every day of a season.
:::

## Work, pay and days off {#careers}

Careers have paths and levels with their own pay range. Open [Career](ui-elements/#career) inside Sim details to inspect the selected person's shift, performance factors and reviews. The office, cafe, night watch, hospital, warehouse, library, restaurant kitchen and buses paths have different demands.

Each job is worked on a shift: a day, early, late or night shift with its own hours and working days. Most careers offer more than one shift, and a new hire is given one by chance, weighted by how common that shift is in the career; office work is nearly always a weekday day shift. You can pick the shift when you assign a career, and change an employed person's shift while they are at home. Their old shift is still worked that day if it has not started yet. Nobody works two shifts in one day, so a new shift or a newly assigned job starts on a day after the day their last shift ended; after a night shift that ends in the morning, that can be two days after the change. Changing shift resets the good weeks counted toward their next promotion; pay, level and job satisfaction stay the same. A shift starting late on Sunday counts in the week it starts.

A night shift pays more than the job's usual pay; the Career tab shows a night worker's pay with the extra.

A shift's kind moves when the person wants to sleep, on working days and days off alike. Night workers sleep during the day, early workers go to bed about an hour earlier and late workers about two hours later. Older saved games keep every job on its usual hours.

:::illustration sim-career

A person walks to an open lot edge to leave for work. After the shift, they return through a reachable opening. If no route home is available, they wait outside until one opens. Work has an Energy cost and slows ordinary need loss. Hunger, Bladder and Social refill halfway if Low or Critical on arrival, or when they would reach Critical during the shift. Commuting and days off follow the [ordinary need rules](needs/#timing-and-decay).

A housemate whose Hunger or Energy is critical when the shift starts deals with it first and leaves for work late, at most {{number:tuning.work_lateness_limit_ticks}} game minutes after the shift starts. A meal or sleep already under way that raises the need finishes first, and nobody leaves late for a shift that has already ended. While they are late they almost always spend the time on that need. A critical Bladder never delays leaving. A housemate reading when the shift starts puts the book back before leaving, but the same limit applies: one still carrying it back {{number:tuning.work_lateness_limit_ticks}} minutes after the shift starts leaves it on the floor where they stand and goes to work. Lateness still counts as missed time, which affects pay and performance.

You can also send a housemate to work early or late with the [Career tab's Go to work button](ui-elements/#go-to-work), once the shift is within {{number:tuning.go_to_work_window_ticks}} game minutes of starting. Arriving before the shift starts avoids missed time; the wait is unpaid. Any time from the scheduled start until arrival counts as missed work. Go to work takes priority over ordinary activities, even with low needs. Swimmers climb out before leaving, and readers put the book down where they stand.

Your orders can delay a shift or bring someone home. The scheduled end does not move later to compensate, so actual attendance affects pay and performance. Career assignment and quitting are unavailable while the person is at work or commuting.

Weekly reviews use performance and a limited random contribution. A review can wait for a shift or work trip already in progress. Good results can bring a raise or promotion; poor runs can bring demotion and eventually dismissal. A promotion or demotion keeps the person's shift when the new level offers it. Turning off automatic career changes does not turn off reviews. A person's automatic job search is controlled separately in their own Career tab. A person looking for work tries careers by chance, favoring the ones that suit their traits.

### Sick days {#sick-days}

A worker who is at home and too ill stays home when their shift starts. That shift is a sick day. Only [colds and flu](mood-and-personality/#illness) can cause one. How ill is too ill depends on the illness. A cold keeps a worker home only at its worst, while it holds at its peak. The flu keeps a worker home from the point where it reaches half of its peak until it eases back below half, which is about two thirds of its course.

The game makes this decision once, in the minute the shift starts. Recovering during the shift does not turn the sick day back into an ordinary shift. A housemate who is already at work or walking to work when the shift starts is not kept home, including one you sent with Go to work. Someone kept home is not treated as late. They carry on as on a day off, and a new order for them does not open the [work-conflict confirmation](ui-elements/#work-confirmation).

A sick day pays nothing, and it adds no trip fare. In the weekly review it counts as half the score the shift would have earned with full attendance, where a missed shift counts as zero. So it costs half as much score as an ordinary missed shift, but it still costs some. The weekly review treats that score like any other, so several sick days in one week can pull its score below the level that counts as a good week toward a promotion (a weekly score of at least {{number:tuning.career_good_threshold}} out of 100), and a week made only of sick days counts as a poor week.

You can still send a worker who is home sick with the [Career tab's Go to work button](ui-elements/#go-to-work). A worker who is sent and works is paid for the time they work, and the shift then counts as an ordinary late shift, not a sick day. Arriving after the start costs points for the minutes missed, as it does for any late worker, and working while ill carries no extra cost of its own. The person's lower mood still feeds into the shift's score, as any mood does. If you send them and then give an order that turns them back before they reach work, they have worked no part of the shift, so it still counts as a sick day.

There is no limit on sick days. A worker stays home on every shift that starts while they are too ill.

### Shift minigames {#career-minigames}

All 32 jobs across the 8 career paths have an optional shift minigame that can appear during an attended shift. A worker's first shift in a job starts a shift minigame offer near the middle of the shift, and later shifts in that job have a chance to offer one too. At most one offer is open for the household at any time, and each worker receives at most one offer per shift.

An offer appears in an offer card for 30 real-world seconds without pausing household time, alongside a prompt in that worker's [Career tab](ui-elements/#career-minigame-ui) (and the task's action button in the [dock](ui-elements/#household) if the offer card is hidden behind another panel on a phone while that worker is selected). Ignoring the card, choosing **Dismiss**, leaving the minigame early, or turning off **Offer Sims shift minigames** in [Options](ui-elements/#options) carries no penalty to pay, needs, mood, or weekly reviews.

Opening a shift minigame pauses household time until you finish or choose **Leave shift minigame** (or press Escape), then returns the clock to its previous speed. Finishing all steps, choosing **Leave shift minigame** (or pressing Escape), or letting the minigame timer run out keeps whatever bonus you already earned up to that job's shift limit ($12 to $40 depending on the job level). Any bonus earned is added directly to Funds right away and recorded in the [Log](ui-elements/#log) under Career.

:::illustration career-minigame-offer

:::illustration career-minigame-modal

## Bills {#bills}

The household pays four bills on the first day of each month: Rent, Electricity, Water and Transportation. A new household starts with enough money for its first month's bills. Each bill charges for the month that just ended. A month is seven days, so every month starts on a Monday.

- **Rent** has a base charge plus a charge for every floor tile of the lot: indoor tiles, inside a closed room, cost more than outdoor tiles. Building rooms on the yard or buying more land raises the rent from the next day.
- **Electricity** and **Water** have a base charge plus what the household used: each shower, bath, hand washing, flush, dish washing, use of the stove, television or radio, and every day a fridge, lamp, aquarium or pool stands on the lot.
- **Transportation** has a base charge plus a fare for each shift someone traveled to.

Bills are paid from Funds automatically and in order, oldest first: each waits until Funds cover it and every bill before it. A bill is never paid in part. A bill still unpaid after its grace period is overdue: it gains a late fee every day, up to a limit, and every housemate feels Behind on bills until it is paid. Nothing is shut off and nothing is taken away. To catch up, earn more, spend less or sell furniture. The [admin panel](ui-elements/#admin-panel) can also edit, pay, add or delete bills.

Read the Bills row below Funds for the amount to keep aside and the day it is due. While a bill is unpaid the row shows what is unpaid and its due day, and once a bill is overdue it shows the overdue total in red. Select the row to open the [Bills panel](ui-elements/#bills), which pauses the game.

:::numbers Bills
A month is {{number:bills.days_per_month}} days. An unpaid bill becomes overdue after {{number:bills.grace_days}} days, then gains a late fee of {{number:bills.late_fee_percent}}% of the bill each day, up to {{number:bills.late_fee_cap_percent}}% of the bill in total. Behind on bills lowers each housemate's mood by {{number:bills.overdue_mood}} points while any bill is overdue.
:::

## The house and Outside {#home-and-outside}

Confirmed walls and doorways define the home's rooms. Room names help you identify spaces and chore areas. Outside is one shared named area for the yard and other outdoor tiles, but distant people outdoors do not gain passive friendship merely because they share that name.

Doorways permit travel and daylight. Windows permit daylight while blocking travel. [Build](home-and-controls/#build) keeps edits in a draft. If the draft cuts off ground or makes people or objects unreachable, the game highlights the affected area and asks you to review it before confirming.

Floor grime comes from actual use on eligible flooring. Grass and street do not accumulate it. Surfaces can become dirty through use, and food preparation creates dishes and bin waste. These are household work rather than seasonal weather effects.

## Persistent neighbors and visitors {#neighborhood}

Six neighbors live in four nearby households outside your lot. Each neighbor keeps an individual name, career, work shift, personality, recurring habit, and directional feeling history toward your housemates and other neighbors. Their background schedules and locations update on the hour so someone working a day or night shift is away at their workplace while others are at home.

You can view every neighbor's current status under Neighbors in [People](ui-elements/#people), and invite neighbors over for a [dinner get-together](activities/#gatherings). While visiting your lot, guests arrive as live characters who can socialize, sit down, eat, and act out recurring personal habits. Visitors are kept separate from your household: they cannot be selected as your active person, do not share your household bank account beyond the host's meal prep, do not claim household beds, and do not take jobs or chores from your housemates. When a visit ends or a visitor's own work shift approaches, they walk off the lot and carry any updated friendships, habits, and memories back to their neighborhood household.

## Death and grief {#death}

With Sims can die if hunger or energy stays empty enabled in [Options](ui-elements/#options), prolonged deprivation can kill a housemate. New games enable this. A critical warning does not cancel your explicit orders, so cancel or replace a queue that keeps someone from food or sleep. When a housemate's hunger or energy has stayed empty long enough, a warning box appears above the dock; see [death warnings](ui-elements/#death-warnings). Colds and flu do not kill anyone; see [colds and flu](mood-and-personality/#illness).

Death removes the person from active household life and releases their work and claims. Their identity, family connections and survivors' feelings remain available in the household history. Orders naming a dead partner cannot continue.

Survivors can grieve a person they liked. Stronger positive feelings produce stronger and longer grief, which fades over game time. Hatred produces no grief and no happiness bonus. A later newcomer does not grieve household deaths that occurred before they joined.

## Coming soon: weather preferences and longer calendars {#coming-soon}

Sims will have preferences for warmer or cooler weather. Weather they enjoy will slightly improve their mood; weather they dislike will slightly lower it. These effects are not available yet.

More weather variation from month to month and year to year is also planned. The current calendar keeps seven-day seasons and has no months. There is no release date for these additions.
