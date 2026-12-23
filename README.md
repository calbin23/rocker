# Roker

A GTO solver for no-limit hold'em, written in Rust.

- **2 to 9 players**, from preflop to the river or starting from any flop, turn or river
- **Any bet and raise sizes** per street, position and pot type, in percent of the pot, multiples,
  big blinds, geometric or all-in
- **Different stacks** for every player, antes, big blind antes, side pots, rake
- **ICM** with any prizes and field size, and knockout bounties
- **Stored solves** that can be looked at, resumed after an interruption, or refined spot by spot
- **Your own hands**: replays what you have played on Winamax and tells what every decision was worth
- Two engines: one solves heads-up spots **exactly**, the other handles everything else by sampling
- **Command line and graphical interface**, which runs in the browser and shows strategies on a grid

## Quick start

You need a recent [Rust](https://rustup.rs) (built and tested with 1.100). The build is tuned to the
machine it runs on and makes use of AVX2 if the processor has it.

```sh
cargo build --release
alias roker=target/release/roker

roker example flop > flop.toml     # also: heads-up, six-max, nine-max, push-fold, icm, multiway
roker estimate flop.toml           # how large is it, and does it fit in memory?
roker solve flop.toml              # writes flop.rkr; Ctrl-C stops and saves
roker view flop.rkr                # strategy of the first player to act
roker view flop.rkr "x b33% c x" --board 5c --hand AQs
```

The first solve that starts preflop has to group all postflop hands. That takes about 20 seconds
and 400 MB in `~/.cache/roker` (or `$ROKER_CACHE`), where later solves find the result.

## Graphical interface

The interface becomes part of the program if it is built first, which takes
[Node.js](https://nodejs.org) 22.12 or later:

```sh
(cd ui && npm ci && npm run build)
cargo build --release
roker serve                        # then open http://localhost:8118
```

- **Study** goes through a hand on a 13 × 13 grid, which shows strategies, EVs, equities or ranges.
  Pointing at a player's name in the hand so far shows the range of that decision and how it was
  played. *Change* opens a window with the settings of a new solve, the library of stored ones, which
  can be continued there, and the queue, where the same spot can be solved for several numbers of
  players and stacks. Settings can be kept under a name. A solve can end before the flop, which makes
  it much smaller and faster. Solves are named after their settings, such as *6-max 100bb, preflop
  only, open 2.5bb*.
- **Stop when exploitable for** ends a solve once it is as good as you ask for, instead of after some
  time. See [solving until it is good enough](#solving-until-it-is-good-enough).
- **Fast mode**, at the top while a solve is running, refreshes the strategy on screen about every 30
  seconds instead of every few. The solver has to wait during each refresh, which costs about 9% of
  the time when sampling and 3 to 4% with the exact engine; fast mode keeps that below about 2%.
- **Solve this spot exactly**, next to the actions in Study, takes a spot between two players out of
  a solve that groups hands, and gives it to the exact engine. If that has been done already, the
  button opens the result. See [refining a spot](#refining-a-spot).
- **Go on from a flop**: where a solve that ends before the flop reaches a showdown, pick three cards
  to solve the betting after them, with the ranges that the players have there. Between two players
  that is exact. With more it is solved by sampling, for 5 minutes.
- **Quiz** picks a spot of a solve and a hand, and says how good your choice was.
- **My hand** takes a table, your cards and what everybody did, and says what to do next, and why.
- **Review** replays the hands that you have played on Winamax and judges your decisions. See
  [reviewing hands](#reviewing-hands).
- **Tools** calculates the equity of ranges and the value of stacks in prize money.
- Underlined words are explained when you point at them, and in the glossary.

EVs are counted from the start of the hand here, so folding the big blind is worth −1 bb and not 0.
In a spot that is solved on its own they are counted from the start of that spot, so there they are
higher by what a player had put in before. In solves with prizes (ICM) they are prize money. The
sampling engine does not store EVs. They are estimated for the spot on screen, which takes about
half a second after its strategy is there.

Solves are stored in the folder `solves`, unless `roker serve FOLDER` names another one, and are the
same files that the command line uses. Only programs on the same computer can connect. Ctrl-C stops
the server and stores the solve that is running.

### Reviewing hands

The Winamax client writes every hand into a text file. *Review* finds these by itself on Windows, also
from within WSL; *Other folder* takes any other place. Hold'em hands are listed by tournament, other
games are left out. The arrow keys go through a hand and from one to the next, and hands that you play
meanwhile show up when you come back to the page.

**Judge this hand** solves that very hand: with the stacks, blinds and antes of the table, the bet
sizes that were used, and the cards that came. First comes the hand from the start, for the decisions
before the flop. Then every later street is solved again on its real board, with the ranges that were
found so far. That takes 20 seconds to two minutes, and a tournament can be judged in one go. *Mistakes* lists the
most expensive decisions of all hands that were judged. A hand takes about 10 MB in the folder with the
solves, up to 40 with many players, and can be opened in *Study*. *Free the space* keeps the results and
drops the rest.

What to keep in mind:

- People do what no solver does, for example go all-in with 40 big blinds. Then the solver takes them to
  hold the hands that lose the least by it, see [how it works](#how-it-works).
- Decisions that are nearly as good as the best one, within 4% of the pot, count as good. Two solves of a
  few seconds differ by about as much.
- It counts chips. Prizes, bounties and rake are left out, so close to the money it is right to fold more.

## Commands

| Command | What it does |
| --- | --- |
| `solve FILE` | Solves a configuration (`.toml`) or goes on with a stored solve (`.rkr`). `--time 10m`, `--target 0.5` (percent of the pot), `--steps N` and `--threads N` set limits, `--compact` keeps only the strategies. |
| `view FILE LINE` | Strategy, values and equities after a line of play. `--board` gives the cards dealt since the start, `--hand` lists single combinations, `--runouts` and `--flops` compare all next cards or flops, `--json` prints everything. |
| `verify FILE` | Measures how much each player could still gain by deviating. |
| `spot FILE LINE` | Writes a point of a solve as a configuration of its own, to solve it again with more bet sizes or exactly. |
| `estimate`, `info`, `compact`, `example` | Size of a solve before starting it, content of a file, a much smaller file for looking only, example configurations. |
| `equity`, `icm` | All-in equity of ranges, prize equity of stacks. |
| `serve FOLDER` | Starts the graphical interface. `--port` sets another port than 8118. |

A line lists actions separated by spaces: `f` fold, `x` check, `c` call, `a` all-in, and `b` or `r`
with the total bet in big blinds (`r2.5`) or as a share of the pot (`b50%`). The closest size in the
tree is taken.

### Refining a spot

Preflop solves group similar hands, so a single flop in them is only as good as the grouping. For a
closer look, cut out the spot and solve it again. Heads-up it is then solved exactly:

```sh
roker spot six-max.rkr "r2.5 f f f f c" --board Ks7h2d -o spot.toml
roker solve spot.toml
```

A solve that ends before the flop goes on in the same way, from any board:

```sh
roker spot preflop.rkr "r2.5 c" --board Ks7h2d -o spot.toml
```

## Configuration

A file describes either a `[game]` (a hand from the start) or a `[spot]` (a postflop situation with
given ranges). Everything else is optional. The files in [examples](examples) show both.

```toml
[game]
stacks = [100, 100, 60, 100, 100, 100]  # in the order of acting preflop; blinds come last
blinds = [0.5, 1]
ante = 0                                # from everybody
bb_ante = 0                             # from the big blind for everybody
empty = ["SB"]                          # seats that nobody has; can be left out

# or

[spot]
board = "Qs7h2d"                        # 3 to 5 cards
pot = 5.5
stacks = [97.5, 97.5]                   # in the order of acting postflop
ranges = ["99-22,AJs-A2s,KTs+,T9s:0.5", "22+,A2s+,KTo+"]
names = ["BB", "BTN"]
```

Ranges list hands separated by commas: `AA`, `AKs`, `AK`, `77+`, `ATs+`, `99-66`, `A5s-A2s`,
`JTs-87s`, `AhKh` or `random`, each with an optional weight such as `:0.5`.

Bet sizes are lists such as `["33%", "75%"]`. Besides percentages of the pot there are multiples of
the last bet (`3x`), with extra for each caller (`3x+1x`), fixed sizes (`2.5bb`), the same share of
the pot on every street until all-in (`geo`), and `allin`.

| Section | Keys (default) |
| --- | --- |
| `[preflop]` | `only` (false: with `true` the hand ends with the betting before the flop, and hands are compared as if everybody checked to the river), `limp` (`"sb"`; or `"none"`, `"all"`), `open` (`2.5bb+1bb`), `open_by_position` (e.g. `{ SB = ["3bb"] }`), `3bet` (`3x+1x`), `3bet_oop` (`4x+1x`), `4bet` (`2.3x`), `4bet_oop`, `5bet` (`allin`), `max_flop_players` (3), `max_allin_players` (9: the same for calls of an all-in), `cold_call_raises` (1: players with no money in may call up to this many raises), `allin_below` (20: always offer all-in up to this stack), `allin_threshold` (0.5: raises of more than this share of the stack become all-in) |
| `[postflop]` | `bet` (`50%`), `raise` (`60%`), `donk` (same as `bet`; `[]` for none), `max_raises` (2 per street), `allin_spr` (1.5: always offer all-in up to this stack-to-pot ratio), `allin_threshold` (0.67), `max_players` (9: with more players in the pot, everybody checks). Subsections `flop`, `turn`, `river` and `multiway` can override the first four. |
| `[played]` | A hand that was played: `line` with everything that was done, as for `roker view` but with total bets in big blinds only (`f r2.5 c f`), `board`, and the `player` who is judged with their `hand`. The tree has every step of the line, and the solve ends with what the decisions of that player were worth. |
| `[icm]` | `payouts`, `others` (stacks at other tables), `field` (`[[100, 25]]` for 100 more players with 25 each), `bounties` (paid at once for knocking out each player) |
| `[rake]` | `percent`, `cap` (none), `no_flop_no_drop` (true) |
| `[abstraction]` | Hand groups on `flop`, `turn` and `river` for the sampling engine (1024, 512 and 256 preflop; 512 made for the board in a spot, where 0 keeps all hands apart) |
| `[solve]` | `engine` (`"auto"`, `"exact"`, `"sampling"`), `target` (0.3 percent of the pot, exact engine), `sampling_target` (the same for the sampling engine; none), `time` in seconds (5 minutes for the sampling engine if it has no other limit), `max_iterations` (1000), `max_deals`, `threads` (all), `max_memory` in GiB (85% of what is free), `checkpoint` (saves every 300 seconds), `compress` (16-bit tables, chosen by the target), `seed` |

Amounts may be in any unit as long as it is the same throughout; results are in big blinds.

### Solving until it is good enough

How good a solve is can be told by its exploitability: what the players could gain on average by
deviating while the others stick to their strategies. The exact engine knows it and stops at
`target`. The sampling engine stops at `sampling_target` if there is one, and `--target` sets both:

```sh
roker solve heads-up.toml --target 2 # percent of the pot: 0.03 bb per hand, or 3 bb/100
roker solve heads-up.rkr --target 1  # goes on from there
```

Both a target and a time limit end a solve with whichever comes first. With a target alone it goes
on until it gets there, or until it is stopped. Half the exploitability takes about four times as
long, and with three or more players there is no guarantee to get anywhere near zero.

The sampling engine has to find out how good it is. At growing intervals it trains a
counter-strategy for every player and measures what these gain; before it believes that it is done,
it trains them longer. This takes about a tenth of the time, up to a third more for the last check,
and half as much memory again. The result is a lower bound: in tests, the exploitability was 1.2 to
2 times as high, more so with more players. So ask for about half of what you need. A longer check
with `roker verify` finds more.

### Memory

The tree grows quickly with more sizes, raises and players. `roker estimate` tells the size in a
moment. For full tables, `max_flop_players = 2` makes the largest difference: it takes about a tenth
of the memory of 3. Otherwise try one bet size on the turn and river, `max_raises = 1`, or
`donk = []`. A heads-up spot that is too large for the exact engine is solved by sampling instead,
unless `engine = "exact"` insists.

## How it works

**The exact engine** solves heads-up spots from the flop on without grouping hands. It runs
discounted counterfactual regret minimisation over the whole tree and all runouts, and knows its
exact distance from equilibrium at any time.

- All hands of a player are processed together, 16 at a time, and showdowns for eight betting lines
  at once in linear time, with blockers taken into account.
- Runouts that differ only in suits are solved once.
- Tables take 16 bits per number, scaled for each board and street. That is accurate to about 0.05%
  of the pot; lower targets switch to 32 bits.
- Parts of the tree that the opponent never reaches are skipped and caught up later.
- In the first iterations the opponent sometimes acts at random, so that rare lines are trained too.
  This avoids most of the setbacks that otherwise occur when a player discovers an unused line late.

**The sampling engine** covers everything else: more than two players, preflop, or trees too large
to solve exactly. It is Monte Carlo counterfactual regret minimisation with external sampling, which
deals random cards, samples what the opponents do and updates every hand a player could hold in one
go.

- Hands are grouped by how they fare against different opponent ranges (river) and by the whole
  distribution of their equity (flop and turn). In spots the groups are made for the board at hand.
- Threads share one set of tables without locks.
- Preflop all-ins are averaged over four boards per deal.

With more than two players this method is not guaranteed to reach an equilibrium, although the
strategies are strong in practice. `roker verify` measures what each player could still gain.

**Hands that were played** contain steps that nobody takes in equilibrium. A plain solve has no hands
behind them and never visits what comes next, so it has no answer to them. With `[played]`, two things
are different along the line:

- Everybody slips there now and then: a hand takes the step that was played by mistake, and the less
  that costs, the more often it does (a quantal response). So behind an all-in of 40 big blinds are AK
  and middle pairs, and not just any two cards. The player who is judged slips into all other actions as
  well, because what a mistake costs depends on how the others answer to it.
- The deals follow the line more often than the strategies would, and count for so much less (importance
  sampling, as in online outcome sampling).

Off the line, sizes and callers are few, which keeps the tree small.

**ICM** prize equities follow the Malmuth-Harville model and are computed, not sampled, for fields
of thousands of players as well.

### Accuracy and speed

Measured on a Ryzen 5 3600X (6 cores, 12 threads, 16 GB).

| Exact engine | Size | Result |
| --- | --- | --- |
| [Single-raised pot, flop](examples/flop.toml), 100bb, 2 bet sizes, 2 raises | 2,365 nodes, 4.7 GiB | 1% of the pot in 60 s, 0.5% in 80 s, 0.3% in 105 s |
| The same with 1 raise and one size on later streets | 545 nodes, 32-bit | 0.15% of the pot in 37 s |

| Sampling engine | Size | Deals per second |
| --- | --- | --- |
| [Push or fold](examples/push-fold.toml), heads-up, 10bb | 5 nodes | 270,000 |
| [Heads-up](examples/heads-up.toml), 100bb, 2 bet sizes | 15,800 nodes | 85,000 |
| [Six-max](examples/six-max.toml), 100bb | 48,000 nodes | 71,000 |
| [Nine-handed](examples/nine-max.toml), 14 to 60bb | 1.28 million nodes | 49,000 |

Every deal updates all hands of all players. Push or fold is within 0.0001 bb of equilibrium after
ten seconds. Full tables need much longer than the heads-up example.

The weighting of iterations was chosen by experiment. These are the distances from equilibrium
in percent of the pot, as geometric means over 15 turn spots:

| Iterations | 40 | 60 | 80 | 100 | 150 | 200 | 300 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Default**: discounted CFR, α = 1.5, β = 0, γ = 4, early random actions | 1.38 | 0.67 | 0.42 | 0.30 | 0.15 | 0.10 | 0.05 |
| Without random actions | 1.80 | 0.82 | 0.51 | 0.34 | 0.17 | 0.11 | 0.05 |
| γ = 2 | 1.56 | 0.76 | 0.47 | 0.33 | 0.16 | 0.10 | 0.05 |
| β = 0.5 | 2.15 | 0.99 | 0.55 | 0.38 | 0.19 | 0.11 | 0.06 |
| α = 2 | 1.50 | 0.73 | 0.47 | 0.34 | 0.19 | 0.13 | 0.07 |
| Discounted CFR+ | 1.52 | 0.82 | 0.48 | 0.32 | 0.21 | 0.11 | 0.07 |
| HS-DCFR(30) for 300 iterations | 4.69 | 1.81 | 0.91 | 0.49 | 0.22 | 0.14 | 0.08 |

## Development

```sh
cargo test                # includes comparisons with slow reference implementations
cargo clippy --all-targets

cd ui
npm run dev               # the interface with live updates on port 5173; needs `roker serve`
npm run check             # types
npm test
```

The library behind the command line starts in [src/solve.rs](src/solve.rs) (set up and run a solve),
[src/view.rs](src/view.rs) (read results) and [src/store.rs](src/store.rs) (files). The server is in
[src/server](src/server): [desk.rs](src/server/desk.rs) runs the solves and
[api.rs](src/server/api.rs) answers the interface, which is written in Svelte and TypeScript and lives
in [ui](ui). Its pages were made for another solver:
[ui/src/lib/roker](ui/src/lib/roker) translates between them and roker. Hands come from
[src/winamax.rs](src/winamax.rs), which reads the files, and [src/history.rs](src/history.rs), which
turns a hand into something to solve.

## Ideas

None of this exists yet. The first three are planned in this order; the rest is open.

1. **Trainer**: play hands against a stored solve and see after each decision how much value it lost.
2. **Blockers and dice**: which of the opponent's calls and folds a hand makes less likely, and a
   random number to play mixed strategies with.
3. **Node locking**: fix what a player does at some point and solve again, to find the best answer to
   a known tendency.

**Studying**

- Compare two solves side by side, with the differences highlighted
- Solve a spot exactly on a weighted set of flops and average the results
- Notes and bookmarks for interesting spots
- Review hands of other poker rooms, for example in the open [PHH](https://phh.readthedocs.io/) format, and
  count prizes and bounties in them
- Export grids as images and strategies as CSV

**Solving**

- Find good bet sizes automatically, by
  [moving them between short solves](https://ojs.aaai.org/index.php/AAAI/article/view/8401/8260)
- Refine spots without taking the ranges as given, by
  [safe subgame solving](https://arxiv.org/abs/1705.02955)
- Better answers to lines that are never played in equilibrium, by quantal response equilibrium, in
  which players sometimes make mistakes

**Tournaments and other games**

- [Future game simulation](https://icmizer.com/en/blog/how-fgs-future-game-simulation-calculator-works),
  which adds the blinds of the next hands to ICM
- Straddles, short deck and pot-limit Omaha

## Literature

- Brown and Sandholm, [Solving imperfect-information games via discounted regret minimization](https://arxiv.org/abs/1809.04040)
- Zhang, McAleer and Sandholm, [Faster game solving via hyperparameter schedules](https://ojs.aaai.org/index.php/AAAI/article/view/38784)
- Xu et al., [Minimizing weighted counterfactual regret with optimistic online mirror descent](https://arxiv.org/abs/2404.13891)
- Brown and Sandholm, [Superhuman AI for multiplayer poker](https://noambrown.github.io/papers/19-Science-Superhuman_Supp.pdf) (supplement)
- Johanson et al., [Accelerating best response calculation in large extensive games](https://www.ijcai.org/Proceedings/11/Papers/054.pdf)
- Johanson et al., [Efficient Nash equilibrium approximation through Monte Carlo counterfactual regret minimization](https://poker.cs.ualberta.ca/publications/AAMAS12-pcs.pdf)
- Lisý, Lanctot and Bowling, [Online Monte Carlo counterfactual regret minimization for search in imperfect information games](https://core.ac.uk/download/357393562.pdf)
- Johanson et al., [Evaluating state-space abstractions in extensive-form games](https://poker.cs.ualberta.ca/publications/AAMAS13-abstraction.pdf)
- Ganzfried and Sandholm, [Potential-aware imperfect-recall abstraction with earth mover's distance](https://ojs.aaai.org/index.php/AAAI/article/view/8816)
- Inariba, [DE-ICM](https://arxiv.org/abs/2610.06028)
