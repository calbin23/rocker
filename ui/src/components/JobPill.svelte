<!-- What the solver is working on, for the top of every page. -->
<script lang="ts">
  import { duration } from '../lib/format';
  import { completion, phaseName } from '../lib/jobs';
  import { href } from '../lib/route.svelte';
  import { watch } from '../lib/status.svelte';

  const current = $derived(watch.status?.jobs[0]);
  const waiting = $derived((watch.status?.jobs.length ?? 1) - 1);
  const done = $derived(current ? completion(current.job) : null);
</script>

{#if current}
  <a class="pill" href={href(['solves', current.name])}>
    <span class="name">{current.name}</span>
    <span class="muted nums">
      {phaseName(current.job)}{current.job.phase === 'solving' ? ` ${duration(current.job.seconds)}` : ''}
    </span>
    {#if done !== null}
      <span class="track" aria-hidden="true"><span style:width="{done * 100}%"></span></span>
    {/if}
    {#if waiting > 0}
      <span class="muted">+{waiting}</span>
    {/if}
  </a>
{/if}

<style>
  .pill {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    height: 28px;
    padding: 0 11px;
    border: 1px solid var(--line-strong);
    border-radius: 14px;
    font-size: 13px;
    text-decoration: none;
    white-space: nowrap;
  }

  .pill:hover {
    background: var(--hover);
  }

  .name {
    overflow: hidden;
    max-width: 15em;
    font-weight: 600;
    text-overflow: ellipsis;
  }

  .track {
    width: 56px;
    height: 4px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--line);
  }

  .track span {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--strong);
  }

  @media (max-width: 760px) {
    .track,
    .name {
      display: none;
    }
  }
</style>
