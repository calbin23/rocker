<script lang="ts">
  // The frame around the pages: tabs, settings popup and glossary.
  import { onMount } from 'svelte';
  import Glossary from './lib/Glossary.svelte';
  import type HandPage from './lib/HandPage.svelte';
  import type QuizPage from './lib/QuizPage.svelte';
  import type ReviewPage from './lib/ReviewPage.svelte';
  import type { SettingsTab } from './lib/SolveDialog.svelte';
  import StudyPage from './lib/StudyPage.svelte';
  import TermTip from './lib/TermTip.svelte';
  import type ToolsPage from './lib/tools/ToolsPage.svelte';
  import { closeTip, help, openGlossary } from './lib/help.svelte';
  import { api } from './lib/api';
  import { refresh, setFast, solver } from './lib/solver.svelte';

  // The address says which page is open: #/quiz, #/hand, #/review and maybe the number of a hand, #/tools, #/tools/icm,
  // or a spot of Study (#0,1,Kh).
  const PAGES = { study: 'Study', quiz: 'Quiz', hand: 'My hand', review: 'Review', tools: 'Tools' };
  type Page = keyof typeof PAGES;
  const pageAt = (hash: string): Page => (['quiz', 'hand', 'review', 'tools'] as const).find((p) => hash.startsWith('#/' + p)) ?? 'study';
  const toolAt = (hash: string) => (hash === '#/tools/icm' ? 'icm' : 'equity');
  const spotAt = (hash: string) => (pageAt(hash) === 'study' ? hash.slice(1).split(',').filter(Boolean) : []);

  let page = $state(pageAt(location.hash));
  let spot = $state(spotAt(location.hash)); // where Study is
  let tool = $state<'equity' | 'icm'>(toolAt(location.hash));
  const links = $derived({ study: '#' + spot.join(','), quiz: '#/quiz', hand: '#/hand', review: '#/review', tools: tool === 'icm' ? '#/tools/icm' : '#/tools' });

  // Study is what the interface starts with. The rest is loaded when it is opened for the first time, and then
  // stays in place, so that each page is as it was when it opens again.
  let opened = $state({ study: true, quiz: false, hand: false, review: false, tools: false, settings: false });
  opened[pageAt(location.hash)] = true;
  let study = $state<StudyPage>();
  let quiz = $state<QuizPage>();
  let hand = $state<HandPage>();
  let review = $state<ReviewPage>();
  const played = location.hash.match(/^#\/review\/(.+)/)?.[1] ?? ''; // the hand that the page was opened with
  let tools = $state<ToolsPage>();

  function onHash() {
    page = pageAt(location.hash);
    opened[page] = true;
    if (page === 'tools') tool = toolAt(location.hash);
    if (page === 'study' && location.hash.slice(1) !== spot.join(',')) study!.goTo(spotAt(location.hash));
  }

  function openStudy(solve: string, path: string[], cls: number | null) {
    history.pushState(null, '', '#');
    page = 'study';
    study!.show(solve, path, cls);
  }

  /** The solve of a hand that was judged. Nobody has worked with it here so far, so Study has to get to know it. */
  async function studyHand(solve: string, path: string[], cls: number | null) {
    openStudy(solve, path, cls);
    await api.libraryLoad(solve);
    await refresh();
  }

  // ---- Settings popup ----
  let settingsOpen = $state(false);

  let settingsTab = $state<SettingsTab>('solve');

  function showSettings(tab: SettingsTab = settingsTab) {
    settingsTab = tab;
    opened.settings = settingsOpen = true;
  }
  function openSettings() {
    location.hash = links.study;
    showSettings();
  }

  // Study shows the solve that was started or picked from a list, from the root.
  async function openSolve(id: string) {
    await refresh();
    if (solver.status?.spotId !== id) {
      await api.libraryLoad(id);
      await refresh();
    }
    settingsOpen = false;
    location.hash = links.study;
    study!.show(id);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape' && help.tip) return closeTip();
    // The settings popup is in front: Escape closes it, also from a field, and nothing reaches the page behind.
    if (settingsOpen) {
      // Unless something is open in front of it, such as the editor of a range.
      if (e.key === 'Escape' && !document.querySelector('dialog[open]')) settingsOpen = false;
      return;
    }
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLSelectElement) return;
    ({ study, quiz, hand, review, tools })[page]?.onKey(e);
  }

  onMount(() => {
    refresh().then(() => {
      if (page === 'study' && solver.status?.state === 'idle') showSettings();
    });
  });
</script>

<svelte:head><title>Roker — {PAGES[page]}</title></svelte:head>
<svelte:window onkeydown={onKey} onhashchange={onHash} />

<!-- The server is gone, or a newer one that has other files. -->
{#snippet lost()}
  <div class="lost">
    <p>This part of the page could not be loaded. Is “roker serve” still running?</p>
    <button class="primary" onclick={() => location.reload()}>Reload</button>
  </div>
{/snippet}

<div class="app">
  <!-- inert: while the settings are open, the keyboard stays in them (and in the glossary) -->
  <header class="top" inert={settingsOpen}>
    <b class="name">Roker</b>
    <nav>
      {#each Object.entries(PAGES) as [id, name]}
        <a href={links[id as Page]} class:on={page === id} aria-current={page === id ? 'page' : undefined}>{name}</a>
      {/each}
    </nav>
    <button class:on={help.panel} onclick={() => (help.panel ? (help.panel = false) : openGlossary())} title="What EV, equity, EQR and the other words mean">? Glossary</button>
    {#if solver.status?.state === 'running'}
      <button
        class:on={solver.fast}
        aria-pressed={solver.fast}
        onclick={() => setFast(!solver.fast)}
        title="The solver has to wait while the ranges on screen are refreshed. Fast mode does that about every 30 seconds instead of every few, so that the solve is done sooner."
      >Fast mode</button>
      <div class="progress" title="Solving…"><div style="width:{solver.status.progress * 100}%"></div></div>
    {/if}
  </header>

  <div class="main">
    {#if help.panel}<Glossary />{/if}
    <div class="pages" inert={settingsOpen}>
      <div class="page" class:open={page === 'study'}>
        <StudyPage bind:this={study} bind:path={spot} active={page === 'study'} onSettings={showSettings} />
      </div>
      <div class="page" class:open={page === 'quiz'}>
        {#if opened.quiz}
          {#await import('./lib/QuizPage.svelte') then { default: Quiz }}
            <Quiz bind:this={quiz} active={page === 'quiz'} onStudy={openStudy} onSettings={openSettings} />
          {:catch}{@render lost()}{/await}
        {/if}
      </div>
      <div class="page" class:open={page === 'hand'}>
        {#if opened.hand}
          {#await import('./lib/HandPage.svelte') then { default: Hand }}
            <Hand bind:this={hand} active={page === 'hand'} onStudy={openStudy} />
          {:catch}{@render lost()}{/await}
        {/if}
      </div>
      <div class="page" class:open={page === 'review'}>
        {#if opened.review}
          {#await import('./lib/ReviewPage.svelte') then { default: Review }}
            <Review bind:this={review} active={page === 'review'} open={played} onStudy={studyHand} />
          {:catch}{@render lost()}{/await}
        {/if}
      </div>
      <div class="page" class:open={page === 'tools'}>
        {#if opened.tools}
          {#await import('./lib/tools/ToolsPage.svelte') then { default: Tools }}
            <Tools bind:this={tools} active={page === 'tools'} {tool} />
          {:catch}{@render lost()}{/await}
        {/if}
      </div>
    </div>
  </div>

  {#if opened.settings}
    {#await import('./lib/SolveDialog.svelte') then { default: SolveDialog }}
      <SolveDialog bind:tab={settingsTab} open={settingsOpen} status={solver.status} error={solver.error} onClose={() => (settingsOpen = false)} onOpen={openSolve} />
    {:catch}
      {#if settingsOpen}<div class="over">{@render lost()}</div>{/if}
    {/await}
  {/if}
  <TermTip />
</div>

<style>
  .app { display: flex; flex-direction: column; height: 100vh; background: var(--bg); }
  .top {
    position: relative; flex-shrink: 0; height: var(--header); display: flex; align-items: center; gap: 16px; padding: 0 8px 0 14px;
    background: var(--panel); border-bottom: 1px solid var(--border);
  }
  .name { font-size: 13.5px; white-space: nowrap; }
  nav { flex: 1; display: flex; gap: 2px; }
  nav a { padding: 5px 12px; border-radius: 6px; color: var(--muted); font-weight: 600; text-decoration: none; white-space: nowrap; }
  nav a:hover { color: var(--text); }
  nav a.on { background: var(--panel-3); color: var(--text); }
  .top button { font-size: 12px; padding: 4px 10px; white-space: nowrap; }
  .top button.on { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }
  .progress { position: absolute; left: 0; right: 0; bottom: -2px; height: 2px; background: #1a1a1f; }
  .progress div { height: 100%; background: var(--teal); transition: width 0.3s; }
  .main { flex: 1; min-height: 0; display: flex; }
  .pages { flex: 1; min-width: 0; min-height: 0; container-type: inline-size; } /* the glossary can take some of the window */
  .page { display: none; height: 100%; flex-direction: column; }
  .page.open { display: flex; }
  .lost { margin: auto; padding: 24px; text-align: center; }
  .over { position: fixed; inset: 0; z-index: 30; display: flex; background: var(--bg); }
  @media (max-width: 430px) { .name { display: none; } }
</style>
