<!-- Small calculators. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { loadTerms } from '../api';
  import { help } from '../help.svelte';
  import { solver } from '../solver.svelte';
  import Equity from './Equity.svelte';
  import Prizes from './Prizes.svelte';

  interface Props {
    active: boolean; // on screen
    tool: 'equity' | 'icm';
  }
  let { active, tool }: Props = $props();

  const tools = [
    { id: 'equity', name: 'Equity of ranges', to: '#/tools' },
    { id: 'icm', name: 'Prizes (ICM)', to: '#/tools/icm' },
  ];

  let ready = $state(false);
  let problem = $state('');
  async function load() {
    try {
      await loadTerms();
      ready = true;
      problem = '';
    } catch (e) {
      problem = (e as Error).message;
    }
  }
  $effect(() => {
    if (active) untrack(() => !ready && load());
  });
  $effect(() => {
    if (active) help.here = { node: null, status: solver.status };
  });
  export function onKey(): void {}
</script>

<main class="plain">
  <div class="page">
    <nav aria-label="Tools">
      {#each tools as t (t.id)}
        <a href={t.to} aria-current={t.id === tool ? 'page' : undefined}>{t.name}</a>
      {/each}
    </nav>
    {#if problem}
      <p class="problem">{problem} <button type="button" class="link" onclick={load}>Try again</button></p>
    {:else if ready}
      <!-- Both stay, so that what was typed is still there. -->
      <div hidden={tool !== 'equity'}><Equity /></div>
      <div hidden={tool !== 'icm'}><Prizes /></div>
    {/if}
  </div>
</main>

<style>
  main {
    flex: 1;
    min-height: 0;
    padding: 16px;
    overflow-y: auto;
  }

  .page {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
    max-width: 900px;
    margin: 0 auto;
  }

  nav {
    display: flex;
    gap: 16px;
  }

  nav a {
    padding-bottom: 4px;
    border-bottom: 2px solid transparent;
    color: var(--muted);
    text-decoration: none;
  }

  nav a[aria-current] {
    border-color: var(--teal);
    color: var(--text);
    font-weight: 600;
  }
</style>
