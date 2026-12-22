<script lang="ts">
  // The frame around the pages: tabs, settings popup and glossary.
  import { onMount } from 'svelte';
  import Glossary from './lib/Glossary.svelte';
  import HandPage from './lib/HandPage.svelte';
  import QuizPage from './lib/QuizPage.svelte';
  import SolveDialog from './lib/SolveDialog.svelte';
  import StudyPage from './lib/StudyPage.svelte';
  import TermTip from './lib/TermTip.svelte';
  import ToolsPage from './lib/tools/ToolsPage.svelte';
  import { closeTip, help, openGlossary } from './lib/help.svelte';
  import { api } from './lib/api';
  import { refresh, solver } from './lib/solver.svelte';

  // The address says which page is open: #/quiz, #/hand, #/tools, #/tools/icm, or a spot of Study (#0,1,Kh).
  const PAGES = { study: 'Study', quiz: 'Quiz', hand: 'My hand', tools: 'Tools' };
  type Page = keyof typeof PAGES;
  const pageAt = (hash: string): Page => (['quiz', 'hand', 'tools'] as const).find((p) => hash.startsWith('#/' + p)) ?? 'study';
  const toolAt = (hash: string) => (hash === '#/tools/icm' ? 'icm' : 'equity');
  const spotAt = (hash: string) => (pageAt(hash) === 'study' ? hash.slice(1).split(',').filter(Boolean) : []);

  let page = $state(pageAt(location.hash));
  let spot = $state(spotAt(location.hash)); // where Study is
  let tool = $state<'equity' | 'icm'>(toolAt(location.hash));
  const links = $derived({ study: '#' + spot.join(','), quiz: '#/quiz', hand: '#/hand', tools: tool === 'icm' ? '#/tools/icm' : '#/tools' });

  // Pages stay in place when another one is open, so that each is as it was when it opens again.
  let study = $state<StudyPage>();
  let quiz = $state<QuizPage>();
  let hand = $state<HandPage>();
  let tools = $state<ToolsPage>();

  function onHash() {
    page = pageAt(location.hash);
    if (page === 'tools') tool = toolAt(location.hash);
    if (page === 'study' && location.hash.slice(1) !== spot.join(',')) study!.goTo(spotAt(location.hash));
  }

  function openStudy(solve: string, path: string[], cls: number | null) {
    history.pushState(null, '', '#');
    page = 'study';
    study!.show(solve, path, cls);
  }

  // ---- Settings popup ----
  let settingsOpen = $state(false);

  function openSettings() {
    location.hash = links.study;
    settingsOpen = true;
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
    ({ study, quiz, hand, tools })[page]?.onKey(e);
  }

  onMount(() => {
    refresh().then(() => {
      if (page === 'study' && solver.status?.state === 'idle') settingsOpen = true;
    });
  });
</script>

<svelte:head><title>Roker — {PAGES[page]}</title></svelte:head>
<svelte:window onkeydown={onKey} onhashchange={onHash} />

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
      <div class="progress" title="Solving…"><div style="width:{solver.status.progress * 100}%"></div></div>
    {/if}
  </header>

  <div class="main">
    {#if help.panel}<Glossary />{/if}
    <div class="pages" inert={settingsOpen}>
      <div class="page" class:open={page === 'study'}>
        <StudyPage bind:this={study} bind:path={spot} active={page === 'study'} onSettings={() => (settingsOpen = true)} />
      </div>
      <div class="page" class:open={page === 'quiz'}>
        <QuizPage bind:this={quiz} active={page === 'quiz'} onStudy={openStudy} onSettings={openSettings} />
      </div>
      <div class="page" class:open={page === 'hand'}>
        <HandPage bind:this={hand} active={page === 'hand'} onStudy={openStudy} />
      </div>
      <div class="page" class:open={page === 'tools'}>
        <ToolsPage bind:this={tools} active={page === 'tools'} {tool} />
      </div>
    </div>
  </div>

  <SolveDialog open={settingsOpen} status={solver.status} error={solver.error} onClose={() => (settingsOpen = false)} onOpen={openSolve} />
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
  @media (max-width: 430px) { .name { display: none; } }
</style>
