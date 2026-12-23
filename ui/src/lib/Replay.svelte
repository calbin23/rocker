<script module lang="ts">
  let inChips = $state(false); // amounts in chips instead of big blinds: for all hands
</script>

<script lang="ts">
  // A hand that was played, step by step: the table, buttons to move through it, and what everybody did.
  import CardBadge from './CardBadge.svelte';
  import Felt from './Felt.svelte';
  import { GRADES } from './advice';
  import { did, positionOf, type Judgement, type Moment } from './history';
  import { STREETS, num, splitCards } from './poker';
  import type { PlayedHand } from './roker/wire';
  import type { TableTop } from './types';

  interface Props {
    hand: PlayedHand;
    moments: Moment[];
    at: number; // the moment on screen
    grades: Map<number, Judgement | null>; // the decisions of the hero, by place in the list of actions
  }
  let { hand, moments, at = $bindable(), grades }: Props = $props();

  const bb = $derived(hand.blinds[1]);
  const amount = (x: number) => (inChips ? x.toLocaleString('en-US').replaceAll(',', '\u00a0') : num(x / bb, x / bb < 100 ? 2 : 1));
  const unit = $derived(inChips ? '' : ' bb');

  const now = $derived(moments[Math.min(at, moments.length - 1)]);
  const seats = $derived(hand.order?.seats ?? hand.players.map((_, p) => p));
  const table = $derived.by((): TableTop => {
    const turn = now.next === null ? null : hand.actions[now.next].player;
    const players = seats.flatMap((p, seat) => {
      if (p === null) return [];
      const x = hand.players[p];
      return [{
        seat, position: positionOf(hand, p), name: x.name, stack: now.stacks[p], committed: now.bets[p], folded: now.folded[p],
        allin: !now.folded[p] && now.stacks[p] <= 0, isActor: p === turn,
        cards: p !== hand.hero && open && x.shown && x.cards ? splitCards(x.cards) : null,
        won: now.over && x.won > 0 ? `+${amount(x.won)}` : undefined,
      }];
    });
    const button = seats.findIndex((p) => p !== null && hand.players[p].seat === hand.button), n = seats.length;
    // Nobody sits there when the last player on the button is out.
    return { players, pot: now.pot, board: now.board, dealer: button >= 0 ? button : n - 2.9, places: n };
  });
  /** Hands are open once nobody can bet any more, also while the rest of the cards come. */
  const open = $derived(!moments.slice(at).some((m) => m.next !== null));
  const mine = $derived(hand.hero === null ? null : hand.players[hand.hero]);

  // ---- Moving through the hand ----
  let playing = $state(false);
  $effect(() => {
    if (!playing) return;
    const timer = setInterval(() => (at < moments.length - 1 ? ++at : (playing = false)), 1000);
    return () => clearInterval(timer);
  });
  export function go(to: number) {
    playing = false;
    at = Math.max(0, Math.min(moments.length - 1, to));
  }
  export function toggle() {
    if (!playing && at >= moments.length - 1) at = 0;
    playing = !playing;
  }

  // ---- Everything that happened, one line per street ----
  const streets = $derived(
    [0, 1, 2, 3].map((street) => ({
      street,
      cards: splitCards(hand.board).slice(street < 2 ? 0 : street + 1, street && street + 2),
      steps: moments.flatMap((m, i) => (m.next !== null && m.street === street ? [{ at: i, action: hand.actions[m.next], next: m.next }] : [])),
    })).filter((s) => s.street === 0 || s.cards.length),
  );
  const shown = $derived(hand.players.filter((p) => p.shown || p.won > 0));
</script>

<div class="replay">
  <div class="felt">
    <Felt node={table} anchor={Math.max(0, seats.indexOf(hand.hero))} cards={mine?.cards ? splitCards(mine.cards) : null} {amount} {unit} />
  </div>

  <div class="controls">
    <button onclick={() => go(0)} disabled={at === 0} title="To the start (Home)" aria-label="To the start">⏮</button>
    <button onclick={() => go(at - 1)} disabled={at === 0} title="One step back (←)" aria-label="One step back">◀</button>
    <button class="primary" onclick={toggle} title="Space">{playing ? 'Pause' : 'Play'}</button>
    <button onclick={() => go(at + 1)} disabled={at >= moments.length - 1} title="One step on (→)" aria-label="One step on">▶</button>
    <button onclick={() => go(moments.length - 1)} disabled={at >= moments.length - 1} title="To the end (End)" aria-label="To the end">⏭</button>
    <input type="range" min="0" max={moments.length - 1} value={at} oninput={(e) => go(Number(e.currentTarget.value))} aria-label="Moment of the hand" />
    <button class="unit" onclick={() => (inChips = !inChips)} title="Show amounts in {inChips ? 'big blinds' : 'chips'}">{inChips ? 'chips' : 'bb'}</button>
  </div>

  <ol class="log">
    {#each streets as s}
      <li>
        <span class="street"><b>{STREETS[s.street]}</b>{#each s.cards as c}<CardBadge card={c} size="sm" />{/each}</span>
        <span class="steps">
          {#each s.steps as { at: i, action, next }}
            {@const you = action.player === hand.hero}
            {@const grade = grades.get(next)?.grade}
            <button
              class:on={i === at}
              class:you
              class:fold={action.act === 'fold' && !you}
              style={grade ? `--c:${GRADES[grade].color}` : ''}
              title={grade ? GRADES[grade].name : hand.players[action.player].name}
              onclick={() => go(i)}
            >{#if grade}<i></i>{/if}{you ? 'You' : positionOf(hand, action.player)} {did(action, amount, you)}</button>
          {:else}<span class="faint">no more bets</span>{/each}
        </span>
      </li>
    {/each}
    <li>
      <span class="street"><b>End</b></span>
      <span class="steps">
        {#each shown as p}
          <button class:on={now.over} onclick={() => go(moments.length - 1)} title={p.name}>
            {hand.players.indexOf(p) === hand.hero ? 'You' : positionOf(hand, hand.players.indexOf(p))}
            {#if p.shown && p.cards}{#each splitCards(p.cards) as c}<CardBadge card={c} size="sm" />{/each}{/if}
            {#if p.won > 0}<span class="gets num">+{amount(p.won)}</span>{/if}
          </button>
        {/each}
      </span>
    </li>
  </ol>
</div>

<style>
  .replay { min-height: 0; flex: 1; display: flex; flex-direction: column; gap: 10px; }
  .felt { flex: 1 1 300px; min-height: 270px; max-height: 460px; display: grid; padding: 8px 0 14px; }
  .controls { display: flex; align-items: center; gap: 5px; }
  .controls button { padding: 4px 10px; min-width: 34px; font-size: 12px; }
  .controls .primary { min-width: 64px; }
  .controls input { flex: 1; min-width: 60px; padding: 0; accent-color: var(--teal); }
  .controls .unit { min-width: 50px; }
  .log { list-style: none; margin: 0; padding: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 5px; font-size: 12px; flex: 0 1 auto; min-height: 96px; }
  .log li { display: grid; grid-template-columns: 74px minmax(0, 1fr); gap: 6px; align-items: start; }
  .street { display: flex; flex-wrap: wrap; gap: 2px; align-items: center; padding-top: 3px; color: var(--muted); }
  .street b { width: 100%; }
  .steps { display: flex; flex-wrap: wrap; gap: 3px; }
  .steps button { display: inline-flex; align-items: center; gap: 4px; padding: 2px 8px; font-size: 12px; border-radius: 11px; }
  .steps button.fold { color: var(--faint); }
  .steps button.you { font-weight: 700; background: color-mix(in srgb, var(--c, var(--teal)) 20%, var(--panel-3)); }
  .steps button.on { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }
  .steps i { width: 8px; height: 8px; border-radius: 50%; background: var(--c); }
  .gets { color: var(--teal); font-weight: 700; }
</style>
