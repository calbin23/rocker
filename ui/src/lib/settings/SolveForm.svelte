<!-- Setting up a solve: everything that roker can do. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { aborted, reason, roker } from '../roker/wire';
  import { STREETS } from './cards';
  import { freeName, lossUnit, nameOf } from '../roker/settings';
  import { draft } from './draft.svelte';
  import { bytes, capital, count } from './format';
  import { deletePreset, loadSavedPresets, savePreset, type SavedPreset } from './saved';
  import {
    addSeat,
    complete,
    payoff,
    positions,
    readNumbers,
    removeSeat,
    seatNames,
    setPayoff,
    setPlayers,
    setStart,
    startOf,
    writeSizes,
    type Payoff,
    type Start,
  } from './setup';
  import { api, loadTerms } from '../api';
  import type { Checked, Config, Engine, Example, Limp, Status, StreetSizes } from '../roker/wire';
  import BoardField from './BoardField.svelte';
  import NumberInput from './NumberInput.svelte';
  import RangeField from './RangeField.svelte';
  import SizesInput from './SizesInput.svelte';
  import TextInput from './TextInput.svelte';

  interface Props {
    /** A solve has been started, or put into the queue behind others. */
    onStarted: (name: string, queued: boolean) => void;
  }
  let { onStarted }: Props = $props();

  let ready = $state(false);
  let examples = $state.raw<Example[]>([]);
  let taken = $state.raw<string[]>([]);
  let checked = $state.raw<Checked | null>(null);
  let problem = $state('');
  let checking = $state(false);
  let starting = $state(false);
  let refusal = $state('');
  let toml = $state<string | null>(null);
  let tomlProblem = $state('');

  const config = $derived(draft.current?.config);
  const players = $derived(
    config?.game ? positions(config.game.stacks.length) : config?.spot ? seatNames(config.spot) : [],
  );

  const names = () => roker.solves().then((l) => l.map((s) => s.name));
  const start = $derived(config ? startOf(config) : 'hand');

  onMount(async () => {
    try {
      [examples, taken] = await Promise.all([roker.examples(), names(), loadTerms()]);
      if (!draft.current) use(examples[0].config);
      ready = true;
    } catch (e) {
      problem = reason(e);
    }
  });

  function use(config: Config) {
    draft.set(structuredClone(config));
    toml = null;
    refusal = '';
  }

  // What the solver is doing: it decides how much memory is free, and whether a new solve has to wait.
  let status = $state.raw<Status | null>(null);
  let changes = $state(0);
  onMount(() => {
    const look = async () => {
      const list = (s: Status | null) => s?.jobs.map((j) => `${j.name} ${j.job.phase}`).join('\n');
      const now = await roker.status().catch(() => null);
      if (now && list(now) !== list(status)) ++changes;
      status = now ?? status;
    };
    void look();
    const timer = setInterval(look, 1500);
    return () => clearInterval(timer);
  });

  // Settings that are kept under a name.
  let saved = $state.raw<SavedPreset[]>(loadSavedPresets());
  let saveAs = $state('');
  function save() {
    if (!config || !saveAs.trim()) return;
    saved = savePreset(saveAs.trim(), $state.snapshot(config));
    saveAs = '';
  }

  // Whatever is changed is kept, and checked by the solver; also when it has more or less to do.
  $effect(() => {
    void changes;
    if (!draft.current) return;
    const content = JSON.stringify(draft.current.config);
    draft.keep();
    const controller = new AbortController();
    checking = true;
    const timer = setTimeout(async () => {
      try {
        checked = await roker.check({ config: complete(JSON.parse(content)) }, controller.signal);
        problem = '';
      } catch (e) {
        if (aborted(e)) return;
        problem = reason(e);
      }
      checking = false;
    }, 200);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  });

  let longTime = 0; // the limit of the settings that a solve before the flop was made of
  function begin(from: Start) {
    if (!config || from === start) return;
    const spot = !!config.spot, short = start === 'preflop';
    setStart(config, from);
    // Before the flop, more time than this changes next to nothing.
    if (from === 'preflop') [longTime, config.solve.time] = [config.solve.time, 30];
    else if (short) config.solve.time = longTime;
    if (spot !== !!config.spot) draft.current!.compact = !spot;
  }

  async function applyToml() {
    if (toml === null || !draft.current) return;
    try {
      const answer = await roker.check({ toml });
      draft.current.config = answer.config;
      toml = null;
      tomlProblem = '';
    } catch (e) {
      tomlProblem = reason(e);
    }
  }

  async function launch() {
    if (!draft.current) return;
    starting = true;
    refusal = '';
    const { config, compact } = $state.snapshot(draft.current);
    try {
      const { name, queued } = await api.start(complete(config), compact);
      taken = await names();
      onStarted(name, queued);
    } catch (e) {
      refusal = reason(e);
    }
    starting = false;
  }

  const forecast = $derived(checked?.forecast);
  const exact = $derived(forecast ? forecast.engine.startsWith('exact') : false);
  const share = $derived(forecast?.limit_bytes ? forecast.table_bytes / forecast.limit_bytes : null);
  /** The name follows from the settings. */
  const name = $derived(config ? nameOf(config) : '');
  const free = $derived(freeName(name, new Set(taken)));
  const queue = $derived(status?.jobs.length ?? 0);

  const exampleNames: Record<string, string> = {
    'heads-up': 'Heads-up',
    'six-max': 'Six players',
    'nine-max': 'Nine players',
    'push-fold': 'Push or fold',
    icm: 'Bubble with ICM',
    flop: 'Flop, heads-up',
    multiway: 'Turn, three players',
  };
  const starts: { id: Start; name: string }[] = [
    { id: 'hand', name: 'Whole hand' },
    { id: 'preflop', name: 'Only before the flop' },
    { id: 'spot', name: 'One spot on flop, turn or river' },
  ];
  const payoffs: { id: Payoff; name: string }[] = [
    { id: 'chips', name: 'Chips' },
    { id: 'rake', name: 'Cash game with rake' },
    { id: 'icm', name: 'Tournament prizes (ICM)' },
  ];
  const streets: { id: 'flop' | 'turn' | 'river' | 'multiway'; name: string }[] = [
    { id: 'flop', name: 'Flop' },
    { id: 'turn', name: 'Turn' },
    { id: 'river', name: 'River' },
    { id: 'multiway', name: 'Three or more players' },
  ];
  const first = $derived(
    config?.spot ? Math.max((config.spot.board.match(/[2-9TJQKA][shdc]/gi)?.length ?? 3) - 2, 1) : 0,
  );
  const lists = { read: readNumbers, write: (v: number[]) => v.join(', ') };

  /** Drops settings that say nothing, so that the general ones hold. */
  function setStreet(id: (typeof streets)[number]['id'], change: Partial<StreetSizes>) {
    if (!config) return;
    config.postflop[id] = { ...config.postflop[id], ...change };
  }
</script>

{#if ready && draft.current && config}
  <div class="page">
    <form class="settings" onsubmit={(e) => e.preventDefault()}>
      <fieldset class="panel">
        <legend>Start from an example</legend>
        <div class="examples">
          {#each examples as example (example.name)}
            <button type="button" class="button small" title={example.about} onclick={() => use(example.config)}>
              {exampleNames[example.name] ?? capital(example.name)}
            </button>
          {/each}
        </div>
        <div class="own">
          <span class="muted">Yours</span>
          {#each saved as p (p.name)}
            <span class="pair">
              <button type="button" class="button small" onclick={() => use(p.config)}>{p.name}</button>
              <button
                type="button" class="button small" aria-label="Delete the settings {p.name}" title="Delete"
                onclick={() => confirm(`Delete the saved settings “${p.name}”?`) && (saved = deletePreset(p.name))}
              >
                ✕
              </button>
            </span>
          {/each}
          <input
            type="text" placeholder="Name these settings…" aria-label="Name for these settings" maxlength="60" bind:value={saveAs}
            onkeydown={(e) => e.key === 'Enter' && (e.preventDefault(), save())}
          />
          <button type="button" class="button small" disabled={!saveAs.trim()} onclick={save}>
            {saved.some((p) => p.name === saveAs.trim()) ? 'Overwrite' : 'Save'}
          </button>
        </div>
      </fieldset>

      <fieldset class="panel">
        <legend>Situation</legend>
        <div class="segments" role="group" aria-label="What to solve">
          {#each starts as s (s.id)}
            <button type="button" aria-pressed={start === s.id} onclick={() => begin(s.id)}>
              {s.name}
            </button>
          {/each}
        </div>

        {#if start === 'preflop'}
          <p class="muted small">
            The hand ends with the betting before the flop. Whoever is still in then compares hands, as if
            everybody checked to the river. This takes seconds and almost no memory, but hands that are hard
            to play later, such as weak ones out of position, look better than they are.
          </p>
        {/if}

        {#if config.game}
          {const game = $derived(config.game)}
          <div class="label">
            <span>Players</span>
            <div class="segments" role="group" aria-label="Players">
              {#each [2, 3, 4, 5, 6, 7, 8, 9] as n (n)}
                <button
                  type="button"
                  aria-pressed={game.stacks.length === n}
                  onclick={() => setPlayers(config, n)}
                >
                  {n}
                </button>
              {/each}
            </div>
          </div>
          <div class="label">
            <span>Stacks</span>
            <div class="stacks">
              {#each players as name, i (i)}
                <NumberInput
                  label={name}
                  value={game.stacks[i]}
                  onchange={(v) => (game.stacks[i] = v ?? 0)}
                />
              {/each}
            </div>
            {#if game.stacks.some((s) => s !== game.stacks[0])}
              <button
                type="button"
                class="link"
                onclick={() => (game.stacks = game.stacks.map(() => game.stacks[0]))}
              >
                Give everybody {game.stacks[0]}
              </button>
            {/if}
          </div>
          <div class="row">
            <NumberInput
              label="Small blind"
              value={game.blinds[0]}
              onchange={(v) => (game.blinds[0] = v ?? 0)}
            />
            <NumberInput
              label="Big blind"
              value={game.blinds[1]}
              onchange={(v) => (game.blinds[1] = v ?? 1)}
            />
            <NumberInput label="Ante per player" value={game.ante} onchange={(v) => (game.ante = v ?? 0)} />
            <NumberInput
              label="Ante of the big blind"
              value={game.bb_ante}
              onchange={(v) => (game.bb_ante = v ?? 0)}
            />
          </div>
        {:else if config.spot}
          {const spot = $derived(config.spot)}
          <BoardField value={spot.board} onchange={(v) => (spot.board = v)} />
          <div class="row">
            <NumberInput label="Pot" value={spot.pot} onchange={(v) => (spot.pot = v ?? 0)} />
            <NumberInput
              label="Big blind"
              value={spot.big_blind}
              onchange={(v) => (spot.big_blind = v ?? 1)}
              hint="In the unit of pot and stacks; the smallest bet"
            />
          </div>
          <div class="label">
            <span>Players, in the order in which they act</span>
            <div class="seats">
              {#each spot.stacks as stack, i (i)}
                <div class="seat">
                  <div class="who">
                    <TextInput
                      label="Name"
                      quiet
                      value={players[i]}
                      read={(t) => t.trim() || null}
                      write={(t) => t}
                      onchange={(t) => (spot.names = players.map((n, j) => (j === i ? t : n)))}
                    />
                    <NumberInput
                      label="Stack of {players[i]}"
                      quiet
                      value={stack}
                      onchange={(v) => (spot.stacks[i] = v ?? 0)}
                      unit="behind"
                    />
                    {#if spot.stacks.length > 2}
                      <button type="button" class="link" onclick={() => removeSeat(config, i)}>Remove</button>
                    {/if}
                  </div>
                  <RangeField
                    label={players[i]}
                    value={spot.ranges[i]}
                    onchange={(v) => (spot.ranges[i] = v)}
                  />
                </div>
              {/each}
            </div>
            {#if spot.stacks.length < 9}
              <button type="button" class="button small" onclick={() => addSeat(config)}>Add a player</button>
            {/if}
          </div>
        {/if}
      </fieldset>

      <fieldset class="panel">
        <legend>What is played for</legend>
        <div class="segments" role="group" aria-label="What is played for">
          {#each payoffs as p (p.id)}
            <button
              type="button"
              aria-pressed={payoff(config) === p.id}
              onclick={() => setPayoff(config, p.id)}
            >
              {p.name}
            </button>
          {/each}
        </div>
        {#if config.rake}
          {const rake = $derived(config.rake)}
          <div class="row">
            <NumberInput
              label="Rake"
              unit="%"
              value={rake.percent}
              onchange={(v) => (rake.percent = v ?? 0)}
            />
            <NumberInput
              label="At most"
              optional="no limit"
              value={rake.cap}
              onchange={(v) => (rake.cap = v)}
              hint="In the unit of the stacks"
            />
          </div>
          <label class="check">
            <input type="checkbox" bind:checked={rake.no_flop_no_drop} /> No rake if the hand ends before the flop
          </label>
        {:else if config.icm}
          {const icm = $derived(config.icm)}
          <div class="row wide">
            <TextInput
              label="Prizes, from the first place down"
              value={icm.payouts}
              {...lists}
              onchange={(v) => (icm.payouts = v)}
              placeholder="50, 30, 20"
            />
            <TextInput
              label="Stacks of players who are not in this hand"
              value={icm.others}
              {...lists}
              onchange={(v) => (icm.others = v)}
              placeholder="none"
            />
          </div>
          <div class="label">
            <span>Many more players with about the same stack</span>
            {#each icm.field as group, i (i)}
              <div class="group">
                <NumberInput
                  label="Number of players"
                  quiet
                  whole
                  value={group[0]}
                  onchange={(v) => (group[0] = v ?? 0)}
                  unit="players with"
                />
                <NumberInput
                  label="Their stack"
                  quiet
                  value={group[1]}
                  onchange={(v) => (group[1] = v ?? 1)}
                />
                <button type="button" class="link" onclick={() => icm.field.splice(i, 1)}>Remove</button>
              </div>
            {/each}
            <button type="button" class="button small" onclick={() => icm.field.push([10, 30])}>
              Add a group
            </button>
          </div>
          <label class="check">
            <input
              type="checkbox"
              checked={icm.bounties !== undefined}
              onchange={(e) => (icm.bounties = e.currentTarget.checked ? players.map(() => 10) : undefined)}
            />
            Bounties for knocking players out
          </label>
          {#if icm.bounties}
            <div class="stacks">
              {#each players as name, i (i)}
                <NumberInput
                  label={name}
                  value={icm.bounties[i]}
                  onchange={(v) => icm.bounties && (icm.bounties[i] = v ?? 0)}
                />
              {/each}
            </div>
          {/if}
        {/if}
      </fieldset>

      {#if config.game}
        {const pre = $derived(config.preflop)}
        <fieldset class="panel">
          <legend>Before the flop</legend>
          <div class="row">
            <label class="select">
              Limping
              <select bind:value={() => pre.limp, (v: Limp) => (pre.limp = v)}>
                <option value="none">nobody</option>
                <option value="sb">only the small blind</option>
                <option value="all">everybody</option>
              </select>
            </label>
            <SizesInput label="First raise" value={pre.open} onchange={(v) => (pre.open = v ?? [])} />
            <SizesInput label="3-bet" value={pre['3bet']} onchange={(v) => (pre['3bet'] = v ?? [])} />
            <SizesInput
              label="3-bet out of position"
              otherwise="as in position"
              value={pre['3bet_oop']}
              onchange={(v) => (pre['3bet_oop'] = v)}
            />
            <SizesInput label="4-bet" value={pre['4bet']} onchange={(v) => (pre['4bet'] = v ?? [])} />
            <SizesInput
              label="4-bet out of position"
              otherwise="as in position"
              value={pre['4bet_oop']}
              onchange={(v) => (pre['4bet_oop'] = v)}
            />
            <SizesInput label="5-bet and on" value={pre['5bet']} onchange={(v) => (pre['5bet'] = v ?? [])} />
          </div>
          <p class="muted small">
            Sizes: 2.5bb (big blinds), 3x (times the last bet), 75% (of the pot) or allin; several with
            commas. 3x+1x adds one more bet for every caller.
          </p>
          <details>
            <summary>More about the betting before the flop</summary>
            <div class="stacks top">
              {#each players.slice(0, -1) as name (name)}
                <SizesInput
                  label="First raise, {name}"
                  otherwise={writeSizes(pre.open)}
                  value={pre.open_by_position?.[name]}
                  onchange={(v) => {
                    const { [name]: _, ...rest } = pre.open_by_position ?? {};
                    const next = v ? { ...rest, [name]: v } : rest;
                    pre.open_by_position = Object.keys(next).length > 0 ? next : undefined;
                  }}
                />
              {/each}
            </div>
            <div class="row top">
              <NumberInput
                whole
                label="Players on the flop"
                unit="at most"
                value={pre.max_flop_players}
                onchange={(v) => (pre.max_flop_players = v ?? 2)}
                hint={start === 'preflop' ? '' : 'Each one more multiplies the size of the solve'}
              />
              <NumberInput
                whole
                label="Calls without having bet before"
                unit="raises"
                value={pre.cold_call_raises}
                onchange={(v) => (pre.cold_call_raises = v ?? 0)}
                hint="Allowed up to this many"
              />
              <NumberInput
                label="Raises become all-in from"
                unit="% of the stack"
                value={pre.allin_threshold * 100}
                onchange={(v) => (pre.allin_threshold = (v ?? 50) / 100)}
              />
              <NumberInput
                label="All-in is always possible up to"
                unit="big blinds"
                value={pre.allin_below}
                onchange={(v) => (pre.allin_below = v ?? 0)}
              />
            </div>
          </details>
        </fieldset>
      {/if}

      {#if start !== 'preflop'}
        {const post = $derived(config.postflop)}
        <fieldset class="panel">
          <legend>From the flop on</legend>
          <div class="row">
            <SizesInput label="Bets" value={post.bet} onchange={(v) => (post.bet = v ?? [])} />
            <SizesInput label="Raises" value={post.raise} onchange={(v) => (post.raise = v ?? [])} />
            <SizesInput
              label="Bets into the last aggressor"
              otherwise="as other bets"
              value={post.donk}
              onchange={(v) => (post.donk = v)}
            />
            <NumberInput
              whole
              label="Raises per street"
              unit="at most"
              value={post.max_raises}
              onchange={(v) => (post.max_raises = v ?? 0)}
            />
          </div>
          <p class="muted small">
            Sizes: 75% (of the pot), 3x (times the bet), 10bb, geo (the same share on every street until
            all-in) or allin; “none” for no such bet.
          </p>
          <details>
            <summary>Other sizes for some streets</summary>
            <div class="table">
              <table class="data">
                <thead>
                  <tr>
                    <th scope="col"></th><th scope="col">Bets</th><th scope="col">Raises</th><th scope="col">
                      Into the aggressor
                    </th><th scope="col">Raises at most</th>
                  </tr>
                </thead>
                <tbody>
                  {#each streets.filter( (s) => (s.id === 'multiway' ? players.length > 2 : STREETS.indexOf(s.name) >= first) ) as s (s.id)}
                    <tr>
                      <td>{s.name}</td>
                      <td>
                        <SizesInput
                          quiet
                          label="Bets, {s.name}"
                          otherwise={writeSizes(post.bet)}
                          value={post[s.id].bet}
                          onchange={(v) => setStreet(s.id, { bet: v })}
                        />
                      </td>
                      <td>
                        <SizesInput
                          quiet
                          label="Raises, {s.name}"
                          otherwise={writeSizes(post.raise)}
                          value={post[s.id].raise}
                          onchange={(v) => setStreet(s.id, { raise: v })}
                        />
                      </td>
                      <td>
                        <SizesInput
                          quiet
                          label="Bets into the aggressor, {s.name}"
                          otherwise={post.donk ? writeSizes(post.donk) : 'as other bets'}
                          value={post[s.id].donk}
                          onchange={(v) => setStreet(s.id, { donk: v })}
                        />
                      </td>
                      <td>
                        <NumberInput
                          whole
                          quiet
                          label="Raises at most, {s.name}"
                          optional={String(post.max_raises)}
                          value={post[s.id].max_raises}
                          onchange={(v) => setStreet(s.id, { max_raises: v })}
                        />
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
            <div class="row top">
              <NumberInput
                label="Bets become all-in from"
                unit="% of the stack"
                value={post.allin_threshold * 100}
                onchange={(v) => (post.allin_threshold = (v ?? 67) / 100)}
              />
              <NumberInput
                label="All-in is always possible up to"
                unit="times the pot"
                value={post.allin_spr}
                onchange={(v) => (post.allin_spr = v ?? 0)}
              />
            </div>
          </details>
        </fieldset>
      {/if}

      {#if true}
        {const run = $derived(config.solve)}
        {const loss = $derived(lossUnit(config))}
        <fieldset class="panel">
          <legend>Solver</legend>
          <div class="row">
            <label class="select">
              Engine
              <select bind:value={() => run.engine, (v: Engine) => (run.engine = v)}>
                <option value="auto">chosen automatically</option>
                <option value="exact" disabled={!!config.game || players.length > 2}>exact</option>
                <option value="sampling">sampling</option>
              </select>
            </label>
            {#if exact}
              <NumberInput
                label="Stop when exploitable for"
                unit="% of the pot"
                value={run.target}
                onchange={(v) => (run.target = v ?? 0.3)}
              />
            {:else}
              <NumberInput
                label="Stop when exploitable for"
                unit={loss.unit}
                optional="not checked"
                value={run.sampling_target ? run.sampling_target * loss.rate : undefined}
                onchange={(v) => (run.sampling_target = (v ?? 0) / loss.rate)}
                hint={!run.sampling_target ? 'Checks now and then how good it is, and ends once it is good enough'
                  : players.length > 2 ? 'Half as much takes about four times as long. With three or more players it may never get there'
                  : 'Half as much takes about four times as long'}
              />
            {/if}
            <NumberInput
              label="Time limit"
              unit="minutes"
              optional={exact || run.sampling_target ? 'none' : '5'}
              value={run.time > 0 ? run.time / 60 : undefined}
              onchange={(v) => (run.time = (v ?? 0) * 60)}
              hint={exact ? ''
                : run.sampling_target ? (run.time > 0 ? 'It ends with whichever comes first' : 'It goes on until it is that good, or until you stop it')
                : start === 'preflop' ? 'Half a minute is plenty' : 'Longer is better; it can be continued later'}
            />
          </div>
          <details>
            <summary>More about the solver</summary>
            <div class="row top">
              <NumberInput
                whole
                label="Threads"
                optional="all ({status?.threads ?? ''})"
                value={run.threads || undefined}
                onchange={(v) => (run.threads = v ?? 0)}
              />
              <NumberInput
                label="Memory"
                unit="GB"
                optional="85% of what is free"
                value={run.max_memory || undefined}
                onchange={(v) => (run.max_memory = v ?? 0)}
              />
              <NumberInput
                label="Store a copy every"
                unit="minutes"
                optional="never"
                value={run.checkpoint > 0 ? run.checkpoint / 60 : undefined}
                onchange={(v) => (run.checkpoint = (v ?? 0) * 60)}
              />
              {#if exact}
                <label class="select">
                  Numbers
                  <select
                    bind:value={
                      () => (run.compress === undefined ? '' : String(run.compress)),
                      (v) => (run.compress = v === '' ? undefined : v === 'true')
                    }
                  >
                    <option value="">as the target needs</option>
                    <option value="true">16 bits, half the memory</option>
                    <option value="false">32 bits</option>
                  </select>
                </label>
              {:else}
                {#each ['flop', 'turn', 'river'] as const as street, i (street)}
                  {#if i + 1 > first && start !== 'preflop'}
                    <NumberInput
                      whole
                      label="Groups of hands on the {street}"
                      optional={config.game ? ['1024', '512', '256'][i] : '512'}
                      value={config.abstraction[street]}
                      onchange={(v) => (config.abstraction[street] = v)}
                    />
                  {/if}
                {/each}
              {/if}
            </div>
          </details>
        </fieldset>
      {/if}
    </form>

    <aside class="panel">
      <h2>{checked?.title ?? 'New solve'}</h2>
      {#if problem}
        <p class="problem" role="alert">{problem}</p>
      {:else if forecast}
        <div class={{ old: checking }}>
          <dl>
            <div>
              <dt>Engine</dt>
              <dd>{capital(forecast.engine)}</dd>
            </div>
            {#each forecast.decisions as n, street (street)}
              {#if n > 0}<div>
                  <dt>Decisions, {STREETS[street].toLowerCase()}</dt>
                  <dd class="nums">{count(n)}</dd>
                </div>{/if}
            {/each}
            <div>
              <dt>Memory</dt>
              <dd class="nums">
                {bytes(forecast.table_bytes)}{forecast.limit_bytes
                  ? ` of ${bytes(forecast.limit_bytes)}`
                  : ''}
              </dd>
            </div>
          </dl>
          {#if share !== null}
            <div
              class="meter"
              role="meter"
              aria-label="Memory needed"
              aria-valuemin="0"
              aria-valuemax="1"
              aria-valuenow={Math.min(share, 1)}
            >
              <span class={{ over: !forecast.fits }} style:width="{Math.min(share, 1) * 100}%"></span>
            </div>
          {/if}
          {#if !forecast.fits}
            <p class="problem">
              This does not fit in memory. Take away bet sizes or raises{config.game
                ? ', or allow fewer players on the flop'
                : ''}.
            </p>
          {/if}
          {#each forecast.notes as note (note)}<p class="muted small">{capital(note)}.</p>{/each}
        </div>
      {:else}
        <p class="muted">Working out the size…</p>
      {/if}

      <div class="name">
        <span class="muted">Saved as</span>
        <b>{free}</b>
        {#if free !== name}<small class="muted">There is a solve with this name already.</small>{/if}
      </div>
      <label class="check">
        <input type="checkbox" bind:checked={draft.current.compact} />
        <span>
          Keep only the strategies at the end<br /><small class="muted">
            A much smaller file, but the solve cannot be continued
          </small>
        </span>
      </label>
      <button
        type="button"
        class="button strong"
        disabled={starting || !!problem || !forecast?.fits}
        onclick={launch}
      >
        {starting ? 'Starting…' : queue > 0 ? 'Add to the queue' : 'Start solving'}
      </button>
      {#if refusal}<p class="problem" role="alert">{refusal}</p>{/if}

      <details>
        <summary>As a file</summary>
        {#if toml === null}
          <pre>{checked?.toml ?? ''}</pre>
          <button
            type="button"
            class="button small"
            onclick={() => ((toml = checked?.toml ?? ''), (tomlProblem = ''))}
          >
            Edit or paste
          </button>
        {:else}
          <textarea rows="18" spellcheck="false" aria-label="Settings as text" bind:value={toml}></textarea>
          {#if tomlProblem}<p class="problem" role="alert">{tomlProblem}</p>{/if}
          <div class="examples">
            <button type="button" class="button small" onclick={applyToml}>Use this</button>
            <button type="button" class="button small" onclick={() => (toml = null)}>Cancel</button>
          </div>
        {/if}
      </details>
    </aside>
  </div>
{:else if problem}
  <p class="problem" role="alert">{problem}</p>
{/if}

<style>
  .page {
    display: grid;
    grid-template-columns: minmax(0, 860px) minmax(280px, 340px);
    gap: 16px;
    align-items: start;
    justify-content: center;
  }

  .settings {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
    min-width: 0;
  }

  fieldset {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
    min-width: 0;
    padding: 14px 16px 16px;
    border: 1px solid var(--line);
  }

  legend {
    float: left;
    width: 100%;
    padding: 0;
    font-size: 15px;
    font-weight: 650;
  }

  .examples {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .own {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .own input {
    flex: 0 1 180px;
    min-height: 26px;
  }

  .pair {
    display: inline-flex;
  }

  .pair .button:first-child {
    border-radius: var(--radius) 0 0 var(--radius);
  }

  .pair .button:last-child {
    border-left: 0;
    border-radius: 0 var(--radius) var(--radius) 0;
  }

  .segments {
    justify-self: start;
  }

  .row {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(178px, 1fr));
    gap: 14px 16px;
  }

  .row.wide {
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
  }

  .stacks {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(84px, 1fr));
    gap: 10px;
  }

  details .stacks {
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
  }

  .top {
    margin-top: 12px;
  }

  .label {
    display: grid;
    justify-items: start;
    gap: 7px;
  }

  .label > .stacks,
  .seats {
    width: 100%;
  }

  .seats {
    display: grid;
    gap: 12px;
  }

  .seat {
    display: grid;
    gap: 8px;
    padding: 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }

  .who {
    display: grid;
    grid-template-columns: 110px 170px 1fr;
    align-items: center;
    gap: 10px;
  }

  .who .link {
    justify-self: end;
  }

  .group {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .select {
    display: grid;
    align-content: start;
    gap: 4px;
  }

  .small {
    font-size: 13px;
  }

  summary {
    color: var(--muted);
    cursor: pointer;
  }

  summary:hover {
    color: var(--text);
  }

  .table {
    /* Hidden labels in it would make the page wider otherwise. */
    position: relative;
    overflow-x: auto;
  }

  .table td {
    min-width: 110px;
    padding: 5px 6px;
    border: 0;
    text-align: left;
  }

  .table th {
    padding-inline: 6px;
    text-align: left;
  }

  aside {
    position: sticky;
    top: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    /* As high as what it scrolls in: see .body of SolveDialog. */
    max-height: calc(100cqh - 32px);
    padding: 16px;
    overflow-y: auto;
  }

  .old {
    opacity: 0.55;
  }

  dl {
    display: grid;
    gap: 5px;
  }

  dl div {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }

  dt {
    color: var(--muted);
  }

  .meter {
    height: 6px;
    margin: 8px 0;
    overflow: hidden;
    border-radius: 3px;
    background: var(--line);
  }

  .meter span {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--strong);
  }

  .meter .over {
    background: var(--bad);
  }

  .name {
    display: grid;
    gap: 4px;
    overflow-wrap: anywhere;
  }

  pre,
  aside textarea {
    max-height: 360px;
    margin: 8px 0;
    padding: 10px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--field);
    font:
      12px/1.5 ui-monospace,
      Consolas,
      monospace;
  }

  @container (max-width: 860px) {
    .page {
      grid-template-columns: minmax(0, 1fr);
    }

    aside {
      position: static;
      max-height: none;
    }

    .who {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
