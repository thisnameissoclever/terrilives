import { describeRelationship } from './people-panel.js';
import { formatTimeOfDay } from './game-hud.js';
import type {
  CardCompanionOption,
  CardDeclineReason,
  CardGameSessionView,
  CardGameSetupView,
  CheatMethod,
} from '../card-games/codec.js';

export type CardGamePanelMode = 'closed' | 'setup' | 'starting' | 'live' | 'caught';

export function formatGameClock(tick: number, dayTicks: number): string {
  const safeDay = Math.max(1, Math.floor(dayTicks));
  const tickInDay = ((Math.floor(tick) % safeDay) + safeDay) % safeDay;
  return formatTimeOfDay(tickInDay, safeDay);
}

export function formatDurationLabel(ticks: number, dayTicks: number): string {
  const hours = Math.max(1, Math.round((ticks * 24) / Math.max(1, dayTicks)));
  return hours === 1 ? '1 hour' : `${hours} hours`;
}

export function formatDeclineReason(reason: CardDeclineReason | null, dayTicks: number): string | null {
  if (!reason) return null;
  switch (reason.kind) {
    case 'at-work':
      return 'At work right now';
    case 'shift-too-soon':
      return `Shift starts at ${formatGameClock(reason.nextShiftTick, dayTicks)}`;
    case 'already-playing':
      return 'Already playing cards';
    case 'asleep':
      return 'Asleep';
    case 'urgent-need':
      return 'Needs care or rest first';
    case 'busy':
      return 'Busy right now';
    case 'refused-cheat':
      return 'Refuses to play after catching them cheating';
    case 'no-seat':
      return 'Not enough free chairs at this table';
    case 'table-busy':
      return 'This table is already in use';
    case 'invalid-duration':
      return 'Choose 1, 2, or 3 hours';
    case 'invalid-count':
      return 'Select between 1 and 3 companions';
  }
}

export function cheatMethodSummary(cheaterName: string, method: CheatMethod): string {
  switch (method) {
    case 'extra-card-in-sleeve':
      return `${cheaterName} slipped an extra card from a sleeve.`;
    case 'marked-card':
      return `${cheaterName} marked a card with a fingernail.`;
    case 'palmed-card':
      return `${cheaterName} palmed a card from the discard pile.`;
  }
}

export interface CardGameSetupCompanionModel {
  readonly entity: number;
  readonly simId: number;
  readonly name: string;
  readonly checked: boolean;
  readonly disabled: boolean;
  readonly note: string;
}

export interface CardGameSetupModel {
  readonly kind: 'setup';
  readonly table: number;
  readonly host: number;
  readonly hostReason: string | null;
  readonly durations: readonly { readonly ticks: number; readonly label: string; readonly selected: boolean }[];
  readonly companions: readonly CardGameSetupCompanionModel[];
  readonly seatSummary: string;
  readonly inviteLabel: string;
  readonly canStart: boolean;
}

export interface CardGameLiveTally {
  readonly simId: number;
  readonly entity: number;
  readonly name: string;
  readonly handsWon: number;
  readonly seated: boolean;
}

export interface CardGameLiveModel {
  readonly kind: 'live';
  readonly sessionId: bigint;
  readonly table: number;
  readonly autonomousLabel: string | null;
  readonly statusLine: string;
  readonly lastHandLabel: string;
  readonly tallies: readonly CardGameLiveTally[];
  readonly warmthSummary: string;
}

export interface CardGameWitnessCard {
  readonly simId: number;
  readonly entity: number;
  readonly name: string;
  readonly beforeLabel: string;
  readonly afterLabel: string;
  readonly beforeTone: string;
  readonly afterTone: string;
  readonly refusalNote: string;
}

export interface CardGameMissedCard {
  readonly simId: number;
  readonly name: string;
  readonly summary: string;
}

export interface CardGameCaughtModel {
  readonly kind: 'caught';
  readonly sessionId: bigint;
  readonly table: number;
  readonly subtitle: string;
  readonly methodLine: string;
  readonly witnesses: readonly CardGameWitnessCard[];
  readonly missed: readonly CardGameMissedCard[];
  readonly inspectWitnessEntity: number | null;
  readonly inspectWitnessLabel: string | null;
}

export type CardGamePanelViewModel = CardGameSetupModel | CardGameLiveModel | CardGameCaughtModel;

function companionNote(option: CardCompanionOption, dayTicks: number): string {
  const decline = formatDeclineReason(option.reason, dayTicks);
  if (decline) return decline;
  if (option.nextShiftTick !== null) {
    return `Free until shift at ${formatGameClock(option.nextShiftTick, dayTicks)}`;
  }
  return 'Available';
}

export function buildSetupModel(
  setup: CardGameSetupView,
  selectedGuests: ReadonlySet<number>,
  durationTicks: number,
  nowTick: number,
  dayTicks: number,
  hostName?: string | null,
): CardGameSetupModel {
  const safeDay = Math.max(1, dayTicks);
  const validDuration = setup.validDurations.includes(durationTicks)
    ? durationTicks
    : (setup.validDurations[0] ?? Math.max(1, Math.floor(safeDay / 24)));
  const maxPlayers = Math.min(4, setup.freeChairs);
  const maxGuests = Math.max(0, maxPlayers - 1);
  const seatWord = maxPlayers === 1 ? 'seat' : 'seats';
  const hostBlocked = setup.hostReason !== null;
  const isTableWideReason = setup.hostReason?.kind === 'no-seat' || setup.hostReason?.kind === 'table-busy';
  const hostPersonallyBlocked = hostBlocked && !isTableWideReason;
  const noTableSeats = setup.hostReason?.kind === 'no-seat' || (!hostPersonallyBlocked && setup.freeChairs < 2);
  const companions = setup.companions.map((option) => {
    const checked = !hostBlocked && option.available && selectedGuests.has(option.entity);
    const atCap = !hostBlocked && !checked && maxGuests > 0 && selectedGuests.size >= maxGuests;
    const note = !option.available
      ? companionNote(option, safeDay)
      : hostPersonallyBlocked
        ? (option.nextShiftTick === null ? 'Available once host is free' : companionNote(option, safeDay))
        : noTableSeats
          ? 'Not enough free chairs'
          : setup.hostReason?.kind === 'table-busy'
            ? companionNote(option, safeDay)
            : atCap
              ? `Table full (${maxPlayers} ${seatWord})`
              : companionNote(option, safeDay);
    return {
      entity: option.entity,
      simId: option.simId,
      name: option.name,
      checked,
      disabled: hostBlocked || !option.available || noTableSeats || atCap,
      note,
    };
  });
  const chosenNames = companions.filter((c) => c.checked).map((c) => c.name);
  const seatedCount = 1 + chosenNames.length;
  const hostPrefix = hostName ? `Host: ${hostName} · ` : '';
  const endClock = formatGameClock(nowTick + validDuration, safeDay);
  const seatStatus = chosenNames.length === 0
    ? `Select at least 1 player (${maxPlayers} ${seatWord})`
    : `${seatedCount} of ${maxPlayers} ${seatWord}`;
  const rawHostReason = formatDeclineReason(setup.hostReason, safeDay);
  const hostReason = rawHostReason && hostName && !isTableWideReason
    ? `Host ${hostName}: ${rawHostReason}`
    : rawHostReason;
  const seatSummary = setup.hostReason?.kind === 'no-seat' || (!hostBlocked && setup.freeChairs < 2)
    ? setup.freeChairs === 1
      ? '1 free dining chair here; at least 2 are needed.'
      : 'At least two free dining chairs are needed at this table.'
    : setup.hostReason?.kind === 'table-busy'
      ? 'A card game is already active at this table.'
      : hostBlocked
        ? setup.freeChairs < 2
          ? `${setup.freeChairs} free ${setup.freeChairs === 1 ? 'chair' : 'chairs'} right now (at least 2 needed).`
          : `${maxPlayers} ${seatWord} ready once ${hostName || 'the host'} is free.`
        : `${hostPrefix}${seatStatus} · Ends by ${endClock}`;

  return {
    kind: 'setup',
    table: setup.table,
    host: setup.host,
    hostReason,
    durations: setup.validDurations.map((ticks) => ({
      ticks,
      label: formatDurationLabel(ticks, safeDay),
      selected: ticks === validDuration,
    })),
    companions,
    seatSummary,
    inviteLabel: 'Invite to play',
    canStart: !hostBlocked && chosenNames.length >= 1 && setup.freeChairs >= 2,
  };
}

export function buildSessionModel(
  session: CardGameSessionView,
  dayTicks: number,
  missedFeelings?: ReadonlyMap<number, number>,
): CardGameLiveModel | CardGameCaughtModel {
  const safeDay = Math.max(1, dayTicks);
  const endClock = formatGameClock(session.endTick, safeDay);
  const cheat = session.resolvedCheat;
  if (cheat && cheat.witnesses.length > 0) {
    const witnesses: CardGameWitnessCard[] = cheat.witnesses.map((witness) => {
      const before = describeRelationship(witness.beforeFeeling);
      const after = describeRelationship(witness.afterFeeling);
      return {
        simId: witness.simId,
        entity: witness.entity,
        name: witness.name,
        beforeLabel: before.label,
        afterLabel: after.label,
        beforeTone: before.tone,
        afterTone: after.tone,
        refusalNote: witness.afterFeeling < 0.1
          ? `Refuses another game with ${cheat.cheaterName} for now.`
          : 'Lost trust, though still willing to play again.',
      };
    });
    const missed: CardGameMissedCard[] = cheat.missed.map((person) => {
      const feeling = missedFeelings?.get(person.simId);
      const summary = feeling === undefined
        ? 'Missed it.'
        : `Missed it. Still ${describeRelationship(feeling).label}.`;
      return {
        simId: person.simId,
        name: person.name,
        summary,
      };
    });
    const lead = witnesses[0] ?? null;
    return {
      kind: 'caught',
      sessionId: session.sessionId,
      table: session.table,
      subtitle: `Hand ${cheat.handNumber} at ${formatGameClock(cheat.tick, safeDay)} · Game continues until ${endClock}`,
      methodLine: cheatMethodSummary(cheat.cheaterName, cheat.method),
      witnesses,
      missed,
      inspectWitnessEntity: lead ? lead.entity : null,
      inspectWitnessLabel: lead ? `See ${lead.name}'s relationships` : null,
    };
  }

  const statusLine = session.phase === 'gathering'
    ? `Waiting for everyone to sit down · Ends by ${endClock}`
    : `Hand ${Math.max(1, session.handNumber)} · Ends by ${endClock}`;
  const nameBySim = new Map(session.participants.map((p) => [p.simId, p.name]));
  const lastWinner = session.lastWinnerSimId !== null ? nameBySim.get(session.lastWinnerSimId) ?? null : null;
  let lastHandLabel = '';
  if (session.phase === 'playing') {
    lastHandLabel = lastWinner
      ? `${lastWinner} won hand ${session.handNumber}`
      : 'Playing the opening hand';
  }
  const totalWarmthMilli = session.participants.reduce((sum, p) => sum + p.friendshipGainedMilli, 0);
  const warmthSummary = totalWarmthMilli > 0
    ? 'Friendships are warming around the table.'
    : 'Playing together slowly warms friendships.';

  return {
    kind: 'live',
    sessionId: session.sessionId,
    table: session.table,
    autonomousLabel: session.autonomous ? 'Playing on their own' : null,
    statusLine,
    lastHandLabel,
    tallies: session.participants.map((p) => ({
      simId: p.simId,
      entity: p.entity,
      name: p.name,
      handsWon: p.handsWon,
      seated: p.seated,
    })),
    warmthSummary,
  };
}
