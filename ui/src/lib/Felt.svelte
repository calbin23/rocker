<script lang="ts">
  // The table from above: stacks, bets, pot and board. With `cards`, the seat at the bottom is the
  // player's own: it shows those cards, and everybody else still in the hand gets two card backs.
  import CardBadge from './CardBadge.svelte';
  import { num } from './poker';
  import type { TableTop } from './types';

  interface Props {
    node: TableTop;
    anchor?: number; // seat at the bottom (default: the player to act, else the first one still in)
    cards?: string[] | null; // 0 to 2 hole cards of that seat
    amount?: (x: number) => string; // writes a stack or a bet
    unit?: string;
  }
  let { node, anchor, cards = null, amount = num, unit = ' bb' }: Props = $props();

  const n = $derived(node.places ?? node.players.length);
  const bottom = $derived(anchor ?? node.actor ?? node.players.find((p) => !p.folded)?.seat ?? 0);
  function at(seat: number, rx: number, ry: number) {
    const th = Math.PI / 2 + ((seat - bottom) * 2 * Math.PI) / n;
    return `left:${50 + rx * Math.cos(th)}%;top:${50 + ry * Math.sin(th)}%`;
  }
  const streetPot = $derived(node.players.reduce((s, p) => s + p.committed, 0));
</script>

<div class="felt-wrap">
  <div class="felt">
    <div class="center">
      <div class="pot"><b class="num">{amount(node.pot)}{unit}</b></div>
      {#if streetPot > 0 && streetPot < node.pot}<div class="muted small num">{amount(node.pot - streetPot)} + {amount(streetPot)} in bets</div>{/if}
      {#if node.board.length}<div class="board">{#each node.board as c}<CardBadge card={c} size={cards ? 'md' : 'sm'} />{/each}</div>{/if}
    </div>
  </div>
  {#each node.players as p}
    <div class="seat" class:actor={p.isActor} class:folded={p.folded} style={at(p.seat, 43, 40)}>
      <span class="spos">{p.position}</span>
      <span class="sstk num">{p.allin ? 'all-in' : amount(p.stack)}</span>
      {#if p.name}<span class="name" title={p.name}>{p.name}</span>{/if}
      {#if p.won}<span class="won num">{p.won}</span>{/if}
      {#if cards && p.seat === bottom}
        <span class="hole">
          {#each [0, 1] as i}{#if cards[i]}<CardBadge card={cards[i]} size="lg" />{:else}<span class="unknown">?</span>{/if}{/each}
        </span>
      {:else if p.cards}
        <span class="hole open">{#each p.cards as c}<CardBadge card={c} size="sm" />{/each}</span>
      {:else if cards && !p.folded}
        <span class="hole back"><i></i><i></i></span>
      {/if}
    </div>
    {#if p.committed > 0}
      <div class="bet num" style={at(p.seat, 26, 22)}><span class="chip"></span>{amount(p.committed)}</div>
    {/if}
  {/each}
  <div class="dealer" style={at(node.dealer + 0.42, 34, 31)}>D</div>
</div>

<style>
  .felt-wrap { position: relative; min-height: 200px; }
  .felt {
    position: absolute; inset: 14% 12%; border-radius: 50% / 50%;
    background: radial-gradient(ellipse at center, #2a2a31 0%, #202026 70%); border: 2px solid #34343c;
    box-shadow: inset 0 0 30px rgba(0, 0, 0, 0.5); display: flex; align-items: center; justify-content: center;
  }
  .center { text-align: center; display: flex; flex-direction: column; align-items: center; gap: 4px; }
  .pot { font-size: 15px; }
  .small { font-size: 10px; }
  .board { display: flex; gap: 2px; }
  .seat {
    position: absolute; transform: translate(-50%, -50%); width: 54px; height: 54px; border-radius: 50%;
    background: #18181d; border: 2px solid #3a3a44; display: flex; flex-direction: column; align-items: center; justify-content: center;
    font-size: 11px; z-index: 2;
  }
  .seat.actor { border-color: var(--teal); box-shadow: 0 0 0 3px rgba(46, 196, 182, 0.25); }
  .seat.folded { opacity: 0.35; }
  .spos { font-weight: 700; }
  .sstk { color: var(--muted); font-size: 10.5px; }
  .bet { position: absolute; transform: translate(-50%, -50%); font-size: 11px; display: flex; align-items: center; gap: 4px; z-index: 1; }
  .chip { width: 9px; height: 9px; border-radius: 50%; background: #3d7dd8; box-shadow: 0 0 0 2px #1a3d70; }
  .dealer {
    position: absolute; transform: translate(-50%, -50%); width: 18px; height: 18px; border-radius: 50%; background: #e8e8ee;
    color: #111; font-size: 10px; font-weight: 800; display: flex; align-items: center; justify-content: center; z-index: 1;
  }

  .name {
    position: absolute; top: calc(100% + 2px); left: 50%; transform: translateX(-50%); max-width: 104px; overflow: hidden; text-overflow: ellipsis;
    white-space: nowrap; font-size: 10.5px; color: var(--muted);
  }
  .won { position: absolute; bottom: calc(100% + 2px); left: 50%; transform: translateX(-50%); white-space: nowrap; font-weight: 700; color: var(--teal); }

  .hole { position: absolute; left: calc(100% + 5px); top: 50%; transform: translateY(-50%); display: flex; gap: 3px; }
  .unknown {
    width: 38px; height: 46px; border: 1px dashed #5a5a66; border-radius: 5px; color: var(--muted); font-size: 16px;
    display: flex; align-items: center; justify-content: center;
  }
  .hole.back { left: auto; right: -13px; top: 7px; transform: none; gap: 0; }
  .hole.open { left: auto; right: -22px; top: 4px; transform: none; gap: 1px; }
  .back i {
    width: 13px; height: 18px; margin-left: -5px; border-radius: 2px; border: 1px solid #8fa3c8;
    background: repeating-linear-gradient(45deg, #34558f 0 2px, #26406e 2px 4px);
  }
</style>
