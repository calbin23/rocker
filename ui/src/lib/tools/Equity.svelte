<!-- All-in equity of two to nine ranges. -->
<script lang="ts">
  import { aborted, reason, roker } from '../roker/wire';
  import { percent } from '../settings/format';
  import type { EquityAnswer } from '../roker/wire';
  import BoardField from '../settings/BoardField.svelte';
  import RangeField from '../settings/RangeField.svelte';

  let ranges = $state(['QQ+,AKs,AKo', 'TT+,AQs+,AQo+,KQs']);
  let board = $state('');
  let answer = $state.raw<EquityAnswer | null>(null);
  let problem = $state('');
  let working = $state(false);

  $effect(() => {
    const [hands, cards] = [[...ranges], board];
    const controller = new AbortController();
    working = true;
    const timer = setTimeout(async () => {
      try {
        answer = await roker.equity(hands, cards, controller.signal);
        problem = '';
      } catch (e) {
        if (aborted(e)) return;
        problem = reason(e);
        answer = null;
      }
      working = false;
    }, 250);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  });
</script>

<section class="panel">
  <BoardField value={board} onchange={(b) => (board = b)} empty />
  {#each ranges as range, i (i)}
    <div class="player">
      <div class="head">
        <b>Player {i + 1}</b>
        <span class={['share', 'nums', { old: working }]}>
          {answer && answer.share[i] !== undefined ? percent(answer.share[i], 2) : '–'}
          {#if answer && answer.error[i] > 0}<small class="muted">
              ± {Math.max(answer.error[i] * 100, 0.01).toFixed(2)}
            </small>{/if}
        </span>
        {#if ranges.length > 2}<button type="button" class="link" onclick={() => ranges.splice(i, 1)}>
            Remove
          </button>{/if}
      </div>
      <div class="track" aria-hidden="true"><span style:width="{(answer?.share[i] ?? 0) * 100}%"></span></div>
      <RangeField label="player {i + 1}" value={range} onchange={(v) => (ranges[i] = v)} />
    </div>
  {/each}
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  {#if ranges.length < 9}
    <button type="button" class="button small" onclick={() => ranges.push('22+,A2s+,KTs+,QTs+,JTs,ATo+,KQo')}>
      Add a player
    </button>
  {/if}
  <p class="muted small">
    Everything that can come is counted for two ranges from the flop on; otherwise two million hands are
    dealt, and the likely error is given.
  </p>
</section>

<style>
  section {
    display: grid;
    justify-items: start;
    gap: 16px;
    padding: 16px;
  }

  .player {
    display: grid;
    gap: 8px;
    width: 100%;
  }

  .head {
    display: flex;
    align-items: baseline;
    gap: 14px;
  }

  .share {
    font-size: 20px;
    font-weight: 650;
  }

  .share small {
    font-size: 13px;
    font-weight: 400;
  }

  .old {
    opacity: 0.55;
  }

  .link {
    margin-left: auto;
  }

  .track {
    height: 6px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--line);
  }

  .track span {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--player-1);
  }

  .small {
    font-size: 13px;
  }

  /* A range that cannot be read says so itself. */
  section:has(:global([aria-invalid='true'])) > .problem {
    display: none;
  }
</style>
