<!-- Everything about one solve, and what can be done with it. -->
<script lang="ts">
  import { api, reason } from '../lib/api';
  import { draft, freeName } from '../lib/draft.svelte';
  import {
    bytes,
    capital,
    count,
    decimal,
    duration,
    engineName,
    estimate,
    exploitable,
    percent,
    stepName,
    when,
  } from '../lib/format';
  import { completion, phaseName } from '../lib/jobs';
  import { go, href } from '../lib/route.svelte';
  import { watch } from '../lib/status.svelte';
  import type { Details, Entry } from '../lib/types';
  import Convergence from './Convergence.svelte';
  import Dialog from './Dialog.svelte';
  import NumberInput from './NumberInput.svelte';
  import Spark from './Spark.svelte';

  interface Props {
    details: Details;
    /** All solves, to know which names are taken. */
    all: Entry[];
    /** Called after something has been changed. */
    onchange: (name: string | null) => void;
  }

  let { details, all, onchange }: Props = $props();

  // The watch knows more recent numbers than the last answer.
  const job = $derived(watch.status?.jobs.find((j) => j.name === details.name)?.job ?? null);
  const done = $derived(job ? completion(job) : null);
  const exact = $derived((job?.engine ?? details.engine) !== 'sampling');
  const history = $derived(details.history);
  const result = $derived(details.result ?? details.history.at(-1) ?? null);
  const gains = $derived(details.gains);
  const target = $derived(job?.target ?? details.config?.solve.target ?? null);
  const stored = $derived(details.saved !== null);
  const viewable = $derived(
    stored || job?.phase === 'solving' || (job?.phase === 'saving' && details.steps > 0),
  );

  let dialog = $state<'continue' | 'test' | 'rename' | 'compact' | 'delete' | null>(null);
  let problem = $state('');
  let busy = $state(false);
  let minutes = $state(5);
  let aim = $state(0.1);
  let seconds = $state(60);
  let renamed = $state('');

  function ask(what: typeof dialog) {
    problem = '';
    renamed = details.name;
    minutes = 5;
    aim = Number(((details.exploitability ?? 0.6) / 2).toPrecision(2));
    dialog = what;
  }

  async function act(work: () => Promise<unknown>, next: string | null = details.name) {
    busy = true;
    problem = '';
    try {
      await work();
      dialog = null;
      await watch.look();
      onchange(next);
    } catch (e) {
      problem = reason(e);
    } finally {
      busy = false;
    }
  }

  function goOn() {
    const more = exact
      ? { target: aim, ...(minutes > 0 ? { seconds: minutes * 60 } : {}) }
      : { seconds: minutes * 60 };
    return act(() => api.goOn(details.name, more));
  }

  function reuse() {
    if (!details.config) return;
    const taken = all.map((s) => s.name);
    draft.set(freeName(details.name, taken), structuredClone(details.config));
    go(href(['new']));
  }

  let copied = $state(false);
  async function copy() {
    await navigator.clipboard.writeText(details.toml ?? '');
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }

  const facts = $derived(
    !(job?.engine ?? details.engine) && !stored
      ? []
      : [
          ['Engine', engineName(job?.engine ?? details.engine) || '–'],
          [capital(stepName(job?.engine ?? details.engine)), count(job?.steps || details.steps)],
          ['Solving time', duration(job?.seconds || details.seconds)],
          ...(details.exploitability !== null || job?.exploitability
            ? [
                [
                  'Exploitability',
                  `${exploitable(job?.exploitability ?? details.exploitability ?? 0)} of the pot`,
                ],
              ]
            : []),
          ...(details.nodes ? [['Points in the betting tree', count(details.nodes)]] : []),
          ...(stored
            ? [
                [
                  'File',
                  `${bytes(details.size)}, ${when(details.saved!)}${details.resumable ? '' : ', strategies only'}`,
                ],
              ]
            : []),
        ],
  );
</script>

<article class="panel">
  <div class="head">
    <div>
      <h1>{details.name}</h1>
      <p class="muted">{details.title}</p>
    </div>
    {#if viewable}
      <a class="button strong" href={href(['study', details.name])}>Study</a>
    {/if}
  </div>

  {#if details.error}
    <p class="problem" role="alert">{capital(details.error)}</p>
  {/if}

  {#if job}
    <div class="job">
      <div class="line">
        <b>{capital(phaseName(job))}</b>
        {#if job.phase === 'solving'}
          <span class="muted nums">
            {duration(job.seconds)}{job.time_limit ? ` of ${duration(job.time_limit)}` : ''}
            {#if job.rate > 0}· {count(job.rate)} {stepName(job.engine)}/s{/if}
            {#if job.exploitability !== null}· {exploitable(job.exploitability)}{target
                ? ` of ${decimal(target, 3)}% reached`
                : ''}{/if}
          </span>
        {/if}
        <button
          type="button"
          class="button small"
          disabled={busy}
          onclick={() => act(() => api.stop(details.name), details.steps > 0 || stored ? details.name : null)}
        >
          {job.phase === 'queued'
            ? 'Remove from the queue'
            : job.phase === 'saving'
              ? 'Give up'
              : job.phase === 'testing'
                ? 'Stop the test'
                : 'Stop and store'}
        </button>
      </div>
      {#if done !== null}
        <progress max="1" value={done}>{percent(done, 0)}</progress>
      {:else if job.phase !== 'queued'}
        <progress></progress>
      {/if}
      {#if job.note}<p class="muted">{capital(job.note)}</p>{/if}
      {#if job.phase === 'queued'}<p class="muted">Begins when the solves before it are done.</p>{/if}
    </div>
  {/if}
  {#if problem && !dialog}<p class="problem" role="alert">{problem}</p>{/if}

  {#if facts.length > 0}
    <dl>
      {#each facts as [name, text] (name)}
        <div>
          <dt>{name}</dt>
          <dd class="nums">{text}</dd>
        </div>
      {/each}
    </dl>
  {/if}

  {#if details.compromise}<p class="muted small">{capital(details.compromise)}.</p>{/if}

  {#if exact}<Convergence {history} {target} />{/if}

  {#if result && details.players.length > 0}
    <div class="scroll">
      <table class="data">
        <thead>
          <tr>
            <th scope="col">Player</th>
            <th scope="col">EV, {details.unit === 'bb' ? 'big blinds' : 'prize money'}</th>
            <th scope="col">While solving</th>
            {#if gains}<th scope="col">Gain by deviating</th>{/if}
          </tr>
        </thead>
        <tbody>
          {#each details.players as player, p (p)}
            {const [ev, error] = $derived(estimate(result.ev[p], result.error[p], details.unit))}
            <tr>
              <td>{player}</td>
              <td>
                {ev}{#if error}<span class="muted error">{error}</span>{/if}
              </td>
              <td><Spark values={history.map((h) => h.ev[p])} label="EV of {player} over time" /></td>
              {#if gains}
                <td>
                  {gains.gain[p] >= 0.0005
                    ? gains.gain[p].toFixed(3)
                    : gains.gain[p] > 0
                      ? '<0.001'
                      : 'none found'}
                </td>
              {/if}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    {#if gains && !exact}
      <p class="muted small">
        Tested at {count(gains.steps)} deals. A longer test can find a little more.
      </p>
    {/if}
  {/if}

  <div class="actions">
    {#if stored && !job}
      {#if details.resumable}<button type="button" class="button" onclick={() => ask('continue')}>
          Continue…
        </button>{/if}
      <button type="button" class="button" onclick={() => ask('test')}>Test…</button>
      <button type="button" class="button" onclick={() => ask('rename')}>Rename…</button>
      {#if details.resumable}<button type="button" class="button" onclick={() => ask('compact')}>
          Shrink…
        </button>{/if}
    {/if}
    {#if details.config}<button type="button" class="button" onclick={reuse}>
        Change and solve again
      </button>{/if}
    {#if !job && (stored || details.error)}<button
        type="button"
        class="button danger"
        onclick={() => ask('delete')}
      >
        Delete…
      </button>{/if}
  </div>

  {#if details.toml}
    <details>
      <summary>Settings</summary>
      <pre>{details.toml}</pre>
      <button type="button" class="button small" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
    </details>
  {/if}
</article>

{#if dialog === 'continue'}
  <Dialog title="Continue {details.name}" onclose={() => (dialog = null)}>
    {#if exact}
      <NumberInput
        label="Until the strategies are exploitable for at most"
        unit="% of the pot"
        value={aim}
        onchange={(v) => (aim = v ?? aim)}
      />
      <NumberInput
        label="But no longer than"
        unit="minutes"
        value={minutes}
        onchange={(v) => (minutes = v ?? minutes)}
      />
    {:else}
      <NumberInput
        label="For another"
        unit="minutes"
        value={minutes}
        onchange={(v) => (minutes = v ?? minutes)}
      />
    {/if}
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <button type="button" class="button strong" disabled={busy} onclick={goOn}>Continue</button>
  </Dialog>
{:else if dialog === 'test'}
  <Dialog title="Test {details.name}" onclose={() => (dialog = null)}>
    <p>
      {#if exact}
        Measures how much each player could gain by playing differently while the other sticks to the
        solution.
      {:else}
        Trains a player at a time to exploit the others while they stick to the solution, and measures the
        gain. The closer to zero, the better the solution.
      {/if}
    </p>
    {#if !exact}
      <NumberInput
        label="Time for all players together"
        unit="seconds"
        value={seconds}
        onchange={(v) => (seconds = v ?? seconds)}
      />
    {/if}
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <button
      type="button"
      class="button strong"
      disabled={busy}
      onclick={() => act(() => api.test(details.name, seconds))}
    >
      Test
    </button>
  </Dialog>
{:else if dialog === 'rename'}
  <Dialog title="Rename {details.name}" onclose={() => (dialog = null)}>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void act(() => api.rename(details.name, renamed.trim()), renamed.trim());
      }}
    >
      <label>New name <input type="text" bind:value={renamed} /></label>
      {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
      <button
        type="submit"
        class="button strong"
        disabled={busy || renamed.trim() === '' || renamed.trim() === details.name}
      >
        Rename
      </button>
    </form>
  </Dialog>
{:else if dialog === 'compact'}
  <Dialog title="Shrink {details.name}" onclose={() => (dialog = null)}>
    <p>
      Only the strategies are kept. The file, now {bytes(details.size)}, becomes several times smaller and can
      be studied as before, but the solve cannot be continued any more.
    </p>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <button
      type="button"
      class="button strong"
      disabled={busy}
      onclick={() => act(() => api.compact(details.name))}
    >
      {busy ? 'Shrinking…' : 'Keep only the strategies'}
    </button>
  </Dialog>
{:else if dialog === 'delete'}
  <Dialog title="Delete {details.name}?" onclose={() => (dialog = null)}>
    <p>
      {stored
        ? `The file with ${duration(details.seconds)} of solving is removed from the disk. This cannot be undone.`
        : 'The failed solve is removed from the list.'}
    </p>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <button
      type="button"
      class="button danger"
      disabled={busy}
      onclick={() => act(() => api.delete(details.name), null)}
    >
      Delete
    </button>
  </Dialog>
{/if}

<style>
  article {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    padding: 18px;
  }

  .head,
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px 16px;
  }

  .job {
    display: grid;
    gap: 8px;
    padding: 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }

  .line .muted {
    margin-right: auto;
  }

  progress {
    width: 100%;
    height: 6px;
    accent-color: var(--strong);
  }

  dl {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
    gap: 12px 20px;
  }

  dt {
    color: var(--muted);
    font-size: 12.5px;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .small {
    font-size: 13px;
  }

  .scroll {
    overflow-x: auto;
  }

  .error {
    margin-left: 6px;
  }

  summary {
    color: var(--muted);
    cursor: pointer;
  }

  pre {
    max-height: 420px;
    margin: 8px 0;
    padding: 12px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--field);
    font-size: 12.5px;
    line-height: 1.5;
  }

  form,
  form label {
    display: grid;
    gap: 10px;
  }

  form label {
    gap: 5px;
  }
</style>
