<script lang="ts">
  // The glossary: a column beside the grid, so that its examples follow the hand being studied.
  import { tick, untrack } from 'svelte';
  import TermText from './TermText.svelte';
  import { GROUPS, TERMS, findTerms, type GroupId } from './glossary';
  import { help, openGlossary, setExplain } from './help.svelte';

  let group = $state<GroupId>('numbers');
  let query = $state('');
  let list = $state<HTMLElement>();
  const shown = $derived(findTerms(group, query));

  // Goes to the entry asked for, by a popover or by "See also".
  $effect(() => {
    const id = help.entry?.id;
    if (!id) return;
    untrack(() => {
      group = TERMS[id].group;
      query = '';
    });
    tick().then(() => {
      const entry = list?.querySelector<HTMLElement>(`[data-term="${id}"]`);
      if (entry) list!.scrollTop = entry.offsetTop - 6;
    });
  });

  function pick(g: GroupId) {
    group = g;
    query = '';
    help.entry = null;
    if (list) list.scrollTop = 0;
  }
</script>

<aside class="glossary" aria-label="Glossary">
  <div class="head">
    <b>Glossary</b>
    <button class="x" onclick={() => (help.panel = false)} aria-label="Close the glossary">✕</button>
  </div>
  <input bind:value={query} placeholder="Search a word…" aria-label="Search the glossary" />
  <div class="groups">
    {#each Object.entries(GROUPS) as [g, name]}
      <button class:on={!query.trim() && group === g} onclick={() => pick(g as GroupId)}>{name}</button>
    {/each}
  </div>

  <div class="list" bind:this={list}>
    {#if !help.here.status?.tree}
      <p class="muted">Solve a spot, or load one from the library, to see these terms explained with its numbers.</p>
    {/if}
    {#each shown as id (id)}
      {@const term = TERMS[id]}
      <article data-term={id} class:target={help.entry?.id === id}>
        <h3>{term.name}{#if term.full}<span class="muted">{term.full}</span>{/if}</h3>
        <TermText {id} here={help.here} />
        <p class="more">{term.more}</p>
        {#if term.see}
          <div class="see">
            <span class="muted">See also</span>
            {#each term.see as other}<button onclick={() => openGlossary(other)}>{TERMS[other].name}</button>{/each}
          </div>
        {/if}
      </article>
    {:else}
      <p class="muted">Nothing found for “{query.trim()}”.</p>
    {/each}
  </div>

  <label>
    <input type="checkbox" checked={help.explain} onchange={(e) => setExplain(e.currentTarget.checked)} />
    Explain underlined words when I point at them
  </label>
</aside>

<style>
  /* Above the dark layer of the settings popup: its terms can be looked up while filling the form. */
  .glossary {
    position: relative; z-index: 22; width: var(--glossary-width); flex-shrink: 0; min-height: 0; display: flex; flex-direction: column; gap: 8px;
    padding: 10px 12px; background: var(--panel); border-right: 1px solid var(--border); font-size: 12.5px; line-height: 1.45;
  }
  .head { display: flex; justify-content: space-between; align-items: center; font-size: 14px; }
  .x { background: transparent; border: none; font-size: 14px; padding: 2px 6px; }
  .groups { display: flex; gap: 4px; }
  .groups button { font-size: 12px; padding: 3px 9px; border-radius: 12px; }
  .groups button.on { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }

  .list { position: relative; flex: 1; min-height: 0; overflow-y: auto; margin-right: -8px; padding-right: 8px; }
  p { margin: 0 0 8px; }
  article { padding: 10px 8px 12px; border-top: 1px solid var(--border-soft); }
  article.target { background: var(--panel-2); box-shadow: inset 2px 0 0 var(--teal); }
  h3 { margin: 0 0 4px; font-size: 13.5px; display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 8px; }
  h3 .muted { font-size: 12px; font-weight: 400; }
  .more { margin: 8px 0 0; color: #b9b9c5; }
  .see { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; margin-top: 8px; font-size: 11.5px; }
  .see button { font-size: 11.5px; padding: 1px 8px; border-radius: 10px; }
  label { display: flex; align-items: center; gap: 6px; padding-top: 8px; border-top: 1px solid var(--border); font-size: 12px; }
  label input { margin: 0; }

  /* Too narrow for a third column: over the page instead. */
  @media (max-width: 1279px) {
    .glossary { position: fixed; inset: var(--header) auto 0 0; max-width: 100vw; box-shadow: 20px 0 50px rgba(0, 0, 0, 0.5); }
  }
</style>
