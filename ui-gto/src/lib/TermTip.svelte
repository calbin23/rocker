<script lang="ts">
  // The popover of the term under the mouse. There is one for the whole page, above everything,
  // so that no scrolling panel cuts it off.
  import TermText from './TermText.svelte';
  import { TERMS } from './glossary';
  import { closeTip, help, keepTip, leaveTip, openGlossary } from './help.svelte';

  const WIDTH = 320, GAP = 12, EDGE = 8;
  let height = $state(0);
  let innerWidth = $state(0);
  let innerHeight = $state(0);

  // On the side asked for, else on the other one. Above the term in a window too narrow for both,
  // and below it if there is no room above.
  const place = $derived.by(() => {
    const t = help.tip;
    if (!t) return '';
    const x = { left: t.left - GAP - WIDTH, right: t.right + GAP };
    const fits = { left: x.left >= EDGE, right: x.right + WIDTH <= innerWidth - EDGE };
    const side = t.side === 'above' || fits[t.side] ? t.side : fits.left ? 'left' : fits.right ? 'right' : 'above';
    const inside = (v: number, size: number, max: number) => Math.max(EDGE, Math.min(v, max - size - EDGE));
    if (side !== 'above') return `left:${x[side]}px;top:${inside(t.top - 12, height, innerHeight)}px`;
    const above = t.top - 6 - height;
    return `left:${inside(t.x, WIDTH, innerWidth)}px;top:${above >= EDGE ? above : inside(t.bottom + 6, height, innerHeight)}px`;
  });
</script>

<svelte:window bind:innerWidth bind:innerHeight onscrollcapture={closeTip} onresize={closeTip} />

{#if help.tip}
  {@const { id, seat } = help.tip}
  <div class="tip" role="definition" style="width:{WIDTH}px;{place}" bind:offsetHeight={height} onmouseenter={keepTip} onmouseleave={leaveTip}>
    <div class="head"><b>{TERMS[id].name}</b>{#if TERMS[id].full}<span class="muted">{TERMS[id].full}</span>{/if}</div>
    <TermText {id} here={{ ...help.here, seat }} />
    <button onclick={() => openGlossary(id)}>Learn more in the glossary</button>
  </div>
{/if}

<style>
  .tip {
    position: fixed; z-index: 40; max-width: calc(100vw - 16px); padding: 10px 12px; border-radius: 8px; font-size: 12.5px; line-height: 1.45;
    background: var(--panel-3); border: 1px solid #45454f; box-shadow: 0 12px 34px rgba(0, 0, 0, 0.55);
  }
  .head { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 8px; margin-bottom: 4px; font-size: 13.5px; }
  .head .muted { font-size: 12px; }
  button { margin-top: 8px; padding: 0; border: none; background: none; color: var(--accent); font-size: 12px; }
  button:hover:not(:disabled) { background: none; text-decoration: underline; }
</style>
