<script lang="ts">
  import ActionLine from './ActionLine.svelte';
  import Term from './Term.svelte';
  import { fmtIters, fmtStacks, num } from './poker';
  import type { NodeResponse, Preview, StatusResponse, StoredConfig } from './types';

  interface Props {
    node: NodeResponse | null;
    config: StoredConfig | null; // config of the running/finished solve
    status?: StatusResponse | null; // for the "loaded from disk" badge
    previewPath?: string[] | null; // decision currently previewed on hover
    onGo: (path: string[]) => void;
    onPreview?: (p: Preview | null) => void;
    onChange: () => void;
    back?: { text: string; title: string; go: () => void } | null; // to the solve that this spot was taken from
  }
  let { node, config, status = null, previewPath = null, onGo, onPreview, onChange, back = null }: Props = $props();

  // Saved-solve badge: loaded/continued from disk, or saved after solving.
  const badge = $derived.by(() => {
    if (!status || status.state === 'idle') return null;
    const saved = status.savedIterations ?? 0;
    if (status.source === 'cache' || status.source === 'library')
      return { text: `From disk · ${fmtIters(status.iteration)} it`, strong: true, title: status.label ?? '' };
    if (status.source === 'resumed')
      return { text: `Resumed · ${fmtIters(saved)} saved`, strong: true, title: 'Continuing a saved solve of this spot' };
    if (saved > 0) return { text: `Saved · ${fmtIters(saved)} it`, strong: false, title: 'Stored by roker' };
    return null;
  });
  const stackText = $derived(config ? fmtStacks(config.stacks) : '');
  const isPreflop = $derived(!config?.board);
  const limpText = $derived(config?.allowLimp === 'sb' ? 'SB can limp' : config?.allowLimp ? 'Limps allowed' : 'No limps');
  // Solves made smaller.
  const flopText = $derived(!config?.maxFlopPlayers ? '' : config.maxFlopPlayers === 2 ? 'Heads-up flops' : `Flops ${config.maxFlopPlayers}-way at most`);
</script>

<header class="bar">
  <div class="spot">
    <div class="spot-title">{config ? `${config.players} Players${config.preflopOnly ? ', preflop only' : ''}` : 'No solve'}</div>
    {#if badge}<div class="badge" class:strong={badge.strong} title={badge.title}>{badge.text}</div>{/if}
    {#if config}
      <ul>
        <li>{stackText} {isPreflop ? `${num(config.sb)}/${num(config.bb)}` : `pot ${num(config.pot)}bb`}</li>
        <li>
          {#if isPreflop}<Term id="limp">{limpText}</Term>{:else}{['', '', '', 'Flop', 'Turn', 'River'][config.board.length / 2]} spot{/if}{#if !config.extras?.some((x) => /^(Rake|ICM)/.test(x))} · <Term id="rake">No rake</Term>{/if}
        </li>
        <li>
          {#if config.ante}
            <Term id="ante">Ante</Term> {num(config.ante, 3)} × {config.players} = {num(config.ante * config.players, 3)}
          {:else if !config.extras?.some((x) => x.startsWith('BB ante'))}<Term id="ante">No ante</Term>{/if}
        </li>
        {#each config.extras ?? [] as x}<li>{x}</li>{/each}
        {#if flopText}<li><Term id="flopPlayers">{flopText}</Term></li>{/if}
      </ul>
    {/if}
    <div class="btns">
      <button onclick={onChange}>⚙ Change</button>
      {#if back}<button onclick={back.go} title={back.title}>← {back.text}</button>{/if}
    </div>
  </div>

  <ActionLine {node} ahead {previewPath} {onGo} {onPreview} />
</header>

<style>
  .bar { display: flex; gap: 8px; padding: 8px; background: var(--bg); border-bottom: 1px solid var(--border); min-height: 104px; }
  .spot {
    flex-shrink: 0; width: 172px; background: var(--panel); border: 1px solid var(--border); border-radius: 6px;
    padding: 7px 9px; display: flex; flex-direction: column; gap: 3px; font-size: 11px;
  }
  .spot-title { font-weight: 700; font-size: 12px; }
  .badge {
    align-self: flex-start; font-size: 10px; font-weight: 600; padding: 0 6px; border-radius: 8px;
    border: 1px solid color-mix(in srgb, var(--teal) 45%, transparent); color: var(--muted); white-space: nowrap;
  }
  .badge.strong { color: var(--teal); background: color-mix(in srgb, var(--teal) 12%, transparent); }
  ul { margin: 0; padding-left: 12px; color: var(--muted); line-height: 1.45; }
  .btns { margin-top: auto; display: flex; flex-wrap: wrap; gap: 5px; }
  .btns button { font-size: 11px; padding: 3px 8px; white-space: nowrap; }

</style>
