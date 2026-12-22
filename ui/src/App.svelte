<script lang="ts">
  import { onMount } from 'svelte';
  import { api, reason } from './lib/api';
  import { setTerms } from './lib/cards';
  import { capital } from './lib/format';
  import { href, router } from './lib/route.svelte';
  import { watch } from './lib/status.svelte';
  import { theme } from './lib/theme.svelte';
  import JobPill from './components/JobPill.svelte';
  import Library from './pages/Library.svelte';
  import NewSolve from './pages/NewSolve.svelte';
  import Study from './pages/Study.svelte';
  import Tools from './pages/Tools.svelte';

  let ready = $state(false);
  let problem = $state('');

  const page = $derived(router.route.path[0] ?? 'solves');
  const pages = [
    { id: 'solves', name: 'Solves', to: href([]) },
    { id: 'new', name: 'New solve', to: href(['new']) },
    { id: 'tools', name: 'Tools', to: href(['tools', 'equity']) },
  ];

  async function begin() {
    problem = '';
    try {
      setTerms(await api.terms());
      ready = true;
    } catch (e) {
      problem = reason(e);
    }
  }

  onMount(() => {
    void begin();
    return watch.start();
  });

  // Whatever could not be loaded is tried again as soon as the solver answers.
  $effect(() => {
    if (!ready && !watch.problem && watch.status) void begin();
  });

  const other = $derived(theme.name === 'dark' ? 'light' : 'dark');
</script>

<header>
  <a class="name" href={href([])}>roker</a>
  <nav aria-label="Pages">
    {#each pages as p (p.id)}
      <a
        href={p.to}
        aria-current={page === p.id || (p.id === 'solves' && page === 'study') ? 'page' : undefined}
      >
        {p.name}
      </a>
    {/each}
  </nav>
  <div class="right">
    <JobPill />
    <button class="button small" onclick={() => theme.choose(other)}>{capital(other)} theme</button>
  </div>
</header>

{#if watch.problem && ready}
  <p class="offline" role="alert">{watch.problem}</p>
{/if}

{#if ready}
  <main>
    {#if page === 'study'}
      <Study />
    {:else if page === 'new'}
      <NewSolve />
    {:else if page === 'tools'}
      <Tools />
    {:else}
      <Library />
    {/if}
  </main>
{:else if problem}
  <main class="start">
    <h1>No connection</h1>
    <p class="muted">{problem}</p>
    <button class="button" onclick={begin}>Try again</button>
  </main>
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 20px;
    height: 48px;
    padding: 0 16px;
    border-bottom: 1px solid var(--line);
    background: var(--panel);
  }

  .name {
    font-size: 17px;
    font-weight: 750;
    letter-spacing: -0.03em;
    text-decoration: none;
  }

  nav {
    display: flex;
    align-self: stretch;
    gap: 2px;
  }

  nav a {
    display: flex;
    align-items: center;
    padding: 0 11px;
    border-bottom: 2px solid transparent;
    color: var(--muted);
    text-decoration: none;
    white-space: nowrap;
  }

  nav a:hover {
    color: var(--text);
  }

  nav a[aria-current] {
    border-color: var(--strong);
    color: var(--text);
    font-weight: 600;
  }

  .right {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-left: auto;
    min-width: 0;
  }

  main {
    padding: 14px 16px 28px;
  }

  .start {
    display: grid;
    justify-items: start;
    gap: 12px;
    max-width: 40em;
    margin: 12vh auto 0;
  }

  .offline {
    padding: 7px 16px;
    border-bottom: 1px solid var(--line);
    background: var(--raised);
    color: var(--bad);
  }

  @media (max-width: 640px) {
    header {
      gap: 8px;
      padding: 0 10px;
    }

    nav a {
      padding: 0 7px;
    }

    .right > :global(.button) {
      display: none;
    }

    main {
      padding: 10px 10px 24px;
    }
  }
</style>
