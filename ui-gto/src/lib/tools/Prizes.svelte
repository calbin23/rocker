<!-- What tournament stacks are worth, and what risking them costs. -->
<script lang="ts">
  import { aborted, reason, roker } from '../roker/wire';
  import { decimal, percent } from '../settings/format';
  import { readNumbers } from '../settings/setup';
  import type { IcmAnswer } from '../roker/wire';
  import TextInput from '../settings/TextInput.svelte';

  let payouts = $state([50, 30, 20]);
  let stacks = $state([12, 25, 8, 15]);
  let others = $state<number[]>([]);
  let answer = $state.raw<IcmAnswer | null>(null);
  let problem = $state('');
  let working = $state(false);

  $effect(() => {
    const body = { payouts: [...payouts], stacks: [...stacks], others: [...others] };
    const controller = new AbortController();
    working = true;
    const timer = setTimeout(async () => {
      try {
        answer = await roker.icm(body, controller.signal);
        problem = '';
      } catch (e) {
        if (aborted(e)) return;
        problem = reason(e);
        answer = null;
      }
      working = false;
    }, 200);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  });

  const chips = $derived([...stacks, ...others].reduce((a, b) => a + b, 0));
  const prizes = $derived(payouts.reduce((a, b) => a + b, 0));
  const lists = { read: readNumbers, write: (v: number[]) => v.join(', ') };
  const part = (x: number, of: number) => (of > 0 ? percent(x / of) : '–');
  /** Equity that a call for the whole stack needs beyond the pot odds of an even bet. */
  const premium = (factor: number) => factor / (1 + factor) - 0.5;
</script>

<section class="panel">
  <div class="inputs">
    <TextInput
      label="Prizes, from the first place down"
      value={payouts}
      {...lists}
      onchange={(v) => (payouts = v)}
    />
    <TextInput
      label="Stacks at this table"
      value={stacks}
      {...lists}
      onchange={(v) => (stacks = v)}
      hint="2 to 9 players"
    />
    <TextInput
      label="Stacks at other tables"
      value={others}
      {...lists}
      onchange={(v) => (others = v)}
      placeholder="none"
    />
  </div>
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  {#if answer && answer.equities.length === stacks.length}
    <div class={['results', { old: working }]}>
      <div class="scroll">
        <table class="data">
          <thead>
            <tr>
              <th scope="col">Stack</th><th scope="col">Part of all chips</th><th scope="col">Worth</th><th
                scope="col"
              >
                Part of all prizes
              </th>
            </tr>
          </thead>
          <tbody>
            {#each stacks as stack, i (i)}
              <tr>
                <td><b>{decimal(stack)}</b></td>
                <td>{part(stack, chips)}</td>
                <td>{answer.equities[i].toFixed(2)}</td>
                <td>{part(answer.equities[i], prizes)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <div>
        <h2>All-in against each other</h2>
        <p class="muted">
          How many times more losing costs than winning brings (bubble factor), and how much more than half of
          the hands have to be won to break even.
        </p>
      </div>
      <div class="scroll">
        <table class="data">
          <thead>
            <tr>
              <th scope="col">Stack</th>
              {#each stacks as stack, j (j)}<th scope="col">against {decimal(stack)}</th>{/each}
            </tr>
          </thead>
          <tbody>
            {#each answer.factors as row, i (i)}
              <tr>
                <td><b>{decimal(stacks[i])}</b></td>
                {#each row as factor, j (j)}
                  <td>
                    {#if factor === null}
                      <span class="muted">–</span>
                    {:else}
                      {factor.toFixed(2)} <small class="muted">+{percent(premium(factor))}</small>
                    {/if}
                  </td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </div>
  {/if}
</section>

<style>
  section,
  .results {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
  }

  section {
    padding: 16px;
  }

  .inputs {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 14px;
  }

  .old {
    opacity: 0.55;
  }

  .results p {
    margin-top: 3px;
    max-width: 62em;
  }

  .scroll {
    overflow-x: auto;
  }
</style>
