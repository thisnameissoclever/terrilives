# UI elements

## Find the controls {#overview}

The user interface (UI) is the game's controls, menus and information panels. The world controls sit at the top left and the [Log](#log) button at the top right; the selected person and Household row sit in the bottom dock. Desktop can keep needs visible in that dock. On a phone, a selected person's needs are inside Sim details, then Overview. The separate down-chevron collapses the dock; the up-chevron expands it.

The paths below use the actual button and panel names. Desktop uses clicks and right-clicks; phone uses taps and long-presses. Scroll inside a panel when its content extends beyond the screen.

:::illustration overview

## Household and the selected person {#household}

Desktop: choose a name under Household in the bottom dock. Phone: use the Household name buttons along the bottom; expand the dock with the up-chevron if needed. Selecting a person changes the name, current activity, mood, satisfaction and all Sim details to that person's information.

Edit sits beside the selected name and opens that person's character draft. It is hidden without a selected person. Critical needs appear after the current activity and remain visible when the dock is collapsed. When the selected person is ill, Ill: cold or Ill: flu appears between the activity and the critical needs. While their open shift is a [sick day](the-world/#sick-days), Sick day appears after the Ill tag, or on its own once they have recovered, and it goes when the person works their first minute of the shift or when the shift ends, whichever comes first. While the selected person is in a [card game](activities/#card-games), View game appears at the end of the activity line to open the live card game panel. While a [get-together](activities/#gatherings) is scheduled or underway, View get-together appears on that line to open the live gathering card. When an active [shift minigame](the-world/#career-minigames) offer is hidden behind another panel on a phone while that worker is selected, that task's action button appears on that line to open it directly.

Household buttons show only names, plus marks that help you spot someone who needs attention. A thermometer after a name means that person is ill. Hovering over the name reads, for example, Bill has a cold, and selecting the person adds Ill: cold to the status line under their name. A red outline and a warning triangle mean that person will die if a need stays empty. A person who is ill and in danger shows both marks, and hovering reads, for example, Bill is in danger and has a cold. The marks are not buttons of their own: choose the name to select the person.

Click or tap empty floor to clear the selection. Hollow mood, life-satisfaction and need tracks mean no person is selected. On a phone, expand the dock to see the empty need tracks. Sim details and Queue require a selected person; Chores remains available for the household.

If the activity beside the selected name is clipped, hover over it, focus it with the keyboard, or click or tap it to read the full text. Escape or a press outside closes the popup. Reading it does not issue an order.

:::illustration household

:::illustration sick-day-dock

:::illustration dock-no-selection

### Death warnings {#death-warnings}

While Sims can die if hunger or energy stays empty is ticked in [Options](#options), a warning box appears above the dock when a housemate's hunger or energy has stayed empty long enough to put them in danger. With one person in danger it gives a full sentence, such as Bill's hunger is empty. They will die if it stays empty. With several it lists each person and the empty need, such as Bill: hunger, under the heading These Sims will die if a need stays empty. Each row is a button that selects that person; the selected person's own row is plain, and pressing a row moves keyboard focus to that person's name in the household buttons. A screen reader reads the warnings out when they change. A warning goes away when that need is no longer empty or when the setting is turned off.

The × button, named Close warnings, closes the box. It stays closed until the set of warnings changes, such as a second housemate coming into danger, and then it opens again. Whether it is closed is not saved with the game, so reloading the page or loading a save opens it again while the danger lasts. While it is closed and the selected person is in danger, the status line says Will die if hunger stays empty, with a warning triangle. The empty need is left out of Critical, since the box or this status already names it.

:::illustration household-warnings

## Clock, speed and camera {#clock-and-speed}

Read the top world panel for Funds, the Bills row and the three-line clock: day and weekday, time, then season and weather. The nearby speed controls pause or change the rate of play. These controls act on the whole household.

Drag the game view to pan. Use the mouse wheel on desktop or pinch on touch to zoom. In [Build mode](#build), the minus and plus buttons provide another way to zoom on both layouts. Weather follows game time, so Pause freezes it too. See [calendar and weather](the-world/#calendar).

### Bills {#bills}

The Bills row below Funds shows the amount to keep aside and the day the next bills are due, such as $425 due Day 8. While a bill is unpaid but within its grace period, it shows what is unpaid and the earliest unpaid bill's due day instead, such as $351 due Day 15. While a bill is overdue it shows the overdue total, late fees included, in red. Select it to open the Bills panel; the game pauses until you close it with Close or Escape. The row is unavailable in Build mode.

The Bills panel shows Funds, the amount to keep aside and whether Funds cover it, when unpaid bills still in their grace period become overdue, any overdue bills with their late fees, and the next bills with their amount so far and what each is expected to come to. Expand a bill to see its lines, such as the base charge, the tiles rented or each kind of use. Last month lists each bill and the day it was paid, or unpaid. How bills work repeats the rules. Payment is automatic, so the panel has no Pay button. See [bills](the-world/#bills).

### Player guide link {#player-guide}

Choose Player guide directly below Build and Options. The link remains available during Build. The guide opens in another tab. Options and Help also contain guide links. See [time controls](home-and-controls/#camera-and-speed).

:::illustration guide-shortcut

## Log {#log}

Choose Log at the top right to see what the household has done recently. Each line starts with the person it is about, such as Tim: Read a book or Bill: Annoyed by Tim's dishes. Illness lines read, for example, Casey: Caught the flu, Bill: Recovered from a cold, or Bill: No longer has a cold when an illness is ended by turning the setting off. The oldest line is at the top and the newest at the bottom; the list follows new lines while you are scrolled to the bottom. The Log does not pause the game and stays open while you play. Close or Escape closes it, and so does the Log button, except on a phone, where that button hides while the Log is open. Opening Options or Sim details closes the Log, and opening the Log closes them. On a phone, the open Log covers the screen down to the dock. The Log button is hidden in Build mode.

The filter buttons choose what the Log shows. Actions, Social and Career are on at first. Actions shows finished activities, chats and fights. Social shows chats, fights, activities shared with company, annoyances, deaths, colds and flu starting and ending, and how people felt about each other's chores and meals, so a missed chore that someone resents shows with the filters that start on. Chores adds the week's duties and the result of every chore, including chores done for someone else. Skills adds skill levels, and Career adds hiring, quitting and weekly reviews. **Details + mood** adds numbers to activity entries and shows meaningful mood rises and falls. A mood entry gives the person, how many mood points changed, their resulting mood, and the main reason. A continuous change, such as a nearby companion walking away, can update one entry as it happens. **Timestamps** puts the day and time first, such as D2, T08:15. Your filter choices last until the page reloads.

A worker kept home from a shift gets one line, written in the minute the shift starts and shown under the Career filter, such as Tim: Took a sick day with the flu. If the game cannot name the illness, the line reads Tim: Took a sick day.

:::illustration log

:::illustration log-illness

:::illustration sick-day-log

The Log shows the whole household. To follow one person, select them in the [Household](#household) row, then tick Only with their name, such as Only Tim, at the end of the filter row. The Log then shows only the lines that involve that person, either as the one who acted or as someone named in a shown part of the line. The checkbox follows the selected person and stays ticked until you untick it. With nobody selected, it is hidden and the Log shows everyone.

:::illustration log-only

The Log shows the newest 200 lines. Scroll to the top and choose Show earlier entries to add 200 more. It keeps a limited number of recent events, so the oldest events of a long session drop off. The Log is not saved: Load, New game and reloading the page empty it.

## Sim details and needs {#sim-details}

Desktop: select a person to see needs in the expanded dock, then choose Sim details for the fuller sheet. Phone: select a Household name, choose Sim details, then Overview to see all seven needs. Phone needs are not hidden inside Options.

Overview also shows mood reasons, Career, and Orders waiting. While the person is ill, their mood reasons include one illness line, such as Cold, day 3, at its worst, with its mood points. The line ends with getting worse, at its worst, or easing, and the first day of the illness is day 1. The current activity is in the dock beside the selected name, not in Overview. The Career information button opens the [review window](#career-review-window), which pauses the game. Close returns to the dock. Changing the selected housemate changes whose information the sheet describes.

:::illustration sim-needs

## Mood, habits and bed {#schedule}

Open Sim details, Overview, then Personality, habits, and bed. This disclosure gives personality and habit information, honesty, sleep timing, and the assigned sleeping place. The mood reasons are higher in Overview.

The dock's mood meter describes the present. Its Life satisfaction meter describes longer-term wellbeing; hover or keyboard-focus it for the exact score. A No assigned bed condition means missing permanent ownership rather than merely an occupied mattress. See [Energy](needs/#energy) and [mood](mood-and-personality/#mood).

:::illustration sim-personality

## Queue and orders {#activity-and-orders}

Choose Queue in the dock, or Sim details, then Queue. Queue new orders appends new instructions when enabled. Clear orders cancels the selected person's current player-directed commitment and all waiting orders. The preview shows as many waiting actions as fit; it does not truncate the actual queue.

With no player orders, Clear orders is disabled. To change the current activity, give that person a new instruction.

On desktop, Ctrl or Cmd while issuing an action also appends it. With Queue new orders off, new instructions go first while earlier waiting ones remain. The activity beside the selected name identifies the current stage; an order such as Cook dinner can contain several stages. See [order priority](home-and-controls/#orders).

:::illustration sim-queue

## People {#people}

Open Sim details, then People. Each row is the selected person's feeling toward another housemate, with its named relationship band and direction on the meter. Select the other person to inspect their reciprocal feeling.

Warm does not prove both people like one another. Family is separate from the opinion. [Relationships](relationships/#directional-feelings) explains what changes each direction.

Below household relationships, **Neighbors** lists persistent neighborhood residents along with their career and hours, current location and home street, recurring habit (when they have one), and either **Not yet met** or the selected housemate's current feeling label (**Warm**, **Friendly**, and so on) once they have met. Choose **Plan get-together** (or **View get-together** while a get-together is scheduled or live) from this header or from a visiting neighbor's card to open the gathering panel.

:::illustration sim-people

:::illustration people-neighbors

## Traits {#traits}

Open Sim details, then Traits. Each row names a trait and explains what it does. Capability rows show their matching skill; conditions show severity; disposition rows describe preference rather than a skill percentage.

Use Edit beside the selected name for changes. [Traits and conditions](mood-and-personality/#traits) explains why those rows behave differently.

:::illustration sim-conditions

## Skills {#skills}

Open Sim details, Overview, then Skills. This is a disclosure within Overview, not a separate top-level tab. Read Cooking, Fitness and Reading progress for the selected person.

Completed attempts add practice, including relevant failed attempts. Skills do not universally make every action faster or more rewarding. See [hobbies and skills](mood-and-personality/#hobbies-and-skills).

:::illustration sim-skills

## Likes and dislikes {#likes-and-dislikes}

Open Sim details, Overview, then Likes and dislikes. The first rows concern objects and surroundings. They are separate from the People panel's feelings about individuals.

After them come the subjects the person likes to talk about: Trains, Bicycling, Gardening, The weather and Work. Each reads from Loves to Hates, in the same words as the object rows. Work appears only for a housemate who has a job. Subjects shape what the person chooses to chat about, so a housemate who loves Trains brings them up more. You cannot change them. They decide only what a chat is about, and the usual rule for a disliked topic applies: a listener who dislikes the subject takes a small opinion penalty. See [conversations](relationships/#conversations).

An object being present and another person actively using it can have different effects. See [mess and nuisance](relationships/#mess-and-nuisance).

:::illustration sim-likes

## Career {#career}

Open Sim details, then Career. Sim details is the same width on every tab on a computer screen, so switching tabs does not resize it. The panel shows the job title with its path and level, a Go to work box, a facts grid, Score inputs, and the Reviews graph with its key. Below those are the assign, shift and job-search controls.

The facts grid lists Shift, Pay, Pay range at this level, This week, Last review and Promotion. This week reads as the shifts worked and their score so far, or No shifts yet. Last review reads as a score out of 100, or None yet. Promotion counts the good weeks in a row toward the next level, or says the person is at the top of the path.

### Go to work {#go-to-work}

The Go to work box tells you when the selected person's next shift starts or started, and its button sends them to work now. The button is available from {{number:tuning.go_to_work_window_ticks}} game minutes before the shift starts until the shift ends. The person stops what they are doing and leaves, even with low needs, and a sleeper gets up. A housemate who is reading puts their book down where they stand instead of carrying it back first. Anything queued for them is cancelled.

Arriving early is on time. The time before the shift starts is not paid, and it counts as no missed work. Arriving after the shift has started counts the minutes between the start and arrival as missed work. The same is true for a housemate who stayed home [sick](the-world/#sick-days) when the shift began: the button still sends them, and what they miss is counted from the start of the shift.

The button is unavailable when the shift is further away than that, when the person is already at work, on the way to work or on the way home, and when they have no shift in the next seven days. The box beside the button says why, in its first line or its note. If the person has no way out of the house to work, the command is refused with the message They cannot find a way out to work. See [work and pay](the-world/#careers).

:::illustration sick-day-career

While the person's open shift is a [sick day](the-world/#sick-days), the headline turns amber and reads, for example, Sick day until 14:00, with the flu: no pay and about 17 off the shift's score. Once the illness that kept them home has ended, whether they are now well or have caught a different one, the headline says they were too ill with the flu when the shift started instead. Under the headline, a Go to work line says when they would arrive if sent now and what that would pay and cost, for example arrives about 09:26, about $103 pay and about 14 off the shift's score for arriving late. These figures come from the game's estimate, and they leave out anything that might change on the way, such as a new order or a need running out. If they could not arrive before the shift ends, the box says so and the button is unavailable, with that sentence as its reason. Once the sick day has settled, a separate line below the box reads, for example, Last shift: sick day with the flu, with the base performance and how much the weekly review takes off. Sending the person turns the headline into an On the way to work line, and the shift stays a sick day if they would arrive after it ends.

### Score inputs {#score-inputs}

Score inputs shows current Fit, Trait fit, Social capacity and Skill mastery, plus mood from the last scored shift. Fit runs from -1 to 1; Trait fit is one part of Fit. Social capacity shows the person's capacity beside what the job needs. Skill mastery is neutral at 50%. Mood on the last shift reads No shift yet until a shift has been scored. Rows with a value say Helps, Hurts or No effect, so you can see which inputs are pulling a score up or down.

Scroll to Assign a career, then choose a path and Assign to put the person at its first level, or Quit to leave their job. Shift lists By chance first and then each shift the path's first level offers, with its days, hours and chance of being drawn; leave By chance to let the hire draw one, or pick a shift to hold it. For an employed person with more than one shift to choose from, Shift schedule shows their shift; choose another and select Change shift. Their old shift is still worked that day if it has not started yet, and the new shift, like a newly assigned job, starts on a day after the day their last shift ended; after a night shift that ends in the morning, that can be two days after the change. Changing shift resets the good weeks counted toward the next promotion. These actions are refused while at work or commuting. That person's automatic job-search setting is here. The household's automatic career-change setting is in Options. Reviews continue when autonomy is turned off. See [work and pay](the-world/#careers).

:::illustration sim-career

:::illustration career-shift

Scroll to Reviews for the graph of actual events. Hover over a week, or tap it on a phone, to see its score and what kind of week it was. With the graph focused, Left, Right, Home and End move between weeks.

:::illustration career-review

### Review window {#career-review-window}

The information button beside the job title opens the review window. The same button is beside the Career row in Overview. Opening the window pauses the game, and the window says so. Closing it with Close, Escape or a click outside it resumes the game at the speed you had chosen before. If the game was already paused, it stays paused, and the window says that too.

The window shows each recorded week's review score, with contributing job titles when those details are available. Filters chooses which score inputs appear as their own lines. Skill mastery, Mood on shifts, Missed work and Fit are on at first, and Trait fit and Social capacity are off. On the score graph you can hide the Good and poor lines and the Promotions and other events. A Key explains the point colors and event markers. Pay per shift is listed separately, under Also show, because pay does not affect the score. Show chooses Last 4 weeks, Last 12 weeks or All weeks, and a summary beside it gives the average and the number of good and poor weeks.

Hover over a week, or move through the weeks with Left, Right, Home and End, to see that week's score, its kind and the inputs behind it. On a phone, tap a week to open its details, and use Filters to open the filter list. A week with no recorded inputs reads not recorded. The current job record keeps up to {{number:tuning.career_input_history_weeks}} weeks with recorded inputs. Assigning a career starts a fresh record; quitting or dismissal removes it. An automatic career change preserves it.

For a week spanning jobs or pay rates, the details list the jobs and the base-pay range. The pay line uses the salary held immediately before the review; night premiums and deductions are separate. Some older saves lack the original base-pay detail.

Fit, Trait fit, Social capacity, Skill mastery, Mood on shifts and the jobs' social demands are averaged across scored shifts. Missed work adds up the missed minutes.

### Shift minigames {#career-minigame-ui}

When a [shift minigame](the-world/#career-minigames) offer arrives during a shift, an offer card opens at the top right on desktop (or just above the bottom dock on a phone) with a 30-second real-world countdown, the job's action button, and **Dismiss**. Household time keeps running unless you open the shift minigame. You can also open an active offer from the prompt inside the worker's Career tab, or from the same task action button beside the selected worker's status in the bottom dock if another panel on a phone hides the offer card. Offers hide while Build mode is open.

:::illustration career-minigame-offer

Opening the shift minigame opens a dialog window showing **Game paused** (pausing household time), instructions, a countdown timer, **Leave shift minigame**, the **Kept if you leave** bonus footer, and **Skip step** (or a task-specific label such as **Skip camera**) when the active task offers skipping. Completing the shift minigame, leaving with **Leave shift minigame**, pressing Escape, or letting time expire closes the dialog, restores your previous game speed, keeps any bonus already earned, and shows a brief result card with a **Close** button. After a bonus is earned, the worker's Career tab displays **Shift minigame bonus (paid to Funds)** until a newer shift bonus replaces it or the worker changes jobs.

:::illustration career-minigame-modal

## Chores {#chores}

Choose Chores in the bottom dock. The dialog pauses game time. Automatic weekly assignments enables or disables the board's assignment system. The weekly board shows each duty, owner, outcome and actual dirt. Do now sends the selected person to available work; select someone before using it.

New assignments favor housemates without jobs while weighing chore preferences and assigned workload. Starting or leaving a job by itself leaves the current assignments in place until the next weekly assignment. A duty can stay pending while its owner is busy or has an urgent need. Its owner is more likely to start it as midnight approaches.

:::illustration chores-board

Scroll within the dialog for the selected person's responsibility and chore preferences and Apply preferences. Open Recent daily outcomes below the assignments to inspect the history. Positive preferences mean enjoyment; negative ones mean dislike. These changes affect future daily decisions. Commitment history tracks follow-through separately.

The board's assignments do not make cleaning a personal Hygiene action. See [housework](activities/#housework) and [chore opinions](relationships/#chores).

:::illustration chores-profile

## Object and person menus {#object-menu}

Desktop: right-click a placed object or another person. Phone: long-press the target. With the game view focused, Enter opens the keyboard target's menu. A normal click or tap on an object issues its default action.

:::illustration object-menu

Actions appear in a list beside the object or person. Close, Escape or an outside press dismisses the menu. Select a person to enable actions that need one.

When the list is taller than the available space, scroll inside the menu. The menu shows **Scroll to see all actions** when there is room for the cue. Swipe up or down on the phone, or press Tab to bring each control into view.

The object type appears above the model name. Click or tap the name, or focus it and press Enter or Space, to open the description inside the menu. Activate the name again to fold it away.

:::illustration object-description

Enter build mode selects that exact object in Furniture, including objects without ordinary Sim actions. Bookcases offer automatic reading, buying, and selling. Buy book and Sell book show the quoted title and price when a book is available. Clean, idle dining tables offer Play cards, while tables carrying dirty dishes show Clean up until the dishes are cleared (grimy idle tables without dishes keep available table actions alongside chore cleanup); an active card-game table or any participating person offers View card game. Clear orders appears when the selected person has a player-directed commitment or waiting orders to cancel. Autonomous activity can continue after cancellation.

Person menus offer Chat and Fight, plus View card game while that person is playing cards, or View get-together on a visiting neighbor. Clicking or tapping a visiting neighbor directly also opens the live **Dinner at ...** panel without switching your selected housemate.

:::illustration person-menu

### Card game panel {#card-game-panel}

The floating card game panel opens from Play cards or View card game on a dining table, View card game on any participating housemate, or View game beside the active dock status. Opening or closing it does not pause household time. Choose Close or Escape to dismiss the panel while leaving an active game running, or choose End game to stop the session. During setup, choose a 1 to 3 game hour duration and companions whose schedules and chairs are free (companion choices cap at the dining table's free chairs, up to 4 total players, and busy-host notices name when a host must finish first or how many free chairs are ready). During play, inspect the Player and Hands won table with each participant marked **(seated)** or **(walking over)** while players gather at the table, friendship progress, or any witnesses and missed housemates after a cheat is caught. See [card games and cheating](relationships/#card-games).

:::illustration card-game

### Gatherings and Invite neighbors {#gathering-panel}

Select a living housemate to host, then choose **Plan get-together** in [People](#people) to open **Invite neighbors** without pausing household time. Select **Now** (which stays set to today even when the clock moves to a new hour) or an upcoming evening start hour, check any available neighbors (and any available sibling as an optional plus-one), verify the headcount breakdown and upfront $9-per-diner meal preparation bill, and choose **Pay and send invitations**. Both **Neighbors** and **Invite neighbors** show **More neighbors below** with a scrollbar whenever more neighbors sit below the visible fold. Neighbors with a shift conflict during the first three hours starting at the chosen start time or with unrecovered card-game cheat distrust toward the host show the reason in their row and stay disabled, while exhausted neighbors (Energy below 18) can be checked and decline after invitations are sent without adding to your bill.

Once invitations are sent, **Dinner at ...** shows **Starts tomorrow at {hh:mm}** (or **Starts at {hh:mm}** later today) with guests labeled **Invited** before travel begins, **On the way** while guests are traveling, each arrived guest's goal and acted habit once on the lot, and **Eating dinner together** once an arrived guest reaches their dinner spot (or immediately if already there), which stays shown after they finish eating. The active guest list shows **More guests below** with a scrollbar whenever more guests sit below the visible fold. Reopen it anytime from **View get-together** beside the dock status line, on a visiting guest, or in People. Choose **Greet** or **Introduce** to introduce one arrived guest and one unmet on-lot housemate at a time, **Call everyone to dinner** once per get-together after a guest arrives so free diners walk over to eat on free chairs or standing nearby without creating dirty dishes (showing **Dinner served for {n} diners.** afterward; when disabled, the panel notes whether the dinner has not started yet, no guest has arrived yet, the get-together is wrapping up, or a living household resident must be selected), **Cancel get-together** on a scheduled future-hour get-together before its start time with its 100% meal prep refund notice, or **End get-together** to stop an active or **Now** get-together early with no refund (even while guests are still **On the way**). See [get-togethers and neighbors](relationships/#gatherings).

:::illustration gathering-planner

:::illustration gathering

## Build mode and Furniture {#build}

Choose Build in the top world controls, or Enter build mode from an object menu. The household pauses. The Build dock replaces normal activity controls with a tool strip, status and Confirm/Cancel controls.

:::illustration build-furniture

Furniture selects a placed item. Choose a destination, use curved arrows to rotate, and Place. Colour changes its appearance. Sell shows its payout. A nearby Cancel clears the selection. The bottom Confirm keeps the batch and exits Build; bottom Cancel discards the batch and exits Build. Exit build leaves, asking about an unconfirmed draft when needed. See [Build rules](home-and-controls/#build).

:::illustration build-placement

Selecting a bookcase also shows its Books count and **Buy book** and **Sell book** controls; scroll the Furniture panel to reach them. Those controls change the books, while the furniture's **Sell** control sells the bookcase itself. Book choices are automatic; see [books and reading](activities/#reading).

## Buy {#buy}

Choose Build, then Buy. Use the catalogue's visible filters to find a type and model, choose it, set a destination and turn the preview, then Buy. Its price comes from Funds; unaffordable items are disabled.

:::illustration build-buy

The catalog can scroll while the placement controls remain available. Back to catalog returns from the purchase preview to the product list, keeping its filters and position. Scroll the Buy panel for product options. An item must still satisfy placement rules. A purchased decoration does not gain a use action just because it costs money. See [furniture](home-and-controls/#furniture).

:::illustration buy-details

## Walls and Windows {#walls}

Choose Build, then Walls, then select an edge between tiles, or a second edge in the same row to select a run. The actions beside the selection offer wall, doorway, removal and window choices. Low and Full height set how tall walls are drawn while you build. Windows is reached from a selected wall edge; it is not a separate tool in the main Build strip. Choose Windows, select a model, then choose Place Window or Replace window for an existing window.

:::illustration build-walls

The status explains refusals. A window must fit entirely within a solid wall. Windows block travel while admitting daylight. Doorways allow travel. Changes remain in the Build draft until Confirm. See [walls and floors](home-and-controls/#walls-and-floors).

:::illustration build-windows

## Floors {#floors}

Choose Build, then Floors, then select a tile, or two opposite corner tiles for a rectangle. Choose a covering beside it to apply that covering within the draft. Remove clears the covering and replaces an underlying indoor floor with grass; underlying grass and street stay unchanged. Selecting a tile alone does not apply a covering. Confirm at the bottom keeps the batch and exits Build.

Missing materials show a spinner beside the floor actions while the edit waits. If loading fails, choose **Retry** or another covering. Retry continues the waiting edit if the selected tiles and draft still match. Changing either, choosing another covering, leaving Floors or loading another household cancels the waiting edit. With no tile selected, material recovery appears in the game view and leaves the floor unchanged.

:::illustration floor-actions

:::illustration floor-retry

## Rooms {#rooms}

Choose Build, then Rooms. Select rooms lets you click a floor or choose a room from the list, then change its name. Build room changes to rectangle construction using opposite corners and an optional doorway.

:::illustration build-rooms

Room names remain pending across tool changes. Enter in the name field does not confirm them. A boundary change may open a room review at Confirm. Back to build preserves the draft and current tool, including Walls when a switch to Land opened the review. See [rooms and land](home-and-controls/#rooms-and-land).

:::illustration room-review

## Land {#land}

Choose Build, then Land. With pending changes, Switch to Land? offers Confirm changes, Discard changes or Keep building. Confirm changes keeps the current batch and opens a fresh Land batch; Discard changes undoes it and opens a fresh Land batch. Keep building preserves the current tool and draft.

Choose Behind the house, Left side or Right side and inspect dimensions, price and remaining Funds. **Buy land** opens a separate land-purchase confirmation. Choose **Buy** there to add it to the draft; the bottom Build **Confirm** keeps it and exits Build. Read the status when an expansion is unavailable.
:::illustration build-land

## Options {#options}

Choose Options in the top world controls. The panel contains the game version, Close Options, Light, the death checkbox, the colds and flu checkbox, automatic career changes, the optional shift minigames checkbox, sound controls, New housemate, Save, Load, Export save, Import save, New game, Report bug, Help, Player guide, and Changelog. Player guide opens these longer instructions in a new tab, or a new window in the installed game.

Report bug opens an email draft to Tim with the game version, recorded error and newest logs that fit. Review the draft and describe the problem before sending it. To copy or download the larger retained report, open [Startup report](https://natural-causes.life/startup-report.html) in the same browser. In the installed game, that link opens the website's report, which holds none of the installed game's details. See [loading failures](start-here/#loading-failure).

The checkbox named Sims can catch colds and flu, below the death checkbox, lets housemates fall ill. Untick it to end every current illness and stop new ones. Like the death checkbox, it is disabled in Build mode. Offer Sims shift minigames (also disabled in Build mode) controls whether shift minigame offers appear during work shifts; untick it to stop future offers and close any pending offer without affecting pay, mood, or weekly reviews. Light: auto follows the clock; Light: flat removes the changing light cycle. Sound mutes all sound. Effects changes the overall effects mix; Voices adjusts conversations within that mix. Opening Options does not pause the household. Escape, Close Options, or a press outside closes it.

Queue new orders and Clear orders are in the selected person's Queue panel, not in Options. Automatic job search belongs to each person's Career panel. See [Options and accessibility](home-and-controls/#options).

:::illustration options

## Admin panel {#admin-panel}

The admin panel lets you change the household directly: needs, feelings, funds, bills and more. It is marked Cheat, but the game does not record that you used it.

Desktop: press the ~ key (Shift with the key left of 1). Touch screen: hold the bottom corner tile of the lot, the one lowest on the screen, for half a second. A quick tap there still selects what is on it, and dragging still pans. The hold always opens the panel on that tile, so to open the menu of something standing on it, hold another tile it covers. The panel does not open in [Build mode](#build); leave Build first. While the panel is open, Build is unavailable.

The game pauses while the panel is open. The panel says so, and says which speed returns when you close it. Close, Escape or ~ closes it and restores the speed you had before. If the game was already paused, it stays paused.

The panel has three tabs. Housemate and Relationships act on the housemate named in the picker under the tabs; the picker starts on your selected person. Household acts on the whole household.

- **Housemate** sets needs, life satisfaction, likes and dislikes, skills and traits, and the job, shift, pay, job satisfaction and good or poor weeks in a row, and turns Job search on or off. It clears repetition and ends timed moodlets such as Promoted or Had a fight. Mood is shown but cannot be set, because it follows from everything else. Give the flu, beside the Fill button in the Needs section, starts a flu for the chosen housemate at the beginning of its course. A housemate who already has an illness has that illness end first. The button is unavailable while Sims can catch colds and flu is off in [Options](#options), and a note beside it says Illness is off in Options. Changing a need leaves the mood it has already built up as it is; the new level adds to or takes from Mood from needs from then on.
- **Relationships** sets how the chosen person feels about each other housemate, sets one or all of those feelings to 0, or has them start a fight. The fight begins when the game resumes.
- **Household** sets Funds, edits, pays, adds or deletes bills, removes late fees and marks bills paid, and skips ahead.

:::illustration admin-housemate

:::illustration admin-relationships

:::illustration admin-household

On a phone, the Housemate tab starts with Mood and moodlets, Repetition, Likes and dislikes, Skills, Traits and Career folded, each with a short summary beside its heading where there is one. Tap a heading to open or close it. On a larger screen they are always open.

Sliders apply when you let go. The number box beside each slider applies when you leave it or press Enter. A change the game refuses leaves everything as it was and says why on the line below the controls, such as Four traits at most. Remove one first.

Undo steps back one change at a time through everything you changed since you opened the panel. Its label names the change it will undo. Closing the panel clears Undo.

Skip ahead by a number of hours, then choose Skip. The game runs through those hours quickly while you watch, and housemates live them as usual. Stop or Escape ends it early. It also ends if a housemate dies. Skipping cannot be undone and it clears Undo.

Changes are part of the game, so Save keeps them. See [Save and Load](#saves).

## Save and Load confirmations {#saves}

Choose Options, then Save to write the local household slot. Options, then Load opens confirmation before replacing progress. Options, then New game opens a separate confirmation before deleting the local save and starting again.

After Save, wait for Game saved. The status reports the result; read it before assuming the write or load succeeded. On the website, the household slot belongs to this browser and site; the installed game keeps it in a file on your computer. See [saving](home-and-controls/#saves) and [the installed game](home-and-controls/#installed-saves).

Choose **Load game** to restore the save. **Keep playing** dismisses the confirmation without replacing the household.

:::illustration load-confirm

Choose **Start over** to confirm a new game. **Keep playing** also dismisses this confirmation without replacing the household.

:::illustration new-game-confirm

Options, then Export save downloads the current household as a file and, on the website, opens instructions for recovering a save from the old website. In the installed game, Export save asks where to save the file and opens no instructions. Follow the recovery link in the same browser, profile, and device where you played. Close the instructions with Close or Escape. Options, then Import save opens a file picker; after you choose a save file, a confirmation appears before the running game and its saved game are replaced. Choose **Import game** to replace them. **Keep playing** dismisses the confirmation without changing anything. See [moving a save](home-and-controls/#export-import).

:::illustration import-confirm

## Help and the full guide {#help}

Choose Options, then Help. The short reference groups Build & place, People & actions, Company & chores, Camera, Options & saves, Full player guide and Shortcuts. Expand the relevant heading and scroll within the dialog. Choose **Got it** to return to the game.

Open the full player guide for activity effects, relationship causes and the screenshots on this page. The guide can be read without running the game. Changelog is a separate update-history destination.

:::illustration help

## Character creator {#creator}

### New housemate and Edit {#new-housemate}

Exit Build before adding or editing a housemate; New housemate and Edit are disabled while Build is active. Choose Options, then New housemate, or select a living person and choose Edit beside their name. The creator initially opens Appearance. Its section navigation offers Identity, Appearance, Personality, Needs & habits, Interests & skills, Household and Review.

On desktop the preview sits beside the controls. On a phone use Show preview to reveal it, then scroll within the creator for the controls below the portrait. Turn changes the preview direction; Animation selects a sample; Pause or Play controls that preview. These preview controls do not advance household life.

:::illustration creator-preview-controls

Randomize respects locks. Reset section restores the current page's defaults; Undo restores the previous operation. **Continue** moves through pages without applying the character early. Cancel discards the draft. See [adding and editing people](home-and-controls/#housemates).

### Identity {#creator-identity}

Identity edits the name and identity fields.

:::illustration creator-identity

### Appearance {#creator-appearance}

Appearance groups Colors, Body, Style, Face and Details. Open a group to reach its controls.

:::illustration creator-appearance

### Personality {#creator-personality}

Personality combines temperament and traits. Open Conditions to reach those settings.

:::illustration creator-personality

### Needs and habits {#creator-needs}

Needs & habits contains need rates and sleep habits. Open Presets, Advanced need rates or Activity preferences for their controls.

:::illustration creator-needs

### Interests and skills {#creator-interests}

Interests & skills covers preferences, hobbies and skills. Open Skills to adjust skill values.

:::illustration creator-interests

### Household {#creator-household}

Household sets family ties. These are separate from each person's feelings toward the other housemates.

:::illustration creator-household

### Review and apply {#creator-review}

Review shows the assembled draft. Expand a section to inspect its settings or choose **Move in** to add a new housemate. In **Edit housemate**, choose **Save** from any tab to apply the whole draft, including edits made on other tabs. If an appearance change takes time to prepare, the game applies the draft as soon as it is ready. Cancel discards the draft.

:::illustration creator-review

:::illustration edit-housemate-save

## Work-conflict confirmation {#work-confirmation}

Give a new order that conflicts with a person's work due or underway. A paused dialog names every affected person, the remaining shift time, and pay/performance consequences. The sick-day form below leaves out the remaining shift time. Proceed sends the instruction; Cancel sends nothing and preserves the queues and attendance. It can cover both participants in a conversation.

For a person whose open shift is a [sick day](the-world/#sick-days), the dialog also says what Proceed costs. This form appears only when Go to work has already sent the sick worker, because a new order for a worker kept home does not open the dialog. It names the illness and says the shift stays a sick day, with no pay and about a number of points off the shift's score. Cancel says that the person keeps going to work and when they would arrive, with the pay and score cost of arriving late. If the illness that kept them home has ended, Proceed says they were too ill with that illness when the shift started instead.

Older accepted orders can already delay work without another prompt. Your order retains priority even through critical needs. See [orders and attendance](home-and-controls/#orders).

:::illustration work-conflict
