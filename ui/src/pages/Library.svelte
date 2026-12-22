<!-- All solves in the folder, and the ones that are being worked on. -->
<script lang="ts">
  import { api, reason } from '../lib/api';
  import { bytes, capital, count, exploitable, stepName, when } from '../lib/format';
  import { phaseName } from '../lib/jobs';
  import { go, href, router } from '../lib/route.svelte';
  import { watch } from '../lib/status.svelte';
  import type { Details, Entry } from '../lib/types';
  import SolveDetails from '../components/SolveDetails.svelte';

  let list = $state.raw<Entry[] | null>(null);
  let details = $state.raw<Details | null>(null);
  let problem = $state('');
  let search = $state('');

  const chosen = $derived(router.route.path[0] === 'solves' ? (router.route.path[1] ?? null) : null);
  const running = $derived(watch.status?.jobs.some((j) => j.job.phase === 'solving') ?? false);

  async function refresh() {
    try {
      list = await api.solves();
      problem = '';
    } catch (e) {
      problem = reason(e);
    }
  }

  $effect(() => {
    void watch.changes;
    void refresh();
  });

  const jobOf = (s: Entry) => watch.status?.jobs.find((j) => j.name === s.name)?.job ?? s.job;

  // What is being worked on, in the order of the queue, then the newest. The first one is shown
  // unless another one has been chosen.
  const latest = (solves: Entry[]) => {
    const queue = watch.status?.jobs.map((j) => j.name) ?? [];
    const place = (s: Entry) => (queue.includes(s.name) ? queue.indexOf(s.name) : queue.length);
    return [...solves].sort((a, b) => place(a) - place(b) || (b.saved ?? Infinity) - (a.saved ?? Infinity));
  };
  const shown = $derived(chosen ?? (list && list.length > 0 ? latest(list)[0].name : null));
  const found = $derived(
    latest((list ?? []).filter((s) => `${s.name} ${s.title}`.toLowerCase().includes(search.toLowerCase()))),
  );

  async function read(name: string) {
    try {
      const answer = await api.details(name);
      if (name === shown) details = answer;
      // Work that has begun elsewhere.
      if (answer.job && !watch.status?.jobs.some((j) => j.name === name)) void watch.look();
    } catch (e) {
      if (name === shown) {
        details = null;
        if (chosen) problem = reason(e);
      }
    }
  }

  $effect(() => {
    void watch.changes;
    if (!shown) {
      details = null;
      return;
    }
    const name = shown;
    void read(name);
    if (!running) return;
    const timer = setInterval(() => !document.hidden && void read(name), 2000);
    return () => clearInterval(timer);
  });

  function progress(s: Entry): string {
    const job = jobOf(s);
    if (job) return capital(phaseName(job)) + (job.phase === 'solving' ? '…' : '');
    if (s.error) return 'Failed';
    return s.saved === null ? '' : when(s.saved);
  }

  function quality(s: Entry): string {
    const job = jobOf(s);
    const exploitability = job?.exploitability ?? s.exploitability;
    if (exploitability !== null) return `${exploitable(exploitability)} exploitable`;
    if ((job?.engine ?? s.engine) === 'sampling')
      return `${count(job?.steps || s.steps)} ${stepName('sampling')}`;
    return '';
  }
</script>

<svelte:head><title>Solves – Roker</title></svelte:head>

{#if problem}<p class="problem" role="alert">{problem}</p>{/if}

{#if list && list.length === 0}
  <div class="empty">
    <h1>No solves yet</h1>
    <p class="muted">
      Set up a hand from the first card on, or a single spot on the flop, turn or river. Solves are stored in {watch
        .status?.folder ?? 'a folder of your choice'}.
    </p>
    <a class="button strong" href={href(['new'])}>New solve</a>
  </div>
{:else if list}
  <div class="page">
    <section aria-label="Solves">
      <div class="tools">
        <input type="search" placeholder="Search" aria-label="Search solves" bind:value={search} />
        <a class="button strong" href={href(['new'])}>New solve</a>
      </div>
      <ul class="panel">
        {#each found as s (s.name)}
          <li>
            <a
              href={href(['solves', s.name])}
              aria-current={s.name === shown ? 'true' : undefined}
              ondblclick={() => go(href(['study', s.name]))}
            >
              <span class="row">
                <b>{s.name}</b><span class={['muted', 'state', { problem: s.error }]}>{progress(s)}</span>
              </span>
              <span class="muted">{s.title}</span>
              <span class="row muted nums">
                <span>{quality(s)}</span><span>{s.size > 0 ? bytes(s.size) : ''}</span>
              </span>
            </a>
          </li>
        {:else}
          <li class="muted none">Nothing is called like this.</li>
        {/each}
      </ul>
    </section>
    {#if details && details.name === shown}
      <SolveDetails
        {details}
        all={list}
        onchange={(name) => {
          void refresh();
          go(name ? href(['solves', name]) : href([]), true);
          // Under the same name nothing else would tell that something is different now.
          if (name === details?.name) void read(name);
        }}
      />
    {/if}
  </div>
{/if}

<style>
  .page {
    display: grid;
    grid-template-columns: minmax(270px, 360px) minmax(0, 780px);
    gap: 16px;
    align-items: start;
  }

  .empty {
    display: grid;
    justify-items: start;
    gap: 14px;
    max-width: 36em;
    margin: 12vh auto 0;
  }

  .tools {
    display: flex;
    gap: 8px;
    margin-bottom: 10px;
  }

  ul {
    margin: 0;
    padding: 0;
    overflow: hidden;
    list-style: none;
  }

  li + li {
    border-top: 1px solid var(--line);
  }

  li a {
    display: grid;
    gap: 2px;
    padding: 10px 12px;
    font-size: 13px;
    text-decoration: none;
  }

  li a:focus-visible {
    outline-offset: -2px;
  }

  li a:hover,
  li a[aria-current] {
    background: var(--hover);
  }

  li b {
    overflow: hidden;
    font-size: 14px;
    text-overflow: ellipsis;
  }

  .row {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }

  .state {
    flex: none;
  }

  .state.problem {
    color: var(--bad);
  }

  .none {
    padding: 12px;
  }

  @media (max-width: 860px) {
    .page {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
