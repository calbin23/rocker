<!-- Small calculators. -->
<script lang="ts">
  import { href, router } from '../lib/route.svelte';
  import Equity from '../components/Equity.svelte';
  import Prizes from '../components/Prizes.svelte';

  const tool = $derived(router.route.path[1] === 'icm' ? 'icm' : 'equity');
  const tools = [
    { id: 'equity', name: 'Equity of ranges' },
    { id: 'icm', name: 'Prizes (ICM)' },
  ];
</script>

<svelte:head><title>{tools.find((t) => t.id === tool)?.name} – Roker</title></svelte:head>

<div class="page">
  <nav aria-label="Tools">
    {#each tools as t (t.id)}
      <a href={href(['tools', t.id])} aria-current={t.id === tool ? 'page' : undefined}>{t.name}</a>
    {/each}
  </nav>
  {#if tool === 'icm'}<Prizes />{:else}<Equity />{/if}
</div>

<style>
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
    border-color: var(--strong);
    color: var(--text);
    font-weight: 600;
  }
</style>
