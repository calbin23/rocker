// What a solve says about one hand: the best action, what the others cost, how good a choice was,
// and why, in words. Shared by the Quiz and My hand pages.
import { HANDS, RANGE_EPS, combosOf, num, pct, worth } from './poker';
import type { HandInfo, NodeAction, NodeResponse } from './types';

/** What the advice has to know about a decision. */
export type Situation = Pick<NodeResponse, 'street' | 'pot' | 'perBb' | 'evError' | 'unit' | 'actions' | 'combos'>;

const bb = (x: number) => `${num(x)} bb`;
const top = (xs: number[]) => xs.indexOf(Math.max(...xs));
const list = (xs: string[]) => (xs.length < 2 ? xs.join('') : `${xs.slice(0, -1).join(', ')} and ${xs.at(-1)}`);

// How far the numbers can be trusted.

/**
 * Actions closer than this in EV count as equal: two solves of a spot differ by about as much, and so do
 * two estimates of what a hand is worth.
 */
export const sameEv = (node: Situation): number => Math.max(node.perBb * Math.max(0.03, (node.street ? 0.02 : 0.01) * node.pot), node.evError);

/** With fewer visits than this, the best action of a hand is often a matter of luck. */
const ENOUGH = 30;

/**
 * Has the solver had this hand here often enough? About as often as it deals the hand and the
 * others then play this way. Solves without random deals try everything every time.
 */
export const wellKnown = (node: NodeResponse, seat: number, cls: number): boolean =>
  !node.sampled ||
  node.players.reduce((n, p) => (p.seat === seat ? n : n * p.reach), (node.iteration * combosOf(cls)) / 1326) >= ENOUGH;

export interface Advice {
  best: number; // index of the action to take
  freqs: number[]; // how often the solver takes each action with this hand
  costs: number[]; // what each action loses compared with the best one, in the unit of the EVs
  fine: boolean[]; // as good as the best one, or a real part of the solver's mix
  inRange: boolean; // the solver gets here with this hand
  settled: boolean; // what it does most is also what earns most
}

/** Null when the solve has no numbers for this hand: it is not in the starting range, or was never played here. */
export function advise(node: Situation, hand: Pick<HandInfo, 'freqs' | 'evs' | 'weight'>): Advice | null {
  const { freqs, evs, weight } = hand;
  if (!freqs || !evs) return null;
  const same = sameEv(node);
  const strongest = Math.max(0, ...(node.combos ?? []).map((c) => c.weight));
  const inRange = weight > 0 && weight >= RANGE_EPS * strongest;
  // A hand the solver has folded earlier only has frequencies from its first, random iterations.
  // Its EVs are as good as those of any other hand, because every hand is tried at every node.
  const usual = inRange ? top(freqs) : top(evs);
  const settled = Math.max(...evs) - evs[usual] <= 2 * same;
  const best = settled ? usual : top(evs);
  const costs = evs.map((e) => Math.max(0, evs[best] - e));
  return {
    best,
    freqs,
    costs,
    fine: costs.map((c, i) => i === best || c <= same || (inRange && freqs[i] >= 0.15 && c <= 2 * same)),
    inRange,
    settled,
  };
}

export type Grade = 'best' | 'fine' | 'small' | 'mistake' | 'big';
const MISTAKE = 0.1, BIG = 0.3; // of the pot: 0.3 bb is a lot before the flop and nothing in a pot of 60
export const GRADES: Record<Grade, { name: string; means: string; color: string }> = {
  best: { name: 'Best move', means: 'what the solver does most with this hand', color: '#4cc38a' },
  fine: { name: 'Also fine', means: 'worth about the same', color: '#8fc46a' },
  small: { name: 'Small mistake', means: `costs less than ${pct(MISTAKE, 0)} of the pot`, color: '#e0b24c' },
  mistake: { name: 'Mistake', means: `costs ${pct(MISTAKE, 0)} to ${pct(BIG, 0)} of the pot`, color: '#e58a4a' },
  big: { name: 'Big mistake', means: 'costs more than that', color: '#e5646e' },
};

/** What the pot is worth in the unit of the EVs. */
export const stake = (node: Situation): number => node.pot * node.perBb;

export function gradeOf(advice: Advice, action: number, node: Situation): Grade {
  if (action === advice.best) return 'best';
  if (advice.fine[action]) return 'fine';
  const share = advice.costs[action] / stake(node);
  return share < MISTAKE ? 'small' : share < BIG ? 'mistake' : 'big';
}

const RAISES = ['bet', 'raise', 'allin'];

/** "Raise to 4.5 bb" (do) or "raises to 4.5 bb" (does). The labels only say "Raise 4.5". */
export function words(a: Pick<NodeAction, 'type' | 'label'>, form: 'do' | 'does' = 'do'): string {
  const does = form === 'does';
  const x = `${a.label.match(/[\d.]+/)?.[0] ?? ''} bb`;
  switch (a.type) {
    case 'fold': return does ? 'folds' : 'Fold';
    case 'check': return does ? 'checks' : 'Check';
    case 'call': return `${does ? 'calls' : 'Call'} ${x}${a.label.includes('(all-in)') ? ', all-in' : ''}`;
    case 'bet': return `${does ? 'bets' : 'Bet'} ${x}`;
    case 'raise': return `${does ? 'raises' : 'Raise'} to ${x}`;
    case 'allin': return `${does ? 'goes' : 'Go'} all-in for ${x}`;
  }
}
const lower = (s: string) => s[0].toLowerCase() + s.slice(1);
const upper = (s: string) => s[0].toUpperCase() + s.slice(1);

/** "With AKo the solver raises to 4.5 bb 62% of the time and calls 2 bb 38%." */
export function mix(node: Situation, advice: Advice, cls: number): string {
  const main = node.actions!
    .map((a, i) => ({ does: words(a, 'does'), f: advice.freqs[i] }))
    .filter((x) => x.f >= 0.05)
    .sort((x, y) => y.f - x.f);
  const what = main[0].f >= 0.995 ? `always ${main[0].does}` : list(main.map((x, i) => `${x.does} ${pct(x.f, 0)}${i ? '' : ' of the time'}`));
  return `With ${HANDS[cls]} the solver ${what}.`;
}

/** What to say about a choice, after the name of its grade. */
export function verdict(node: Situation, advice: Advice, action: number, cls: number): string {
  const solver = mix(node, advice, cls), cost = advice.costs[action];
  if (action === advice.best) return solver;
  if (advice.fine[action]) return `It is worth about as much as the best move, which is to ${lower(words(node.actions![advice.best]))}. ${solver}`;
  return `It loses ${worth(cost, node.unit)} on average, ${node.unit === 'bb' ? '' : 'about '}${pct(cost / stake(node), 0)} of ${node.unit === 'bb' ? 'the pot' : 'what the pot is worth'}. The best move is to ${lower(words(node.actions![advice.best]))}. ${solver}`;
}

export interface StoryLine {
  street: number;
  cards: string[]; // dealt at its start
  text: string;
}

/** The hand so far, one line per street, told to the player in seat `hero`. */
export function story(node: NodeResponse, hero: number): StoryLine[] {
  const dealt = node.history.reduce((n, h) => n + (h.kind === 'card' ? h.cards.length : 0), 0);
  const start = node.board.slice(0, node.board.length - dealt); // the solve began on this board
  const lines: StoryLine[] = [];
  let cards = start, street = start.length ? start.length - 2 : 0;
  let parts: string[] = [], folds: string[] = [];
  const endFolds = () => {
    if (folds.length) parts.push(`${list(folds)} ${folds.length > 1 ? 'fold' : 'folds'}`);
    folds = [];
  };
  const endStreet = () => {
    endFolds();
    if (cards.length || parts.length) lines.push({ street, cards, text: parts.length ? `${parts.join(', ')}.` : '' });
    parts = [];
  };
  for (const h of node.history) {
    if (h.kind === 'card') {
      endStreet();
      ({ cards, street } = h);
    } else if (h.type === 'fold' && h.seat !== hero) {
      folds.push(h.position);
    } else {
      endFolds();
      parts.push(h.seat === hero ? `you ${lower(words(h))}` : `${h.position} ${words(h, 'does')}`);
    }
  }
  endStreet();
  return lines.map((l) => ({ ...l, text: l.text && upper(l.text) }));
}

/** What a call costs, the pot it plays for (chips it cannot win left out) and how often it has to win. */
export function potOdds(node: NodeResponse): { cost: number; pot: number; need: number } | null {
  const actor = node.players.find((p) => p.isActor);
  const call = node.actions?.find((a) => a.type === 'call');
  if (!actor || !call) return null;
  const level = actor.contributed + call.added;
  const started = node.pot - node.players.reduce((s, p) => s + p.contributed, 0);
  const pot = node.players.reduce((s, p) => s + (p === actor ? level : Math.min(p.contributed, level)), started);
  return { cost: call.added, pot, need: call.added / pot };
}

/** What a bet or raise leads to. */
export interface Reply {
  folds: number; // how often everybody else folds
  caller: string; // the last of them to decide, when the others have folded
  called: number | null; // how often the hand wins if that one calls; null if that hardly ever happens
}

/**
 * Null if the action is no bet or raise, or if somebody cannot fold. `get` has to ask about the player's hand.
 * Without `values` it is much faster: how often the others fold does not need them.
 */
export async function replyTo(get: (path: string[], values: boolean) => Promise<NodeResponse>, node: NodeResponse, action: number): Promise<Reply | null> {
  if (!RAISES.includes(node.actions![action].type)) return null;
  const reply: Reply = { folds: 1, caller: '', called: null };
  for (let at = [...node.path, String(action)]; ; ) {
    const n = await get(at, false);
    if (n.type !== 'decision') return n.terminal?.kind === 'fold' ? reply : null;
    const fold = n.actions!.findIndex((a) => a.type === 'fold');
    if (fold < 0) return null;
    const call = n.actions!.findIndex((a) => a.type === 'call');
    reply.caller = n.actorPosition!;
    if (n.players.filter((p) => !p.folded).length === 2 && call >= 0 && n.summary!.freqs[call] > 0.02)
      reply.called = (await get([...at, String(call)], true)).hand?.equity ?? null;
    reply.folds *= n.summary!.freqs[fold];
    at = [...at, String(fold)];
  }
}

/** The numbers behind the advice: what a call needs and what the hand has, or what a bet is good for. */
export function reasons(
  node: NodeResponse,
  hand: HandInfo,
  advice: Advice,
  reply: Reply | null, // to the best action
  moreStreets: boolean, // the solve goes on after this street
): string[] {
  const out: string[] = [];
  const me = node.players.find((p) => p.seat === hand.seat)!;
  const others = node.players.filter((p) => !p.folded && p !== me);
  const who = list(others.map((p) => p.position));
  const name = HANDS[hand.cls], best = node.actions![advice.best];
  const odds = potOdds(node), eq = hand.equity;
  const against = `of the time against what ${who} can have`;

  if (odds && eq !== null && node.unit === 'prize') {
    // Chips lost cost more than chips won bring, so the pot odds are only where it starts.
    out.push(
      `A call costs ${bb(odds.cost)} to play for ${bb(odds.pot)}. Counting chips it has to win ${pct(odds.need, 0)} of the time, and with prizes at stake usually more. ${name} wins ${pct(eq, 0)} ${against}.`,
    );
  } else if (odds && eq !== null) {
    let text = `A call costs ${bb(odds.cost)} to play for ${bb(odds.pot)}, so it has to win ${pct(odds.need, 0)} of the time. ${name} wins ${pct(eq, 0)} ${against}.`;
    const gap = eq - odds.need;
    const facing = Math.max(...node.players.map((p) => p.committed));
    const behind = others.some((p) => !p.allin && p.committed < facing - 1e-9);
    const later = moreStreets && me.stack > odds.cost + 1e-9 && others.some((p) => !p.allin);
    if (best.type === 'fold') {
      if (gap < -0.015) text += ' That is not enough.';
      else if (gap > 0.015 && (behind || later)) text += ' That looks like enough, but more bets can follow, and then it often has to give up.';
    } else if (best.type === 'call') {
      if (gap > 0.015) text += ' That is enough.';
      else if (gap < -0.015 && later) text += ' A little less than it needs, but it can win bigger bets later.';
    }
    out.push(text);
  } else if (eq !== null) {
    out.push(`If nobody bet any more, ${name} would win ${pct(eq, 0)} ${against}.`);
  }
  if (reply) {
    const { folds, caller, called } = reply, move = best.type === 'allin' ? 'all-in' : best.type, several = others.length > 1;
    const allFold = several ? 'everybody else folds' : `${who} folds`;
    let text = folds >= 0.01
      ? `${upper(allFold)} to this ${move} ${pct(folds, 0)} of the time, and then the pot is yours right away.`
      : several ? `Somebody almost always stays in against this ${move}.` : `${who} almost never folds to this ${move}.`;
    if (called !== null) {
      text += ` When ${several ? 'only ' : ''}${caller} calls, ${name} wins ${pct(called, 0)} of the time`;
      if (called > 0.5) text += ', so it is happy to be called.';
      else if (called > 0.3 || folds < 0.05) text += '.';
      else text += moreStreets ? ', so this is mostly a bluff.' : `, so this is a bluff. One of this size pays off if ${allFold} more than ${pct(best.added / (node.pot + best.added), 0)} of the time.`;
    }
    out.push(text);
  }
  return out;
}

/** What to keep in mind about the advice. `known`: see wellKnown. */
export function notes(hand: HandInfo, advice: Advice, known: boolean): string[] {
  const out: string[] = [];
  if (!advice.inRange) out.push(`By its own play the solver never gets here with ${HANDS[hand.cls]}. This is what is best if you are here anyway.`);
  else if (known && !advice.settled) out.push('The solver has not settled on one play with this hand yet, so take this as a rough guide.');
  if (!known) out.push('When everybody plays like the solver, this almost never happens, so it has hardly looked at it. Take the numbers as a rough guide.');
  return out;
}
