// Hands that were played: the moments of a replay, and what the solver says about the decisions in them.
import { advise, gradeOf, type Advice, type Grade, type Situation } from './advice';
import { HANDS, RANKS, positionLabels, splitCards } from './poker';
import { actionsOf } from './roker/node';
import type { Act, JudgedDecision, PlayedAction, PlayedHand, Review } from './roker/wire';
import type { NodeResponse } from './types';

/** Nobody is asked about these. */
const isForced = (act: Act): boolean => act === 'ante' || act === 'sb' || act === 'bb';

/** Cards on the table on a street. */
const cardsOn = (hand: PlayedHand, street: number): string[] => splitCards(hand.board).slice(0, street && street + 2);

/** The table at some point of a hand. Lists are by player. */
export interface Moment {
  street: number;
  board: string[];
  pot: number; // with the bets
  stacks: number[];
  bets: number[]; // on this street
  folded: boolean[]; // or not dealt in
  next: number | null; // what happens then: a place in the list of actions. null: cards are dealt, or it is over
  over: boolean; // hands are open and the pot is paid out
}

/** Players who were dealt in. */
export const dealtIn = (hand: PlayedHand): boolean[] => hand.players.map((_, p) => hand.actions.some((a) => a.player === p));

/** The whole hand, one step after the other: every action, every street, and how it ends. */
export function moments(hand: PlayedHand): Moment[] {
  const none = hand.players.map(() => 0), dealt = dealtIn(hand);
  let now: Moment = { street: 0, board: [], pot: 0, stacks: hand.players.map((p) => p.stack), bets: none, folded: dealt.map((x) => !x), next: null, over: false };
  const pay = (a: PlayedAction) => {
    const add = (xs: number[], x: number) => xs.map((y, p) => (p === a.player ? y + x : y));
    now = {
      ...now, pot: now.pot + a.chips, stacks: add(now.stacks, -a.chips), bets: a.act === 'ante' ? now.bets : add(now.bets, a.chips),
      folded: a.act === 'fold' ? now.folded.map((f, p) => f || p === a.player) : now.folded,
    };
  };
  hand.actions.filter((a) => isForced(a.act)).forEach(pay);
  const out: Moment[] = [];
  const deal = (street: number) => {
    out.push(now);
    now = { ...now, street, board: cardsOn(hand, street), bets: none };
  };
  hand.actions.forEach((a, i) => {
    if (isForced(a.act)) return;
    while (now.street < a.street) deal(now.street + 1);
    out.push({ ...now, next: i });
    pay(a);
  });
  // Nobody can bet any more, but there are cards to come.
  while (now.street < 3 && cardsOn(hand, now.street + 1).length === now.street + 3) deal(now.street + 1);
  out.push(now);
  out.push({ ...now, bets: none, stacks: now.stacks.map((s, p) => s + hand.players[p].won), over: true });
  return out;
}

/** What a player did, in words that go after a name. `amount` writes a number of chips. */
export function did(a: PlayedAction, amount: (chips: number) => string, you = false): string {
  const say = (word: string) => (you ? word : `${word}s`);
  switch (a.act) {
    case 'fold': return say('fold');
    case 'check': return say('check');
    case 'call': return `${say('call')} ${amount(a.chips)}${a.allIn ? ', all-in' : ''}`;
    case 'bet': return a.allIn ? `${you ? 'go' : 'goes'} all-in for ${amount(a.to)}` : `${say('bet')} ${amount(a.to)}`;
    case 'raise': return a.allIn ? `${you ? 'go' : 'goes'} all-in for ${amount(a.to)}` : `${say('raise')} to ${amount(a.to)}`;
    case 'ante': return `${say('post')} the ante`;
    default: return `${say('post')} the ${a.act === 'sb' ? 'small' : 'big'} blind`;
  }
}

/** The position of a player, by name. */
export const positionOf = (hand: PlayedHand, player: number | null): string => {
  const at = player === null ? -1 : (hand.order?.seats.indexOf(player) ?? -1);
  return at < 0 ? '' : hand.order!.names[at];
};

/** What the hero decided: places in the list of actions. */
export const decisionsOf = (hand: PlayedHand): number[] => hand.actions.flatMap((a, i) => (a.player === hand.hero && !isForced(a.act) ? [i] : []));

/** The place in the grid of two cards such as "KsAs". */
export function classOf(cards: string): number {
  const [[a, s], [b, t]] = splitCards(cards).sort((x, y) => RANKS.indexOf(x[0]) - RANKS.indexOf(y[0]));
  return HANDS.indexOf(a === b ? a + b : a + b + (s === t ? 's' : 'o'));
}

// ---- What the solver says ----

/** A decision together with what was best there. */
export interface Judgement {
  solve: string;
  path: string[]; // to the decision in that solve
  decision: JudgedDecision;
  situation: Situation;
  advice: Advice | null; // null if the solver has no numbers for this hand
  grade: Grade | null;
  lost: number; // in big blinds, compared with the best action; 0 for those that are as good
}

/**
 * How much two solves of the same decision can differ, as a share of the pot. Random deals find that out only so
 * well in a few seconds, and nobody wants to hear of mistakes that were none.
 */
const DOUBT = { sampling: 0.04, exact: 0.015 };

function judge(review: Review, decision: JudgedDecision): Judgement {
  const { options, played, street, pot, error, share } = decision;
  const evs = options.map((o) => o.ev ?? null);
  const doubt = pot * (review.engine === 'sampling' ? DOUBT.sampling : DOUBT.exact);
  const situation: Situation = {
    street, pot, perBb: 1, unit: 'bb', evError: Math.max(error, doubt), actions: actionsOf(options, Infinity, pot, 0),
    combos: [{ combo: '', cls: 0, weight: 1, freqs: [], evs: null, ev: null }],
  };
  const advice = evs.every((e) => e !== null) ? advise(situation, { freqs: options.map((o) => o.frequency), evs, weight: share }) : null;
  const grade = advice && gradeOf(advice, played, situation);
  return {
    solve: review.name, path: review.judged!.steps.slice(0, decision.step).map((s) => String(s.action)),
    decision, situation, advice, grade, lost: advice && grade !== 'best' && grade !== 'fine' ? advice.costs[played] : 0,
  };
}

const byStreet = (reviews: Review[]): Review[] => [...reviews].sort((a, b) => a.street - b.street);

/** All decisions that were judged so far, in the order they were made. */
export const judgements = (reviews: Review[]): Judgement[] =>
  byStreet(reviews).flatMap((r) => (r.judged?.decisions ?? []).map((d) => judge(r, d)));

/** What the solver says about each decision of the hero, null where it has not said anything yet. */
export function judged(hand: PlayedHand, reviews: Review[]): (Judgement | null)[] {
  const decisions = decisionsOf(hand);
  return decisions.map((i, k) => {
    const { street } = hand.actions[i];
    const before = decisions.slice(0, k).filter((j) => hand.actions[j].street === street).length;
    const review = reviews.find((r) => r.street === street), decision = review?.judged?.decisions[before];
    return decision ? judge(review!, decision) : null;
  });
}

export const WORST: Grade[] = ['best', 'fine', 'small', 'mistake', 'big'];

export interface Total {
  state: 'none' | 'waiting' | 'working' | 'done' | 'failed';
  count: number; // decisions that were judged
  worst: Grade | null;
  lost: number; // in big blinds, all decisions together
  problem: string;
}

/** How a hand was played, all in all. `decisions`: how many there were. */
export function total(reviews: Review[], decisions: number): Total {
  const all = judgements(reviews), jobs = reviews.flatMap((r) => (r.job ? [r.job] : []));
  const problem = reviews.find((r) => r.error)?.error ?? '';
  const worst = all.reduce((w, j) => Math.max(w, j.grade ? WORST.indexOf(j.grade) : -1), -1);
  return {
    state: !reviews.length ? 'none' : jobs.some((j) => j.phase !== 'queued') ? 'working' : jobs.length ? 'waiting' : problem || all.length < decisions ? 'failed' : 'done',
    count: all.length, worst: worst < 0 ? null : WORST[worst], lost: all.reduce((s, j) => s + j.lost, 0), problem,
  };
}

/** Real players in the order in which a solve of a street has them. */
function playersOf(hand: PlayedHand, street: number): (number | null)[] {
  const seats = hand.order?.seats.slice(hand.gone) ?? [], n = seats.length;
  if (street === 0) return seats;
  const out = (p: number | null) => p === null || hand.actions.some((a) => a.player === p && a.act === 'fold' && a.street < street);
  return (n === 2 ? [1, 0] : [n - 2, n - 1, ...Array(n - 2).keys()]).map((i) => seats[i]).filter((p) => !out(p));
}

/** The way to any action of the hand in the solve of its street, or null if that does not have it. */
export function pathTo(hand: PlayedHand, review: Review, action: number): string[] | null {
  const steps = review.judged?.steps ?? [], players = playersOf(hand, review.street);
  let real = hand.actions.flatMap((a, i) => (!isForced(a.act) && a.street === review.street ? [i] : []));
  if (review.street === 0) real = real.slice(hand.gone);
  let j = 0;
  for (let k = 0; k < steps.length && j < real.length; ++k) {
    // Somebody who was all-in with the ante has a step that was none.
    if (players[steps[k].player] !== hand.actions[real[j]].player) continue;
    if (real[j++] === action) return steps.slice(0, k).map((s) => String(s.action));
  }
  return null;
}

/** Names the players of a solve as they were called at the table: it does not know about those who folded first. */
export function atTheTable(node: NodeResponse, hand: PlayedHand): NodeResponse {
  const names = hand.order?.names.slice(hand.gone) ?? [];
  const now = new Map(positionLabels(names.length).map((name, i) => [name, names[i]]));
  const real = (name: string) => now.get(name) ?? name;
  return {
    ...node,
    players: node.players.map((p) => ({ ...p, position: real(p.position) })),
    history: node.history.map((h) => (h.kind === 'action' ? { ...h, position: real(h.position) } : h)),
    ...(node.actorPosition ? { actorPosition: real(node.actorPosition) } : {}),
  };
}
