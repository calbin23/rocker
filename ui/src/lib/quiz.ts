// Quiz questions: a random spot of a solve, a hand for the player to act, and the answer.
// A question is drawn by playing the solve's own strategy up to a street, with random cards, and
// stopping at one of the decisions there. It is only asked if the solve has a clear answer.
import { advise, stake, wellKnown, type Advice } from './advice';
import type { ComboInfo, NodeResponse, StoredConfig } from './types';

/** Without `values` a node has no EVs, and is there much faster. */
export type Get = (path: string[], values: boolean) => Promise<NodeResponse>;

export interface Question {
  node: NodeResponse; // the decision, with the line that leads to it
  hand: ComboInfo;
  advice: Advice;
}

export interface Filters {
  street: number | null; // null = any
  seat: number | null;
}

/** The streets a solve has decisions on. */
export function streetsOf(config: Pick<StoredConfig, 'board' | 'preflopOnly'>): number[] {
  if (config.preflopOnly) return [0];
  const first = config.board.length ? config.board.length / 2 - 2 : 0;
  return [0, 1, 2, 3].filter((s) => s >= first);
}

type Random = () => number; // 0 ≤ x < 1

/** One of the items, with chances in proportion to their weights; null if all of them are 0. */
export function draw<T>(items: T[], weight: (item: T, i: number) => number, random: Random): T | null {
  const w = items.map(weight);
  let u = random() * w.reduce((s, x) => s + x, 0);
  let picked: T | null = null;
  for (let i = 0; i < items.length && u >= 0; ++i) {
    if (w[i] <= 0) continue;
    picked = items[i];
    u -= w[i];
  }
  return picked;
}

const RARE = 0.03; // actions taken less often are left out of the story

/** The next step on the way to a street, or null if the hand ends here. */
function step(node: NodeResponse, target: number, seat: number | null, random: Random): string | null {
  if (node.type === 'chance') {
    const pool = [...node.chance!.available];
    return Array.from({ length: node.chance!.count }, () => pool.splice(Math.floor(random() * pool.length), 1)[0]).join('');
  }
  const live = node.players.filter((p) => !p.folded).length;
  const before = node.street < target; // the hand has to go on, and the player asked about has to stay in it
  const freqs = node.summary!.freqs;
  const picked = draw(node.actions!, (a, i) => {
    if (before && (a.type === 'allin' || (a.type === 'fold' && (live === 2 || node.actor === seat)))) return 0;
    return freqs[i] >= RARE ? Math.sqrt(freqs[i]) : 0; // the root brings more variety: raises and re-raises come up more
  }, random);
  return picked && String(picked.index);
}

interface Candidate {
  hand: ComboInfo;
  advice: Advice;
  weight: number;
}

/** The hands of the player to act that can be asked about: the solve is sure of the answer, and not everything is right. */
export function askable(node: NodeResponse): Candidate[] {
  const combos = node.combos ?? [];
  const strongest = Math.max(0, ...combos.map((c) => c.weight));
  const out: Candidate[] = [];
  for (const hand of combos) {
    if (hand.weight < 0.05 * strongest || !wellKnown(node, node.actor!, hand.cls)) continue;
    const advice = advise(node, hand);
    if (!advice?.settled || hand.freqs[advice.best] < 0.6) continue;
    const wrong = advice.costs.filter((_, i) => !advice.fine[i]);
    if (!wrong.length) continue;
    // Close decisions teach more than folding 72o, so they come up more often.
    out.push({ hand, advice, weight: hand.weight / (1 + Math.min(...wrong) / (0.15 * stake(node))) });
  }
  return out;
}

/** How long to look for a question, in ms. A solve that has hardly begun may have none. */
const PATIENCE = 8000;

/** Null if the solve has nothing to ask with these filters. `skip` says which questions were asked lately. */
export async function makeQuestion(
  get: Get,
  streets: number[],
  { street, seat }: Filters,
  skip: (q: Question) => boolean = () => false,
  random: Random = Math.random,
): Promise<Question | null> {
  let repeated: Question | null = null;
  const start = Date.now();
  for (let attempt = 0; attempt < 40 && Date.now() - start < PATIENCE; ++attempt) {
    const target = street ?? streets[Math.floor(random() * streets.length)];
    const decisions: { path: string[]; node?: NodeResponse; hands: Candidate[]; answers: number[] }[] = [];
    for (let path: string[] = []; ; ) {
      const at = path;
      const node = await get(at, false);
      if (node.type === 'terminal' || node.street > target) break;
      if (node.type === 'decision' && node.street === target && (seat === null || node.actor === seat)) decisions.push({ path: at, hands: [], answers: [] });
      const next = step(node, target, seat, random);
      if (next === null) break;
      path = [...path, next];
    }
    // Any decision of the line, but rarely one where every hand does the same. The EVs take a while, so only
    // those that are drawn are looked at. Then the answer before the hand: otherwise "fold" would be right
    // most of the time.
    let spot: (typeof decisions)[number] | null = null;
    while (!spot && decisions.length) {
      const i = Math.floor(random() * decisions.length), drawn = decisions[i];
      if (!drawn.node) {
        drawn.node = await get(drawn.path, true);
        drawn.hands = askable(drawn.node);
        drawn.answers = [...new Set(drawn.hands.map((h) => h.advice.best))];
      }
      if (!drawn.hands.length) decisions.splice(i, 1);
      else if (drawn.answers.length > 1 || random() < 0.15) spot = drawn;
    }
    if (!spot) continue;
    const answer = draw(spot.answers, () => 1, random);
    const pick = draw(spot.hands, (h) => (h.advice.best === answer ? h.weight : 0), random);
    if (!pick) continue;
    const question = { node: spot.node!, hand: pick.hand, advice: pick.advice };
    if (!skip(question)) return question;
    repeated ??= question;
  }
  return repeated;
}

// ---- Score, kept in the browser ----
const KEY = 'roker-gto.quiz.v1';

export interface Score {
  asked: number;
  right: number; // best move or also fine
  lost: number; // bb, all answers together; prize money is converted
  streak: number;
  best: number; // longest streak
}
export const NO_SCORE: Score = { asked: 0, right: 0, lost: 0, streak: 0, best: 0 };

export function loadScore(): Score {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<Score>;
    const s = { ...NO_SCORE };
    for (const k of Object.keys(s) as (keyof Score)[]) if (Number.isFinite(raw[k])) s[k] = raw[k]!;
    return s;
  } catch {
    return { ...NO_SCORE };
  }
}

export function saveScore(score: Score): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(score));
  } catch {
    /* not remembered */
  }
}

export function addAnswer(s: Score, right: boolean, lost: number): Score {
  const streak = right ? s.streak + 1 : 0;
  return { asked: s.asked + 1, right: s.right + (right ? 1 : 0), lost: s.lost + lost, streak, best: Math.max(s.best, streak) };
}
