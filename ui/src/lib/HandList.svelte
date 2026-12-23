<script lang="ts">
  // The hands that were played, session by session, and how they were played as far as that is known.
  import { tick } from 'svelte';
  import CardBadge from './CardBadge.svelte';
  import { GRADES } from './advice';
  import { WORST, total, type Total } from './history';
  import { num, splitCards } from './poker';
  import type { HandRow, Review, Session } from './roker/wire';

  export type Shown = 'played' | 'all' | 'mistakes';
  interface Props {
    sessions: Session[];
    reviews: Map<string, Review[]>; // by hand
    current: string; // number of the hand that is open
    pace: number; // seconds that it takes to judge a hand, roughly
    shown: Shown;
    onPick: (file: string, id: string) => void;
    onJudge: (file: string, ids: string[]) => void;
  }
  let { sessions, reviews, current, pace, shown = $bindable(), onPick, onJudge }: Props = $props();

  const howOf = (h: HandRow): Total => total(reviews.get(h.id) ?? [], h.decisions);
  /** Worth looking at: more was decided than to fold before the flop. */
  const isPlayed = (h: HandRow) => h.played || h.decisions > 1;
  const isMistake = (t: Total) => !!t.worst && WORST.indexOf(t.worst) > 1;

  // Those that are open. The latest one is, unless somebody closes it.
  let open = $state<Record<string, boolean>>({});
  const isOpen = (s: Session, i: number) => open[s.file] ?? (i === 0 || s.hands.some((h) => h.id === current));

  // With mistakes, the most expensive ones come first, whenever they were made.
  const mistakes = $derived(
    shown !== 'mistakes' ? [] : sessions
      .flatMap((s) => s.hands.map((h) => ({ file: s.file, h, how: howOf(h) })))
      .filter((x) => isMistake(x.how))
      .sort((a, b) => b.how.lost - a.how.lost),
  );

  const day = (t: number) => new Date(t * 1000).toLocaleDateString(undefined, { day: 'numeric', month: 'short' });
  const clock = (t: number) => new Date(t * 1000).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  const minutes = (hands: number) => {
    const m = Math.ceil((hands * pace) / 60);
    return m < 90 ? `${m} min` : `${num(m / 60, 1)} hours`;
  };
  const signed = (x: number) => `${x > 0 ? '+' : x < 0 ? '−' : ''}${num(Math.abs(x), Math.abs(x) < 10 ? 1 : 0)}`;
  const place = (n: number) => `${n}${n % 100 > 10 && n % 100 < 14 ? 'th' : (['th', 'st', 'nd', 'rd'][n % 10] ?? 'th')}`;

  // The hand that is open can come from the address, or from the arrow keys.
  let scroll = $state<HTMLElement>();
  $effect(() => {
    void current;
    void shown;
    tick().then(() => scroll?.querySelector('.hand.on')?.scrollIntoView({ block: 'nearest' }));
  });

  /** The arrow keys go through the hands on screen. */
  export function neighbour(step: 1 | -1): { file: string; id: string } | null {
    const all = shown === 'mistakes'
      ? mistakes.map((x) => ({ file: x.file, id: x.h.id }))
      : sessions.flatMap((s, i) => (isOpen(s, i) ? rows(s).map((h) => ({ file: s.file, id: h.id })) : []));
    return all[all.findIndex((x) => x.id === current) + step] ?? null;
  }
  const rows = (s: Session): HandRow[] => (shown === 'all' ? s.hands : s.hands.filter(isPlayed));
</script>

{#snippet row(file: string, h: HandRow, how: Total, when: string)}
  <button class="hand" class:on={h.id === current} onclick={() => onPick(file, h.id)}>
    <span class="cards">{#if h.cards}{#each splitCards(h.cards) as c}<CardBadge card={c} size="sm" />{/each}{/if}</span>
    <span class="where"><b>{h.position ?? '–'}</b> <span class="faint">of {h.players}</span></span>
    <span class="faint num">{num(h.stack, 0)} bb</span>
    <span class="net num" class:up={h.net > 0.05} class:down={h.net < -0.05}>{signed(h.net)}</span>
    <span class="how">
      {#if how.state === 'working'}<i class="busy" title="Being judged"></i>
      {:else if how.state === 'waiting'}<i class="wait" title="Waiting to be judged"></i>
      {:else if how.worst}
        <span class="grade num" style="--c:{GRADES[how.worst].color}" title="{GRADES[how.worst].name}{how.state === 'failed' ? ', and not all of it is judged' : ''}">
          {how.lost >= 0.05 ? `−${num(how.lost, 1)}` : '✓'}
        </span>
      {:else if how.state === 'failed'}<span class="faint" title={how.problem || 'Not judged'}>!</span>{/if}
    </span>
    <span class="faint when">{when}</span>
  </button>
{/snippet}

<div class="list">
  <div class="pills" role="group" aria-label="Which hands">
    {#each [['played', 'Played'], ['all', 'All'], ['mistakes', 'Mistakes']] as const as [id, name]}
      <button class:on={shown === id} aria-pressed={shown === id} onclick={() => (shown = id)}>{name}</button>
    {/each}
  </div>

  <div class="scroll" bind:this={scroll}>
    {#if shown === 'mistakes'}
      {#each mistakes as { file, h, how } (h.id)}{@render row(file, h, how, day(h.time))}
      {:else}<p class="muted empty">No mistakes so far. Hands show up here once they are judged, the most expensive ones first.</p>{/each}
    {:else}
      {#each sessions as s, i (s.file)}
        {@const all = rows(s)}
        {@const hows = all.map(howOf)}
        {@const left = all.filter((h, k) => h.decisions > 0 && isPlayed(h) && (hows[k].state === 'none' || (hows[k].state === 'failed' && !hows[k].problem)))}
        {@const lost = hows.reduce((sum, t) => sum + t.lost, 0)}
        {@const time = s.hands[0]?.time ?? 0}
        <section>
          <button class="session" aria-expanded={isOpen(s, i)} onclick={() => (open[s.file] = !isOpen(s, i))}>
            <span class="title"><span class="arrow" class:open={isOpen(s, i)}>▸</span><b title={s.name}>{s.name}</b><span class="faint">{day(time)}, {clock(time)}</span></span>
            <span class="muted sub">
              {s.place ? `${place(s.place)}${s.entrants ? ` of ${s.entrants}` : ''} · ` : ''}{#if s.prize}<span class="prize">{s.prize}</span>{' · '}{/if}{all.length}
              {shown === 'all' ? 'hands' : 'played'}{lost >= 0.05 ? ` · −${num(lost, 1)} bb by mistakes` : ''}
            </span>
          </button>
          {#if isOpen(s, i)}
            {#if left.length}
              <button class="judge" onclick={() => onJudge(s.file, left.map((h) => h.id))}>Judge {left.length === 1 ? 'the hand' : `the ${left.length} hands`} you played <span class="muted">· about {minutes(left.length)}</span></button>
            {/if}
            {#each all as h, k (h.id)}{@render row(s.file, h, hows[k], clock(h.time))}{:else}<p class="muted empty">You folded every hand.</p>{/each}
            {#if s.problems.length}<p class="muted empty" title={s.problems.join('\n')}>{s.problems.length} {s.problems.length === 1 ? 'hand' : 'hands'} could not be read.</p>{/if}
          {/if}
        </section>
      {/each}
    {/if}
  </div>
</div>

<style>
  .list { min-height: 0; flex: 1; display: flex; flex-direction: column; gap: 8px; container-type: inline-size; }
  .pills { display: flex; gap: 4px; }
  .pills button { font-size: 12px; padding: 3px 12px; border-radius: 12px; }
  .pills button.on { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }
  .scroll { flex: 1; min-height: 0; overflow-y: auto; scrollbar-gutter: stable; display: flex; flex-direction: column; }
  section { display: flex; flex-direction: column; border-top: 1px solid var(--border-soft); padding: 2px 0; }
  .session { display: flex; flex-direction: column; gap: 1px; padding: 6px 4px; background: none; border: none; text-align: left; border-radius: 4px; }
  .title { display: flex; align-items: baseline; gap: 5px; }
  .title b { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .title .faint { font-size: 11px; white-space: nowrap; }
  .arrow { width: 9px; color: var(--muted); transition: transform 0.12s; }
  .arrow.open { transform: rotate(90deg); }
  .sub { font-size: 11.5px; padding-left: 14px; }
  .prize { color: #d8c08a; }
  .judge { align-self: flex-start; margin: 2px 0 5px 14px; font-size: 11.5px; padding: 3px 10px; }
  .hand {
    display: grid; grid-template-columns: 46px minmax(0, 1fr) 42px 40px 44px 38px; align-items: center; gap: 5px; padding: 3px 5px;
    background: none; border: 1px solid transparent; border-radius: 4px; font-size: 12px; text-align: left; min-height: 27px;
  }
  .hand.on { border-color: var(--teal); background: var(--panel-3); }
  .cards { display: flex; gap: 2px; }
  .where { white-space: nowrap; overflow: hidden; }
  .num, .when { text-align: right; }
  .when { font-size: 10.5px; }
  .up { color: #7ccf9a; }
  .down { color: #d99a9a; }
  .how { display: flex; justify-content: flex-end; }
  .grade { min-width: 30px; padding: 1px 5px; border-radius: 8px; font-size: 11px; font-weight: 700; text-align: center; color: var(--c); background: color-mix(in srgb, var(--c) 18%, transparent); }
  .busy, .wait { width: 9px; height: 9px; margin-right: 10px; border-radius: 50%; border: 2px solid var(--faint); }
  .busy { border-color: var(--teal); border-right-color: transparent; animation: turn 0.9s linear infinite; }
  @keyframes turn { to { transform: rotate(360deg); } }
  .empty { margin: 6px 14px 10px; font-size: 12px; line-height: 1.4; }
  @container (max-width: 300px) {
    .hand { grid-template-columns: 46px minmax(0, 1fr) 42px 40px 44px; }
    .hand .when { display: none; }
  }
</style>
