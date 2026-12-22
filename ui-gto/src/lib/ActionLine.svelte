<script lang="ts">
  // The hand so far, one column per action or street. Each column leads back to its point in the
  // hand and offers the other actions. Then the player to act, and those who come after.
  import CardBadge from './CardBadge.svelte';
  import { STREETS, actionColor, num } from './poker';
  import type { HistoryAction, HistoryCard, NodeResponse, Preview, UpcomingPlayer } from './types';

  interface Props {
    node: NodeResponse | null;
    hero?: number | null; // the player's own seat, if there is one
    ahead?: boolean; // the players who come after can be chosen for: everybody before them checks, or folds to a bet
    previewPath?: string[] | null; // decision currently previewed on hover
    onGo: (path: string[]) => void;
    onPreview?: (p: Preview | null) => void;
  }
  let { node, hero = null, ahead = false, previewPath = null, onGo, onPreview }: Props = $props();

  const path = $derived(node?.path ?? []);
  const history = $derived(node?.history ?? []);

  // Each chance node renders as one street column with all its cards.
  type Column =
    | { kind: 'action'; idx: number }
    | { kind: 'street'; street: number; cards: string[]; pathIndex: number };
  const columns = $derived.by(() => {
    const cols: Column[] = [];
    history.forEach((h, idx) => {
      if (h.kind === 'action') cols.push({ kind: 'action', idx });
      else cols.push({ kind: 'street', street: h.street, cards: (h as HistoryCard).cards ?? [(h as HistoryCard).card], pathIndex: h.pathIndex });
    });
    return cols;
  });

  const dealt = $derived(history.reduce((sum, h) => sum + (h.kind === 'card' ? h.cards.length : 0), 0));
  const boardBefore = $derived(node ? node.board.slice(0, node.board.length - dealt) : []); // the solve starts here

  // A long hand does not fit: whenever it moves on, the player to act goes to the middle.
  let line = $state<HTMLElement>();
  const at = $derived(path.join());
  $effect(() => {
    void at;
    const turn = line?.querySelector<HTMLElement>('.active');
    if (line && turn) line.scrollTo({ left: turn.offsetLeft - line.offsetLeft - (line.clientWidth - turn.offsetWidth) / 2 });
  });

  const actor = $derived(node?.type === 'decision' ? node.players[node.actor ?? 0] : null);
</script>

{#snippet seat(p: { seat: number; position: string; stack: number })}
  <span class="pos">{p.position}{#if p.seat === hero}<i>you</i>{/if}</span><span class="stk num">{num(p.stack)}</span>
{/snippet}

<!-- Another decision than the one on screen: its name opens it, its actions go on from there. -->
{#snippet turn(to: string[], t: HistoryAction | UpcomingPlayer, chosen: number | null, title: string)}
  <button
    class="ch ch-btn"
    onmouseenter={() => onPreview?.({ path: to })}
    onmouseleave={() => onPreview?.(null)}
    onclick={() => onGo(to)}
    {title}>{@render seat(t)}</button>
  <div class="acts">
    {#each t.actions as a, ai}
      <button class="act" class:chosen={ai === chosen} style="--c:{actionColor(a)}" onclick={() => onGo([...to, String(ai)])}>{a.label}</button>
    {/each}
  </div>
{/snippet}

<div class="cols" bind:this={line}>
  {#if boardBefore.length}
    <button class="col street-col" onclick={() => onGo([])} title="Back to the root">
      <div class="ch"><span>{STREETS[[0, 0, 0, 1, 2, 3][boardBefore.length]]}</span></div>
      <div class="cards">{#each boardBefore as c}<CardBadge card={c} size="sm" />{/each}</div>
    </button>
  {/if}

  {#each columns as col}
    {#if col.kind === 'street'}
      <button class="col street-col" onclick={() => onGo(path.slice(0, col.pathIndex))} title="Re-deal the {STREETS[col.street].toLowerCase()}">
        <div class="ch"><span>{STREETS[col.street]}</span></div>
        <div class="cards">{#each col.cards as c}<CardBadge card={c} size="sm" />{/each}</div>
      </button>
    {:else}
      {@const h = history[col.idx]}
      {#if h.kind === 'action'}
        <div class="col" class:previewed={previewPath?.length === h.pathIndex}>
          {@render turn(path.slice(0, h.pathIndex), h, h.chosen, `View ${h.position}'s decision (range and strategy). Backspace or ← steps back one action.`)}
        </div>
      {/if}
    {/if}
  {/each}

  {#if node?.type === 'decision' && actor && node.actions}
    <div class="col active">
      <div class="ch">{@render seat(actor)}</div>
      <div class="acts">
        {#each node.actions as a, ai}
          <button class="act next" style="--c:{actionColor(a)}" onclick={() => onGo([...path, String(ai)])}>{a.label}</button>
        {/each}
      </div>
    </div>
    {#each node.upcoming ?? [] as u}
      <div class="col future" class:open={ahead} class:previewed={previewPath?.length === u.path.length}>
        {#if ahead && u.actions.length}
          {@render turn(u.path, u, null, `View ${u.position}'s decision. Everybody before checks, or folds to a bet.`)}
        {:else}
          <div class="ch">{@render seat(u)}</div>
          <div class="muted pick">{ahead ? 'wins if all fold' : 'to act'}</div>
        {/if}
      </div>
    {/each}
  {:else if node?.type === 'chance'}
    <div class="col active street-col">
      <div class="ch"><span>{node.chance?.streetName}</span></div>
      <div class="muted pick">{node.chance?.count === 3 ? "pick 3 cards" : "pick card"} ↓</div>
    </div>
  {:else if node?.type === 'terminal'}
    <div class="col active end">
      <div class="ch"><span>{node.terminal?.kind === 'fold' ? 'Hand over' : 'Showdown'}</span></div>
      <div class="muted pick">{num(node.pot)}bb pot</div>
    </div>
  {/if}
</div>

<style>
  .cols { display: flex; gap: 6px; overflow-x: auto; min-width: 0; align-items: stretch; }
  .col {
    flex-shrink: 0; width: 112px; background: var(--panel); border: 1px solid var(--border); border-radius: 6px;
    padding: 6px 7px; display: flex; flex-direction: column; gap: 4px; text-align: left;
  }
  .col.previewed { border-color: color-mix(in srgb, var(--teal) 60%, var(--border)); }
  .col.active { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }
  .ch { display: flex; justify-content: space-between; font-size: 11px; font-weight: 700; letter-spacing: 0.3px; }
  .stk { color: var(--muted); font-weight: 600; }
  .pos i { margin-left: 5px; padding: 0 5px; border-radius: 7px; font-style: normal; font-size: 10px; background: var(--teal); color: #062b28; }
  .ch-btn { border: none; background: transparent; padding: 2px 4px; margin: -2px -4px 0; border-radius: 3px; color: var(--text); text-align: left; }
  .ch-btn:hover { background: color-mix(in srgb, var(--teal) 22%, transparent); }
  .ch-btn:hover .pos { color: var(--teal); }
  .acts { display: flex; flex-direction: column; gap: 1px; }
  .act {
    border: none; background: transparent; text-align: left; padding: 2px 5px; border-radius: 3px;
    font-size: 11.5px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .act:hover:not(:disabled) { background: color-mix(in srgb, var(--c) 25%, transparent); color: var(--text); }
  .act.chosen { background: color-mix(in srgb, var(--c) 32%, #2a2a31); color: #fff; font-weight: 700; }
  .act.next { color: var(--text); }
  .act.next::before { content: ''; display: inline-block; width: 6px; height: 6px; border-radius: 50%; background: var(--c); margin-right: 6px; vertical-align: 1px; }
  .street-col { width: auto; min-width: 76px; }
  .col.future { opacity: 0.45; }
  .col.open { opacity: 1; background: none; border-style: dashed; }
  /* Pointing at a later player: what the players before will do. */
  .col:is(.active, .open):has(~ .open button:is(:hover, :focus-visible)) .act:first-child { background: color-mix(in srgb, var(--c) 32%, transparent); color: var(--text); }
  .cards { display: flex; gap: 2px; }
  .pick { font-size: 11px; }
</style>
