// What the words and numbers on screen mean, for people who are new to solvers.
// The texts describe what roker does and what these pages make of it (roker/node.ts): EV counts from the start
// of the hand, EQR compares it with the equity and the pot at that point.
import { potOdds } from './advice';
import { accuracyText, evText, exploitText, fmtDuration, num, pct, worth } from './poker';
import type { MatrixCell, NodeResponse, StatusResponse } from './types';

export const GROUPS = { numbers: 'Numbers', ranges: 'Ranges', preflop: 'Preflop', solver: 'Solver' };
export type GroupId = keyof typeof GROUPS;

interface Term<Id extends string> {
  group: GroupId;
  name: string;
  full?: string; // what the name stands for, or its other names
  short: string; // enough to read the screen: shown in the popover
  more: string; // the rest, in the glossary
  see?: Id[]; // related entries
}
const define = <Id extends string>(terms: Record<Id, Term<NoInfer<Id>>>) => terms;

export const TERMS = define({
  // ---- Numbers ----
  ev: {
    group: 'numbers',
    name: 'EV',
    full: 'Expected value',
    short: 'What a player wins or loses on average, in big blinds (bb), when everyone plays the strategy shown.',
    more: 'It counts from the start of the hand, so chips already put in are spent: folding the big blind is worth −1 bb, not 0. When a solve starts on the flop or later, the pot is there to be won, so both players can have a positive EV. To find the best play with a hand, compare the EVs of its actions. A gap of a few hundredths of a bb is too small to matter. With tournament prizes (ICM) it is prize money instead: what the hand adds to what the stack is worth, or takes away.',
    see: ['equity', 'eqr', 'mixed', 'icm'],
  },
  evLoss: {
    group: 'numbers',
    name: 'EV loss',
    full: 'The cost of a mistake',
    short: 'How much less a play earns on average than the best play with the same hand, in bb.',
    more: 'If calling wins 1.2 bb on average, folding loses 1.2 bb, even when this one call would have lost. What counts is the average over many hands, not how one hand ends. The Quiz page compares the loss with the pot: 0.3 bb is a lot before the flop and next to nothing in a pot of 60 bb.',
    see: ['ev', 'mixed'],
  },
  equity: {
    group: 'numbers',
    name: 'Equity',
    short: 'The share of the pot a hand or a range would win on average if the rest of the board were dealt with no more betting.',
    more: 'It only looks at the cards. Between two players 50% is an even match, between three it is 33%. Equity does not know who acts last, who can bluff or who has to fold: EV does. Between two players it is counted exactly from the flop on. Before the flop, with more players and where cards are about to be dealt, it is estimated from random deals and can be off by about a point. The Tools page can compare ranges without a solve.',
    see: ['eqr', 'ev', 'potOdds'],
  },
  eqr: {
    group: 'numbers',
    name: 'EQR',
    full: 'Equity realisation',
    short: 'How much of its share of the pot a range really wins. At 100% it gets exactly what its equity promises.',
    more: 'EQR = what the range gets from the pot ÷ (equity × pot). Above 100%, it wins more than its cards alone would: acting last and having the strongest hands both help. Below 100%, it gets less, mostly because hands that fold get nothing. Well under 100% is normal for a player who faces a bet, and before the flop. With 8 or 9 players, take it as a rough figure: the equity it is based on is an estimate.',
    see: ['equity', 'ev', 'positions'],
  },
  potOdds: {
    group: 'numbers',
    name: 'Pot odds',
    short: 'How often a call has to win to break even: the price of the call ÷ the pot once you have called.',
    more: 'Against a bet of 5 into a pot of 10, calling costs 5 and makes the pot 20: the call has to win 25% of the time. More equity than that does not always make a good call, because a hand that has to fold later does not get its full equity. A little less can be enough for a hand that can win big bets later.',
    see: ['equity', 'mdf'],
  },
  mdf: {
    group: 'numbers',
    name: 'MDF',
    full: 'Minimum defence frequency',
    short: 'How often a player has to continue against a bet, so that a bluff with nothing does not make money by itself: the pot before the bet ÷ the pot after it.',
    more: 'Against a half-pot bet it is 1 ÷ 1.5 = 67%. Use it as a benchmark after the flop, not as a rule: the solver often folds more, because the hands the bettor bluffs with could also win something by checking.',
    see: ['potOdds', 'frequency'],
  },
  combos: {
    group: 'numbers',
    name: 'Combos',
    short: 'The number of ways to hold a hand: 6 for a pair, 4 for a suited hand, 12 for an offsuit hand. All hands together make 1,326.',
    more: 'That is why AKo weighs three times as much as AKs in a range. Totals are rarely whole numbers: a hand that gets here half of the time counts for half. Cards on the board take combos away.',
    see: ['range', 'weight', 'blockers'],
  },

  // ---- Ranges ----
  grid: {
    group: 'ranges',
    name: 'Hand grid',
    short: 'One square per starting hand: pairs on the diagonal, suited hands (s) above it, offsuit hands (o) below. The colours show what the hand does.',
    more: 'The wider a colour, the more often the hand does it. The filled height shows how much of the hand is still in the range, compared with the others. “EV in the grid” adds what each hand is worth. Point at a square to see each of its combos on the right, click it to keep them there.',
    see: ['frequency', 'weight', 'evGrid'],
  },
  evGrid: {
    group: 'ranges',
    name: 'EV grid',
    short: 'What each hand wins or loses on average, counted from the start of the hand. The brighter the colour, the more.',
    more: 'The colours are relative to the hand with the largest EV in the grid, so they cannot be compared from one decision to the next: the numbers can. A hand that has to fold loses what its player has put in, which is why whole ranges can be purple. Chips that were in the pot when a solve began on the flop or later are there to be won, so weak hands can gain there too.',
    see: ['ev', 'equityGrid', 'grid'],
  },
  equityGrid: {
    group: 'ranges',
    name: 'Equity grid',
    short: 'The share of the pot, in percent, that each hand would win on average if there were no more betting. The brighter the colour, the more.',
    more: 'It compares each hand with everything the players still in can have here. The scale always goes from 0 to 100%, so colours can be compared from one decision to the next. With more players everybody has less: between three an even share is 33%. Next to the EV grid it shows which hands get more than their cards promise, and which have to give up.',
    see: ['equity', 'evGrid', 'eqr'],
  },
  range: {
    group: 'ranges',
    name: 'Range',
    short: 'All the hands a player can have at this point, and how often each of them is there.',
    more: 'A solver plays ranges, not single hands: opponents cannot see your cards, so each action has to make sense for everything you could have. A range gets smaller along the hand, because each action keeps only the hands that take it. The Ranges tab shows what every player has left.',
    see: ['weight', 'combos', 'grid'],
  },
  frequency: {
    group: 'ranges',
    name: 'Frequency',
    short: 'How often an action is taken: by the whole range on the action cards, by one hand in the grid.',
    more: '100% means always. Anything in between is a mixed strategy. In the grid it is the width of the colour, in the Breakdown tab its brightness. On a line the solver almost never takes, frequencies and EVs mean little: it had no reason to get them right.',
    see: ['mixed', 'grid'],
  },
  weight: {
    group: 'ranges',
    name: 'Weight',
    short: 'How much of a hand is still in the range, out of 100. At 30, the hand gets here 30% of the time.',
    more: 'The rest took another action earlier. Cards on the board count too: with a king on the board, one AKs in four is impossible, so AKs cannot be above 75.',
    see: ['range', 'combos'],
  },
  mixed: {
    group: 'ranges',
    name: 'Mixed strategy',
    short: 'A hand that does one thing part of the time and another the rest, because both are worth the same.',
    more: 'For the hand itself, either is fine. The shares matter for the whole range: they keep opponents from taking advantage. That is why 22 can call more often than 33 without anything being wrong. Compare the EVs of the actions, not the frequencies.',
    see: ['ev', 'frequency', 'gto'],
  },
  blockers: {
    group: 'ranges',
    name: 'Blockers',
    short: 'Cards in your hand that opponents therefore cannot have.',
    more: 'With one ace in your hand, an opponent can have AA in 3 ways instead of 6. Solvers like to bluff with cards that block the hands that would call. Blockers can even make a slightly weaker hand worth more than a stronger one.',
    see: ['combos', 'mixed'],
  },
  polarised: {
    group: 'ranges',
    name: 'Polarised range',
    short: 'A betting range made of very strong hands and bluffs, while the medium hands check.',
    more: 'It goes with big bets: strong hands want to be called, bluffs want a fold, and medium hands gain from neither. The opposite is a linear range: the best hands from the top down, without a gap.',
    see: ['range', 'frequency'],
  },

  // ---- Preflop ----
  positions: {
    group: 'preflop',
    name: 'Positions',
    full: 'UTG, BTN, SB, BB…',
    short: 'Seats are named after the order of play. SB and BB post the blinds, BTN (the button) acts last on the flop and later.',
    more: 'Before the flop, play goes UTG, UTG1, UTG2, LJ, HJ, CO, BTN, SB, BB; smaller tables leave out some of the early ones. Acting after your opponent is being in position (IP), acting before them is being out of position (OOP). Position is worth a lot, because you see what they do first. With two players the small blind has the button: it acts first before the flop and last after it.',
    see: ['eqr', 'rfi'],
  },
  rfi: {
    group: 'preflop',
    name: 'RFI',
    full: 'Raise first in, or open',
    short: 'Being the first to enter the pot before the flop, with a raise. Also called an open. The settings call it “First raise”: 2.5bb means to 2.5 big blinds.',
    more: 'The later the position, the more hands can open: fewer players are left who might have something better. Each position can have sizes of its own.',
    see: ['threeBet', 'limp', 'sizes'],
  },
  limp: {
    group: 'preflop',
    name: 'Limp',
    short: 'Entering the pot before the flop by calling the big blind, instead of raising.',
    more: 'It makes most sense in the small blind, which has already put in half of it and has one player left to beat. A raise over a limp uses the sizes of the first raise. Allowing limps makes the tree much bigger, so the setting can keep them for the small blind only, or leave them out.',
    see: ['rfi', 'tree'],
  },
  threeBet: {
    group: 'preflop',
    name: '3-bet',
    full: 'The raise after the open',
    short: 'The second raise before the flop. The big blind counts as the first bet and the open as the second, so the re-raise is the third. As a size, 3x means 3 times the raise in front of you, and 3x+1x adds one more for every caller.',
    more: 'The next raise is a 4-bet. A 3-bet after an open and a call is a squeeze. Players who will be out of position after the flop usually make it bigger, so the settings have sizes of their own for them.',
    see: ['rfi', 'raiseCap', 'sizes'],
  },
  allin: {
    group: 'preflop',
    name: 'All-in',
    full: 'Jam, shove',
    short: 'Betting everything you have left. Also called a jam or a shove.',
    more: 'With less than about 10 bb, going all-in or folding is close to the best strategy: that is push/fold. Once everyone in the hand is all-in there is nothing left to decide, and each player gets their equity on average.',
    see: ['equity', 'stack'],
  },
  ante: {
    group: 'preflop',
    name: 'Ante',
    short: 'Chips every player puts in before the cards are dealt, on top of the blinds.',
    more: 'They belong to the pot and do not count towards a call. With more to win, everyone plays more hands. In many tournaments only the big blind puts in an ante, for the whole table: that is a setting of its own.',
    see: ['potOdds'],
  },
  rake: {
    group: 'preflop',
    name: 'Rake',
    short: 'The part of each pot that a poker room keeps, in percent and up to a limit.',
    more: 'With rake, small pots are worth less, so the right strategy is a little tighter, above all for calls. Keep that in mind for cash games. Tournaments take nothing from the pots. The settings of a solve have it under “What is played for”.',
  },

  icm: {
    group: 'preflop',
    name: 'ICM',
    full: 'Independent chip model',
    short: 'What tournament stacks are worth in prize money. Doubling your chips does not double it, so losing chips costs more than winning them brings.',
    more: 'It takes each player’s share of the chips as the chance to win, and works out the other places in the same way. Near the money it makes calling all-in expensive. How expensive is the bubble factor: at 1.5, losing costs one and a half times what winning brings, and a call for all your chips has to win 60% of the time instead of 50%. The Tools page works both out for any stacks and prizes. In solves with prizes, EVs are prize money.',
    see: ['ev', 'potOdds', 'allin'],
  },

  // ---- Solver ----
  gto: {
    group: 'solver',
    name: 'GTO',
    full: 'Game theory optimal',
    short: 'A strategy that leaves nothing to gain: no player does better by changing only their own play.',
    more: 'This balance is called a Nash equilibrium, and solvers look for it. With two players, it means that you cannot lose in the long run whatever the opponent does, over both positions and without rake. With three or more there is no such guarantee, but it is still the usual reference. Against players who make mistakes, other strategies win more.',
    see: ['exploitability', 'mixed', 'cfr'],
  },
  exploitability: {
    group: 'solver',
    name: 'Exploitability',
    short: 'How much a perfect opponent could still gain against this strategy, on average. 0 is a perfect solution.',
    more: 'The solve settings show it under the progress bar, in % of the pot, or in bb per 100 hands (bb/100) before the flop. More iterations bring it down. Below about 0.5% of the pot, what is left hardly matters for study. “Stop when exploitable for” in the settings ends a solve once it is that good. Exact solves know this number. Those that deal random hands, such as all those from preflop on or with three or more players, have to look for it: each player in turn tries to find better play while the others go on as in the solve. That does not find everything, so read it as “at least”: in tests, the exploitability was 1.2 to 2 times as high, more so with more players. So ask for about half of what you need. Without a target, the button Check accuracy looks once.',
    see: ['gto', 'iterations'],
  },
  judging: {
    group: 'solver',
    name: 'Judging a hand',
    full: 'The Review page',
    short: 'The solver plays the very hand you played, with the same stacks, bets and cards, and compares what you did with what earns most on average.',
    more: 'It solves the hand from the start for the decisions before the flop. Then it solves each later street again on the cards that came, with the hands that everybody can have by then. People also do what no solver does, such as going all-in with 40 bb or limping behind three others. Then it takes them to hold the hands that lose the least by it: pairs, big aces and suited hands rather than 72. That is a fair guess, but if you know better what somebody has, trust that. Small differences count as equal, because a solve of a few seconds is only so precise. It counts chips, so near the money, folding is often better than it says.',
    see: ['evLoss', 'mixed', 'gto'],
  },
  iterations: {
    group: 'solver',
    name: 'Iterations',
    full: 'Deals, in solves with random hands',
    short: 'How many times the solver has replayed the spot and corrected its strategy. Exact heads-up solves need a few hundred, solves with random deals millions.',
    more: 'Exact means heads-up from the flop, turn or river on. Such a solve ends as soon as it is good enough. Everything else deals random hands until its time is over, or until it is as good as its settings ask for: 1 million is a start, 5 million or more are better for a whole hand, and big tables gain from still more. Too few show up as strange gaps between similar hands. “Continue” in the library goes on with a saved solve where it stopped.',
    see: ['cfr', 'exploitability'],
  },
  cfr: {
    group: 'solver',
    name: 'CFR and MCCFR',
    full: 'Counterfactual regret minimisation',
    short: 'How the solver learns: it plays against itself, and plays more of what would have done better. The exact engine goes through every action and every card each time, the sampling one (MCCFR) through random deals, which suits bigger spots.',
    more: 'The strategy you see is the average over all iterations: that average is what gets close to GTO. Auto picks the exact engine for heads-up spots from the flop on, if they fit in memory, and sampling for everything else.',
    see: ['iterations', 'gto', 'exploitability'],
  },
  sizes: {
    group: 'solver',
    name: 'Bet and raise sizes',
    full: '33%, 2.5x, 3bb, geo, allin',
    short: 'The sizes the solver may use. 33% is a third of the pot, 2.5x is 2.5 times the bet in front of you, 3bb is three big blinds. Separate several with commas.',
    more: 'The solver only knows the sizes you give it. One or two per street are usually enough, and each one makes the tree bigger. geo bets the same share of the pot on every street so that the last bet is all-in, allin is the whole stack, and none leaves out a bet. A size that takes most of the stack becomes an all-in: from where on is a setting.',
    see: ['tree', 'rfi', 'threeBet'],
  },
  raiseCap: {
    group: 'solver',
    name: 'Raises per street',
    short: 'The most raises after the first bet on one street, all players together. After that, players can only call or fold.',
    more: '1 means a bet and one raise, 0 only bets. More is closer to real play with deep stacks, but the tree grows fast. Before the flop there is a list of sizes for each raise instead: one that is empty ends the raising there.',
    see: ['threeBet', 'tree'],
  },
  flopPlayers: {
    group: 'solver',
    name: 'Players on a flop',
    short: 'In a solve from preflop to the river: the most players who see a flop. Once that many are in, the others can only raise or fold, unless they call an all-in.',
    more: 'Pots with many players are rare, and they cost most of the tree: with two players at most it takes about a tenth of the memory of three. The price is that some calls are missing, above all those of the big blind behind another caller.',
    see: ['tree'],
  },
  stack: {
    group: 'solver',
    name: 'Effective stack',
    short: 'The smaller stack of two players who face each other: neither can win or lose more than that.',
    more: 'With 100 bb against 25 bb, both play for 25. Uniform gives every player the same stack, Per seat sets them one by one.',
    see: ['allin'],
  },
  tree: {
    group: 'solver',
    name: 'Tree and nodes',
    short: 'The tree holds every way the hand can go with your settings. Each node is one point in it: a decision, a card to deal or the end of the hand.',
    more: 'Every extra size, raise or player multiplies the nodes, and with them the time and memory a solve takes. If a solve is slow or does not fit in memory, remove a size or a raise first. From preflop on with many players, fewer raises per street and fewer players on the flop make the biggest difference.',
    see: ['sizes', 'raiseCap', 'flopPlayers'],
  },
  buckets: {
    group: 'solver',
    name: 'Buckets',
    full: 'Abstraction',
    short: 'Groups of similar hands that share one strategy. Solves with random deals need them for later streets, because there are too many boards to store.',
    more: 'Hands are grouped by how strong they are and by how much they can still improve. So on those later streets two similar hands play the same way, and the result is approximate. In exact solves, and on the first street of the others, each hand has its own strategy.',
    see: ['tree', 'cfr'],
  },
  runout: {
    group: 'solver',
    name: 'Runout',
    short: 'The cards still to come on the board. When the betting ends before the river, the results are averaged over them.',
    more: 'One lucky or unlucky river says nothing about a decision. The average does.',
    see: ['equity'],
  },
});
export type TermId = keyof typeof TERMS;

/** Entries of a group, or those that match a search: names first, then the texts. */
export function findTerms(group: GroupId, query: string): TermId[] {
  const ids = Object.keys(TERMS) as TermId[];
  const q = query.trim();
  if (!q) return ids.filter((id) => TERMS[id].group === group);
  // From the start of a word, and the whole word for one or two letters: "ev" is in "every".
  const escaped = q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const re = new RegExp((/^\w/.test(q) ? '\\b' : '') + escaped + (q.length < 3 ? 's?(?!\\w)' : ''), 'i');
  const inName = (id: TermId) => re.test(`${TERMS[id].name} ${TERMS[id].full ?? ''}`);
  const inText = (id: TermId) => re.test(`${TERMS[id].short} ${TERMS[id].more}`);
  return [...ids.filter(inName), ...ids.filter((id) => !inName(id) && inText(id))];
}

/** What an example is about: the spot on screen, and what is being pointed at. */
export interface Here {
  node: NodeResponse | null;
  status: StatusResponse | null;
  seat?: number | null; // whose number it is (default: the player to act)
  cell?: MatrixCell | null; // the hand shown in the breakdown
}

const bb = (x: number) => `${num(x)} bb`;
const count = (x: number) => x.toLocaleString('en-US', { maximumFractionDigits: 1 });

/** The term explained with the numbers of the solve on screen, or null when it shows none. */
export function example(id: TermId, { node, status, seat = null, cell = null }: Here): string | null {
  const tree = status?.tree;
  if (status && tree) {
    const exact = tree.algorithm.startsWith('exact');
    switch (id) {
      case 'exploitability': {
        const text = exploitText(status);
        const checked = accuracyText(status);
        return checked ? `At least ${checked.average} on average. By player: ${checked.seats}.`
          : text ? `${text[0].toUpperCase()}${text.slice(1)}.`
          : exact ? null : 'Not measured yet. Press “Check accuracy” in the solve settings.';
      }
      case 'iterations': {
        const ms = status.elapsedMs;
        const time = ms < 100 ? 'less than 0.1s' : ms < 10000 ? `${num(ms / 1000, 1)}s` : fmtDuration(ms);
        return `${count(status.iteration)} iterations in ${time}.`;
      }
      case 'cfr':
        return exact
          ? 'Every hand and every card, nothing random.'
          : 'MCCFR, with random deals.';
      case 'tree':
        return `${count(tree.nodes)} nodes${tree.decisionNodes === null ? '' : `, ${count(tree.decisionNodes)} of them decisions`}.`;
      case 'buckets':
        return tree.abstraction.includes('buckets')
          ? `${tree.abstraction.replace(/^.*then /, '')}.`
          : 'None: every hand has its own strategy.';
    }
  }
  if (!node) return null;

  const seats = node.players;
  const live = seats.filter((p) => !p.folded);
  const actor = seats.find((p) => p.isActor);
  const p = seats.find((x) => x.seat === seat) ?? actor ?? live[0];
  const who = p.position;
  const actions = node.actions ?? [], { unit } = node;
  const ev = (x: number) => evText(x, unit).replace('-', '−');
  const same = unit === 'bb' ? 0.03 : 0.03 * node.perBb;

  // These only depend on the bets, so they hold on every line.
  if (id === 'positions') {
    const names = seats.map((x) => x.position);
    const after = names.length === 2 ? [names[1], names[0]] : [...names.slice(-2), ...names.slice(0, -2)];
    return `Before the flop: ${names.join(', ')}. After it: ${after.join(', ')}.`;
  }
  const call = actions.find((a) => a.type === 'call');
  if (id === 'potOdds') {
    const odds = potOdds(node);
    return odds && `${actor!.position} calls ${bb(odds.cost)} to play for ${bb(odds.pot)}: the call has to win ${pct(odds.need)} of the time.`;
  }

  if (live.length < 2) return id === 'equity' ? `Everyone else folded: ${live[0].position} gets the whole pot.` : null;
  const rare = live.find((x) => x.rangeCombos < 1);
  const dealt = node.board.length;
  const possible = ((52 - dealt) * (51 - dealt)) / 2;
  const freqs = node.summary?.freqs ?? [];
  const folds = freqs[actions.findIndex((a) => a.type === 'fold')] ?? 0;
  const actionList = (fs: number[]) =>
    actions
      .map((a, i) => ({ label: a.label, f: fs[i] }))
      .filter((x) => x.f >= 0.0005)
      .sort((x, y) => y.f - x.f)
      .map((x) => `${x.label} ${pct(x.f)}`)
      .join(', ');
  // The two actions a hand splits between, when both are common and worth the same.
  const split = (c: MatrixCell | null): [number, number] | null => {
    if (!c?.freqs || !c.evs) return null;
    const f = c.freqs, e = c.evs;
    const [a, b] = f.map((_, i) => i).sort((x, y) => f[y] - f[x]);
    return b !== undefined && f[b] >= 0.25 && Math.abs(e[a] - e[b]) <= same ? [a, b] : null;
  };
  // What the hand's best action is worth, next to the second best.
  const bestPlay = (c: MatrixCell | null): string => {
    if (!c?.evs || c.evs.length < 2) return '';
    const e = c.evs;
    const [a, b] = e.map((_, i) => i).sort((x, y) => e[y] - e[x]);
    return e[a] - e[b] < same
      ? ` With ${c.hand}, ${actions[a].label} (${ev(e[a])}) and ${actions[b].label} (${ev(e[b])}) are worth about the same.`
      : ` With ${c.hand}, ${actions[a].label} is best: ${ev(e[a])}, against ${ev(e[b])} for ${actions[b].label}.`;
  };
  const onlyActor = (what: string) =>
    actor ? `${what} is only shown for the player to act, ${actor.position}.` : `${what} is only shown when a player has to act.`;

  const text = ((): string | null => {
    switch (id) {
      case 'ev': {
        if (p.ev == null) return onlyActor('EV');
        if (unit === 'prize') return `On average ${who} ${p.ev < 0 ? 'loses' : 'gains'} ${worth(Math.abs(p.ev), unit)} in this hand.${bestPlay(cell)}`;
        const range =
          p.ev >= -0.005
            ? `On average ${who} ends the hand ${ev(Math.max(0, p.ev))} bb up.`
            : `On average ${who} ends the hand ${ev(-p.ev)} bb down.` +
              (folds > 0 && -p.ev < p.contributed - 0.005 ? ` Folding every hand would cost ${bb(p.contributed)}.` : '');
        return range + bestPlay(cell);
      }
      case 'equity':
        if (p.equity == null) return null;
        return (
          `With no more betting, ${who} would get ${pct(p.equity)} of the ${bb(node.pot)} pot: ${bb(p.equity * node.pot)}.` +
          (live.length > 2 ? ` Between ${live.length} players, an even share is ${pct(1 / live.length)}.` : '')
        );
      case 'eqr': {
        if (unit === 'prize') return 'Not shown with prizes: the EV is money, and does not compare with a share of the pot.';
        if (p.eqr == null || p.ev == null || p.equity == null) return onlyActor('EQR');
        const gets = p.ev + p.contributed;
        if (gets < -0.005)
          return `On this line ${who} still does worse than by folding every hand, so the numbers are not settled yet. More iterations help.`;
        return (
          `The equity of ${who} is worth ${pct(p.equity)} of ${bb(node.pot)}, so ${bb(p.equity * node.pot)}. ` +
          `It really gets ${bb(Math.max(0, gets))} from the pot` +
          (p.contributed > 0 ? ` (EV ${ev(p.ev)} plus the ${bb(p.contributed)} already put in)` : '') +
          `: EQR ${pct(Math.max(0, p.eqr), 0)}.` +
          (folds > 0.05 && p.eqr < 1 ? ` The ${pct(folds)} of hands that fold get nothing.` : '')
        );
      }
      case 'mdf': {
        const last = node.history.at(-1);
        const other = live.find((x) => x !== actor);
        // Only a bet after the flop that one player has to answer alone. A raise also risks the raiser's
        // first bet, and players who already folded to the bet shared the defence.
        if (!actor || !other || !call || live.length > 2 || node.street === 0 || actor.committed > 0) return null;
        if (last?.kind !== 'action' || last.seat !== other.seat) return null;
        const before = node.pot - other.committed;
        return `${other.position} bets ${bb(call.added)} into ${bb(before)}, so the benchmark for ${actor.position} is ${pct(before / (before + call.added), 0)}. The solver continues ${pct(1 - folds, 0)} of the time.`;
      }
      case 'evLoss': {
        if (!cell?.evs || cell.evs.length < 2) return null;
        const e = cell.evs, best = e.indexOf(Math.max(...e));
        const others = e.map((x, i) => ({ i, loss: e[best] - x })).filter((x) => x.i !== best).sort((x, y) => x.loss - y.loss);
        return `With ${cell.hand}, ${actions[best].label} is best. ${others.map((x) => `${actions[x.i].label} loses ${worth(x.loss, unit)}`).join(', ')}.`;
      }
      case 'combos':
        return `${who} has ${count(p.rangeCombos)} combos here, out of ${count(possible)} possible${dealt ? ' with this board' : ''}.`;
      case 'range':
        return `${live.map((x) => `${x.position} ${pct(x.rangeCombos / possible)}`).join(', ')} of all possible hands.`;
      case 'frequency':
        return actor ? `${actor.position}: ${actionList(freqs)}.` : null;
      case 'grid':
        return cell?.freqs ? `${cell.hand}: ${actionList(cell.freqs)}${cell.ev == null ? '' : `, EV ${ev(cell.ev)}`}.` : null;
      case 'evGrid':
        return cell?.ev == null ? null : `${cell.hand}: EV ${ev(cell.ev)}.${bestPlay(cell)}`;
      case 'equityGrid':
        return actor && cell?.equity != null ? `${cell.hand} would win ${pct(cell.equity)} of the pot against what ${live.filter((x) => x !== actor).map((x) => x.position).join(' and ')} can have.` : null;
      case 'weight':
        return actor && cell?.freqs ? `${actor.position} gets here with ${pct(cell.weight, 0)} of its ${cell.hand}.` : null;
      case 'mixed': {
        // The hand being looked at, else the one that shows it best.
        const score = (c: MatrixCell) => (split(c) ? c.weight * c.freqs![split(c)![1]] : 0);
        const best = split(cell) ? cell! : [...(node.matrix ?? [])].sort((x, y) => score(y) - score(x))[0];
        const ab = split(best ?? null);
        if (!ab) return null;
        const part = (i: number) => `${actions[i].label} ${pct(best.freqs![i])} (EV ${ev(best.evs![i])})`;
        return `${best.hand}: ${part(ab[0])}, ${part(ab[1])}.`;
      }
      default:
        return null;
    }
  })();
  // A line that is (almost) never taken keeps leftovers from the first iterations.
  return text && rare ? `Almost no hand of ${rare.position} gets here, so the numbers on this line mean little.` : text;
}
