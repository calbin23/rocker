<!-- A number with a label. Empty means that there is none, where that is allowed. -->
<script lang="ts">
  import { untrack } from 'svelte';

  interface Props {
    label: string;
    value: number | undefined;
    onchange: (value: number | undefined) => void;
    unit?: string;
    hint?: string;
    /** Whether nothing may be entered, and what that means. */
    optional?: string;
    /** Do not show the label, only tell it to those who cannot see. */
    quiet?: boolean;
    whole?: boolean;
  }

  let {
    label,
    value,
    onchange,
    unit = '',
    hint = '',
    optional,
    quiet = false,
    whole = false,
  }: Props = $props();

  const id = $props.id();
  const write = (v: number | undefined) => (v === undefined ? '' : String(Number(v.toPrecision(12))));
  let text = $state('');
  let bad = $state(false);

  function read(input: string): number | undefined | null {
    const t = input.trim().replace(',', '.');
    if (t === '') return optional !== undefined ? undefined : null;
    const n = Number(t);
    return Number.isFinite(n) && n >= 0 && (!whole || Number.isInteger(n)) ? n : null;
  }

  /** Whether what is typed says this already. 0 can stand for nothing, and other units need rounding. */
  function says(now: number | undefined): boolean {
    const typed = read(text);
    if (now === undefined || typed === undefined || typed === null) return typed === now || (now === undefined && typed === 0);
    return Math.abs(typed - now) <= 1e-9 * now;
  }

  // Follow changes from outside, but leave alone what is being typed: "2." is 2 already, and
  // nothing at all is on the way to another number.
  $effect(() => {
    const now = value;
    untrack(() => {
      if (says(now)) return;
      text = write(now);
      bad = false;
    });
  });

  function type(event: Event) {
    text = (event.currentTarget as HTMLInputElement).value;
    const v = read(text);
    bad = v === null;
    if (v !== null) onchange(v);
  }
</script>

<div class="field">
  <label for={id} class={{ hidden: quiet }}>{label}</label>
  <span class="input">
    <input
      {id}
      type="text"
      inputmode="decimal"
      autocomplete="off"
      value={text}
      placeholder={optional}
      aria-invalid={bad}
      oninput={type}
      onblur={() => bad && ((text = write(value)), (bad = false))}
    />
    {#if unit}<span class="muted unit">{unit}</span>{/if}
  </span>
  {#if hint}<small class="muted">{hint}</small>{/if}
</div>

<style>
  .field {
    display: grid;
    align-content: start;
    gap: 4px;
    min-width: 0;
  }

  .input {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  input {
    flex: 1;
    min-width: 44px;
    max-width: 130px;
  }

  .unit {
    font-size: 13px;
    white-space: nowrap;
  }
</style>
