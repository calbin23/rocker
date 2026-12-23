// A point of a hand, the way the pages show it, made of what roker knows about it.
//
// - The pages name a point by the path to it: numbers of actions, and cards where some are dealt. roker
//   numbers the points and takes the board next to that.
// - Between two streets roker has no point of its own: the cards belong to the decision after them. The
//   "chance" nodes here are the decision before, taken one step further.
// - roker counts EVs from here on, so that folding is worth 0. The pages count from the start of the hand:
//   what has been put in is spent. The difference is `invested`. With prizes (ICM) values are money already, and
//   from the start of the hand.
import { HANDS, combosOf, num, splitCards } from '../poker';
import type { ActionColor, ActionRef, ComboInfo, HandInfo, HistoryEntry, MatrixCell, NodeAction, NodeResponse, PlayerInfo, UpcomingPlayer } from '../types';
import { CATEGORIES, cardId, layers, showdown, type Layer, type Showdown } from './cards';
import { bigBlind, describeConfig, seatsOf } from './settings';
import { ApiError, type Config, type Offer, type PerCombo, type Step, type Terms, type Unit, type View } from './wire';

const STREETS = ['Preflop', 'Flop', 'Turn', 'River'];

// ---- The hands, numbered as roker does it ----

export interface Deck {
  names: string[]; // "AsKh"
  cards: [number, number][];
  cls: number[]; // place in the 13 × 13 grid
  index: Map<string, number>;
}

export function makeDeck(terms: Terms): Deck {
  const place = terms.classes.map((c) => HANDS.indexOf(c));
  const index = new Map<string, number>();
  terms.combos.forEach((name, c) => index.set(name, c).set(name.slice(2) + name.slice(0, 2), c));
  return {
    names: terms.combos,
    cards: terms.combos.map((name) => [cardId(name.slice(0, 2)), cardId(name.slice(2))]),
    cls: terms.combo_class.map((c) => place[c]),
    index,
  };
}

// ---- The solve ----

/** What does not change about a solve. */
export interface Spot {
  config: Config;
  board: string[]; // where it starts
  seats: number[]; // roker's players -> seats of the pages
  positions: string[]; // by seat
  sampled: boolean;
  start: number[][] | null; // the ranges of roker's players on that board; null: any two cards
  offers: Map<number, Offer[]>; // the actions at every point seen so far
  unit: Unit;
  perBb: number; // what a big blind is worth in it, roughly
}

/** `root`: the first point of a solve that starts after the flop. `perBb`: prize money per big blind, or null. */
export function makeSpot(config: Config, sampled: boolean, root: View | null, perBb: number | null): Spot {
  const { players, positions, board } = describeConfig(config);
  return {
    config, board: splitCards(board), seats: seatsOf(players, !!config.game), positions, sampled,
    start: root && root.seats.map((s) => s.reach), offers: new Map(), unit: perBb === null ? 'bb' : 'prize', perBb: perBb ?? 1,
  };
}

function learn(spot: Spot, view: View): void {
  if (view.kind === 'decision') spot.offers.set(view.node, view.choices);
  for (const step of [...view.history, ...view.ahead]) if (!spot.offers.has(step.node)) spot.offers.set(step.node, step.options);
}

/** Asks roker for a point. `values`: also what the hands are worth. Without that they can be missing. */
export type Look = (node: number, board: string[], values: boolean) => Promise<View>;

interface Place {
  node: number; // the point, or the decision before the cards that are missing
  board: string[]; // on the table there
  deal: { action: number; count: number } | null; // the action that leads to the missing cards
  dealt: { at: number; street: number; cards: string[] }[]; // tokens of the path that are cards
}

const byRank = (a: string, b: string) => cardId(b) - cardId(a);

/** Follows a path from the start. */
async function walk(spot: Spot, path: string[], look: Look): Promise<Place> {
  const wrong = (what: string, i: number) => new ApiError(`${what} at step ${i + 1} of this line`, 422);
  const place: Place = { node: 0, board: [...spot.board], deal: null, dealt: [] };
  let next = 0; // after the cards
  for (let i = 0; i < path.length; ++i) {
    if (place.deal) {
      const cards = splitCards(path[i]).sort(byRank);
      const all = [...place.board, ...cards];
      if (cards.length !== place.deal.count || cards.some((c) => !(cardId(c) >= 0)) || new Set(all).size !== all.length)
        throw wrong(`"${path[i]}" cannot be dealt`, i);
      Object.assign(place, { node: next, board: all, deal: null });
      place.dealt.push({ at: i, street: all.length - 2, cards });
      continue;
    }
    if (!spot.offers.has(place.node)) learn(spot, await look(place.node, place.board, false));
    const offer = /^\d+$/.test(path[i]) ? spot.offers.get(place.node)?.[Number(path[i])] : undefined;
    if (!offer) throw wrong('There is no such action', i);
    const count = offer.cards - place.board.length;
    if (count > 0) {
      place.deal = { action: Number(path[i]), count };
      next = offer.node;
    } else place.node = offer.node;
  }
  return place;
}

// ---- Actions ----

/** Small to large, or by the share of the pot if there is only one size. */
function colors(options: Pick<Offer, 'kind' | 'amount'>[], pot: number): ActionColor[] {
  const sized = options.filter((o) => o.kind === 'bet' || o.kind === 'raise');
  return options.map((o) => {
    if (o.kind !== 'bet' && o.kind !== 'raise') return o.kind;
    const i = sized.indexOf(o), share = o.amount / Math.max(pot, 1e-9);
    if (sized.length === 1) return share <= 0.6 ? 'bet-s' : share <= 1.2 ? 'bet-m' : 'bet-l';
    return i === 0 ? 'bet-s' : i === sized.length - 1 ? 'bet-l' : 'bet-m';
  });
}

/** The total bet on the street that an action leads to; for a call, what it adds. */
const total = (o: Pick<Offer, 'label'>): number => Number(o.label.match(/([\d.]+)bb/)?.[1] ?? 0);

function label(o: Pick<Offer, 'kind' | 'label' | 'amount'>, stack: number): string {
  switch (o.kind) {
    case 'fold': return 'Fold';
    case 'check': return 'Check';
    case 'call': return `Call ${num(o.amount)}${o.amount > stack - 1e-6 ? ' (all-in)' : ''}`;
    case 'bet': return `Bet ${num(total(o))}`;
    case 'raise': return `Raise ${num(total(o))}`;
    case 'allin': return `All-in ${num(total(o))}`;
  }
}

/** Actions as the pages show them. `bet`: what the player has put in on this street before. */
export function actionsOf(options: Pick<Offer, 'kind' | 'label' | 'amount'>[], stack: number, pot: number, bet: number): NodeAction[] {
  const color = colors(options, pot);
  return options.map((o, index) => ({
    index, type: o.kind, label: label(o, stack), color: color[index], added: o.amount,
    amount: o.kind === 'fold' || o.kind === 'check' ? bet : bet + o.amount,
  }));
}

function refs(options: Offer[], stack: number, pot: number): ActionRef[] {
  const color = colors(options, pot);
  return options.map((o, i) => ({ label: label(o, stack), color: color[i] }));
}

// ---- The node ----

/** Weights by hand of the grid, 0 to 1: how much of it is left. */
function classWeights(deck: Deck, reach: number[]): number[] {
  const sum = Array<number>(169).fill(0);
  reach.forEach((w, c) => (sum[deck.cls[c]] += w));
  return sum.map((w, cls) => w / combosOf(cls));
}

const sumOf = (xs: number[]) => xs.reduce((s, x) => s + x, 0);

/** What the players win at the end of a hand, or would win at this point. */
interface Payout {
  layers: Layer[]; // main pot and side pots
  /** Chips that a player takes, given their part of the pots: less the rake, which spares what nobody called. */
  take: (player: number, part: number) => number;
}

function payout(spot: Spot, invested: number[], folded: boolean[], pot: number, unraked: boolean): Payout {
  const { game, rake } = spot.config, bb = bigBlind(spot.config);
  // Antes are not part of the bets: everybody plays for them.
  const live = invested.map((x, p) => {
    if (!game) return x;
    const stack = game.stacks[p] / bb, ante = Math.min(game.ante / bb, stack);
    return Math.max(0, x - ante - (p === invested.length - 1 ? Math.min(game.bb_ante / bb, stack - ante) : 0));
  });
  const [most, second] = [...live].sort((a, b) => b - a);
  const played = pot - (most - second);
  const cost = rake && !unraked ? Math.min((played * rake.percent) / 100, (rake.cap ?? Infinity) / bb) : 0;
  const keep = played > 0 ? 1 - cost / played : 1;
  return {
    layers: layers(live, folded, pot - sumOf(live)),
    take: (p, part) => {
      const back = folded[p] || live[p] < most ? 0 : most - second;
      return (part - back) * keep + back;
    },
  };
}

/** The hands a player started with and could still have. */
function startCombos(spot: Spot, deck: Deck, player: number, board: number[]): number {
  if (!spot.start) return ((52 - board.length) * (51 - board.length)) / 2;
  return sumOf(spot.start[player].filter((_, c) => !deck.cards[c].some((x) => board.includes(x))));
}

/**
 * Before the flop suits make no difference: whatever sets the combos of a hand apart there is the luck of
 * the random deals. Their mean is several times closer to the truth.
 */
function evened(view: View, deck: Deck): View {
  if (view.street > 0) return view;
  const even = (row: PerCombo): PerCombo => {
    const sum = Array<number>(169).fill(0), n = Array<number>(169).fill(0);
    row.forEach((x, c) => x !== null && ((sum[deck.cls[c]] += x), ++n[deck.cls[c]]));
    return row.map((_, c) => (n[deck.cls[c]] ? sum[deck.cls[c]] / n[deck.cls[c]] : null));
  };
  return {
    ...view,
    seats: view.seats.map((s) => ({ ...s, hand_ev: even(s.hand_ev), hand_equity: even(s.hand_equity) })),
    choices: view.choices.map((c) => ({ ...c, hand_ev: even(c.hand_ev) })),
  };
}

/** Everything about a point of a hand. `values`: also what the hands are worth. `hand`: one exact hand ("AhKd") to ask about, of the player to act or of `seat`. */
export async function readNode(spot: Spot, deck: Deck, path: string[], look: Look, values = true, hand = '', seat: number | null = null): Promise<NodeResponse> {
  const place = await walk(spot, path, look);
  const view = evened(await look(place.node, place.board, values && !place.deal), deck);
  learn(spot, view);
  const { seats, positions } = spot, prizes = spot.unit === 'prize';
  /** Chips that count as spent in an EV. */
  const spent = (x: { invested: number }) => (prizes ? 0 : x.invested);
  const n = seats.length;
  const playerAt = seats.reduce<number[]>((out, s, p) => ((out[s] = p), out), []); // seats -> roker's players
  const taken = place.deal?.action ?? null;
  const over = taken === null ? null : view.choices[taken];

  // ---- What everybody has, also after the action that comes before the cards ----
  const actor = view.player;
  const state = view.seats.map((s, p) => {
    const acts = over && p === actor;
    const reach = acts ? s.reach.map((w, c) => w * over.strategy[c]) : s.reach;
    return {
      ...s,
      reach,
      folded: s.folded || (!!acts && over.kind === 'fold'),
      combos: acts ? sumOf(reach) : s.combos,
      stack: s.stack - (acts ? over.amount : 0),
      invested: s.invested + (acts ? over.amount : 0),
      bet: over ? 0 : s.bet,
      equity: over ? null : s.equity,
    };
  });
  const pot = view.pot + (over?.amount ?? 0);
  const boardIds = place.board.map(cardId);
  const pay = payout(spot, state.map((s) => s.invested), state.map((s) => s.folded), pot, view.kind === 'folded' && view.street === 0 && !!spot.config.rake?.no_flop_no_drop);
  const deal = (reach: (number[] | null)[]) => showdown(reach, deck.cards, boardIds, pay.layers);
  const alive = state.filter((s) => !s.folded).length;

  // Two players share the pot by their equity, which roker counts exactly from the flop on. With more,
  // side pots matter, and between two streets nobody has been asked yet: those are dealt here.
  const ended = view.kind === 'showdown';
  const mc: Showdown | null = alive > 1 && (over || ended) ? deal(state.map((s) => (s.folded ? null : s.reach))) : null;
  if (over && mc) state.forEach((s, p) => (s.equity = s.folded ? null : mc.equity[p]));
  // Estimates of the players one by one do not quite make a whole pot.
  const whole = sumOf(state.map((s) => (s.folded ? 0 : (s.equity ?? NaN))));
  if (whole > 0) state.forEach((s) => s.equity !== null && (s.equity /= whole));

  const players: PlayerInfo[] = positions.map((position, s) => {
    const x = state[playerAt[s]], isActor = !over && playerAt[s] === actor;
    const ev = !over && x.ev !== null && !x.folded ? x.ev : null;
    const had = startCombos(spot, deck, playerAt[s], boardIds);
    return {
      seat: s, position, stack: x.stack, committed: x.bet, contributed: x.invested, folded: x.folded,
      allin: !x.folded && x.stack < 1e-6, isActor,
      reach: had > 0 ? Math.min(1, x.combos / had) : 0,
      rangeCombos: x.combos,
      equity: x.folded ? null : x.equity,
      // Money does not compare with a share of the pot.
      ...(ev === null ? {} : { ev: ev - spent(x), ...(x.equity && !prizes ? { eqr: ev / (x.equity * pot) } : {}) }),
    };
  });

  // ---- The hand so far ----
  const steps: Step[] = [...view.history];
  if (over) steps.push({ node: view.node, player: actor!, street: view.street, pot: view.pot, stack: view.seats[actor!].stack, options: view.choices, chosen: taken! });
  const history: HistoryEntry[] = [];
  const cardsAt = new Map(place.dealt.map((d) => [d.at, d]));
  for (let i = 0, k = 0; i < path.length; ++i) {
    const cards = cardsAt.get(i);
    if (cards) {
      history.push({ kind: 'card', pathIndex: i, street: cards.street, card: cards.cards[0], cards: cards.cards });
      continue;
    }
    const step = steps[k++], actions = refs(step.options, step.stack, step.pot), s = seats[step.player];
    history.push({
      kind: 'action', pathIndex: i, seat: s, position: positions[s], street: step.street, ...actions[step.chosen],
      type: step.options[step.chosen].kind, chosen: step.chosen, stack: step.stack, actions,
    });
  }

  const street = view.street + (over ? 1 : 0);
  const node: NodeResponse = {
    type: over ? 'chance' : view.kind === 'decision' ? 'decision' : 'terminal',
    path, at: view.node, history, street, streetName: STREETS[street], pot, board: place.board, players,
    ranges: positions.map((_, s) => (state[playerAt[s]].reach.length ? classWeights(deck, state[playerAt[s]].reach) : Array<number>(169).fill(0))),
    dealer: n === 2 ? 0 : n - 3,
    iteration: view.steps,
    evError: (view.ev_error ?? 0) / (view.street > 0 ? 1 : 2), // a mean over at least four combos: see evened
    sampled: spot.sampled,
    unit: spot.unit,
    perBb: spot.perBb,
    pending: !values && !over && view.kind !== 'folded' && view.seats.every((s) => s.equity === null),
  };

  // ---- One exact hand ----
  const asked = hand ? deck.index.get(splitCards(hand).join('')) : undefined;
  if (hand && asked === undefined) throw new ApiError(`"${hand}" is not a hand of two cards`, 422);
  if (asked !== undefined) {
    if (deck.cards[asked].some((c) => boardIds.includes(c))) throw new ApiError('Nobody can hold a card that is on the board', 422);
    const p = seat === null ? actor : playerAt[seat];
    if (p === null || p === undefined) throw new ApiError('Say which seat has the hand', 422);
    const x = state[p];
    const info: HandInfo = { combo: deck.names[asked], cls: deck.cls[asked], seat: seats[p], weight: x.reach[asked] ?? 0, equity: null, freqs: null, evs: null, ev: null };
    if (!x.folded && alive > 1) {
      const known = !over && info.weight > 0 ? view.seats[p].hand_equity[asked] : null;
      // A hand that the player would not have here has no equity in the solve. Then these two cards are dealt.
      const alone = ended || known === null || known === undefined
        ? deal(state.map((s, q) => (s.folded ? null : q === p ? s.reach.map((_, c) => (c === asked ? 1 : 0)) : s.reach)))
        : null;
      info.equity = known ?? alone?.equity[p] ?? null;
      if (ended && alone) info.net = pay.take(p, alone.won[p]) - x.invested;
    }
    if (!over && p === actor && (!spot.start || spot.start[p][asked] > 0)) {
      const evs = view.choices.map((c) => c.hand_ev[asked] ?? null);
      info.freqs = view.choices.map((c) => c.strategy[asked]);
      if (evs.every((e) => e !== null)) {
        info.evs = evs.map((e) => e! - spent(x));
        info.ev = sumOf(info.evs.map((e, a) => e * info.freqs![a]));
      }
    }
    node.hand = info;
  }

  if (over) {
    const deck52 = [...'AKQJT98765432'].flatMap((r) => [...'shdc'].map((s) => r + s));
    node.chance = { street, streetName: STREETS[street], count: place.deal!.count, available: deck52.filter((c) => !place.board.includes(c)) };
    return node;
  }
  if (view.kind !== 'decision') return Object.assign(node, { terminal: ending(node, view.kind === 'folded', !!spot.config.game && !!spot.config.preflop.only, pay, mc, playerAt) });

  // ---- A decision ----
  const me = view.seats[actor!];
  node.actor = seats[actor!];
  node.actorPosition = positions[node.actor];
  node.toCall = view.to_call;
  node.actions = actionsOf(view.choices, me.stack, view.pot, me.bet);
  node.upcoming = upcoming(node, spot, view);

  const A = view.choices.length;
  const combos: ComboInfo[] = [];
  const cells = Array.from({ length: 169 }, () => ({ w: 0, f: Array<number>(A).fill(0), we: 0, e: Array<number>(A).fill(0), ev: 0, wq: 0, q: 0 }));
  me.reach.forEach((weight, c) => {
    if (weight <= 1e-7) return;
    const freqs = view.choices.map((x) => x.strategy[c]);
    const raw = view.choices.map((x) => x.hand_ev[c] ?? null);
    const evs = raw.every((e) => e !== null) ? raw.map((e) => e! - spent(me)) : null;
    const ev = evs && sumOf(evs.map((e, a) => e * freqs[a]));
    const cell = cells[deck.cls[c]];
    cell.w += weight;
    freqs.forEach((f, a) => (cell.f[a] += weight * f));
    const equity = me.hand_equity[c] ?? null;
    if (equity !== null) {
      cell.wq += weight;
      cell.q += weight * equity;
    }
    if (evs) {
      cell.we += weight;
      cell.ev += weight * ev!;
      evs.forEach((e, a) => (cell.e[a] += weight * e));
    }
    combos.push({ combo: deck.names[c], cls: deck.cls[c], weight, freqs, evs, ev });
  });
  node.combos = combos;
  node.matrix = cells.map((x, cls): MatrixCell => ({
    hand: HANDS[cls],
    weight: x.w / combosOf(cls),
    ...(x.w > 0 ? { freqs: x.f.map((f) => f / x.w) } : {}),
    ...(x.we > 0 ? { evs: x.e.map((e) => e / x.we), ev: x.ev / x.we } : {}),
    ...(x.wq > 0 ? { equity: x.q / x.wq } : {}),
  }));
  const ev = me.ev === null ? null : me.ev - spent(me);
  node.summary = {
    freqs: view.choices.map((c) => c.frequency),
    evs: ev === null ? null : view.choices.map((c) => (c.ev ?? 0) - spent(me)),
    ev, combos: me.combos,
  };
  return node;
}

/** Who else acts on this street, if everybody before checks, or folds to a bet. */
function upcoming(node: NodeResponse, spot: Spot, view: View): UpcomingPlayer[] {
  const path = [...node.path];
  const out = view.ahead.map((step): UpcomingPlayer => {
    path.push('0');
    const seat = spot.seats[step.player];
    return { seat, position: spot.positions[seat], stack: step.stack, path: [...path], actions: refs(step.options, step.stack, step.pot) };
  });
  // The big blind wins without a decision if everybody folds to it.
  const bb = node.players.length - 1;
  const raised = view.history.some((h) => ['bet', 'raise', 'allin'].includes(h.options[h.chosen].kind));
  if (view.street === 0 && !raised && node.actor !== bb && !out.some((u) => u.seat === bb) && node.players[bb].stack > 0)
    out.push({ seat: bb, position: spot.positions[bb], stack: node.players[bb].stack, path: [...path, '0'], actions: [] });
  return out;
}

function ending(node: NodeResponse, folded: boolean, early: boolean, pay: Payout, mc: Showdown | null, playerAt: number[]): NonNullable<NodeResponse['terminal']> {
  const { pot, players, board } = node;
  const left = players.filter((p) => !p.folded);
  const base = (p: PlayerInfo, won: number) =>
    ({ seat: p.seat, position: p.position, contributed: p.contributed, folded: p.folded, won, net: won - p.contributed });
  if (folded) {
    const [winner] = left, won = pay.take(playerAt[winner.seat], pot);
    return {
      kind: 'fold', winners: [winner.seat], text: `${winner.position} wins ${num(won)} bb uncontested`,
      payoffs: players.map((p) => base(p, p === winner ? won : 0)),
    };
  }
  const list = (often: number[]) =>
    often.map((x, i) => ({ category: CATEGORIES[i], pct: x })).filter((x) => x.pct >= 0.005).sort((a, b) => b.pct - a.pct);
  const wins = (p: PlayerInfo): number => {
    if (p.folded) return 0;
    const at = playerAt[p.seat];
    if (left.length > 2 || p.equity === null) return pay.take(at, mc?.won[at] ?? 0);
    // Between two players roker's equity is better than random deals.
    return pay.take(at, sumOf(pay.layers.map((l) => (l.players.length === 2 ? p.equity! * l.amount : l.players.includes(at) ? l.amount : 0))));
  };
  return {
    kind: 'showdown',
    text: `Showdown: ${left.map((p) => p.position).join(', ')}${early ? ' (this solve ends before the flop: the board is dealt at random, without more bets)' : board.length < 5 ? ' (the rest of the board is dealt at random)' : ''}`,
    winners: left.map((p) => p.seat),
    payoffs: players.map((p) => ({ ...base(p, wins(p)), equity: p.equity, hands: p.folded || !mc ? [] : list(mc.made[playerAt[p.seat]]) })),
    winningHands: mc ? list(mc.winning) : [],
    boardComplete: board.length === 5,
    goesOn: early && !left.some((p) => p.allin),
  };
}
