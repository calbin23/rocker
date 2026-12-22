<!-- Something that is typed as text and means something else, such as a list of bet sizes. -->
<script lang="ts" generics="T">
  interface Props {
    label: string;
    value: T;
    /** Null if the text makes no sense. */
    read: (text: string) => T | null;
    write: (value: T) => string;
    onchange: (value: T) => void;
    placeholder?: string;
    hint?: string;
    quiet?: boolean;
  }

  let { label, value, read, write, onchange, placeholder = '', hint = '', quiet = false }: Props = $props();

  const id = $props.id();
  let text = $state('');
  let bad = $state(false);
  let last: string | null = null;

  // Follow changes from outside, but leave alone how something was typed.
  $effect(() => {
    const now = write(value);
    if (now !== last) {
      text = now;
      last = now;
      bad = false;
    }
  });

  function type(event: Event) {
    text = (event.currentTarget as HTMLInputElement).value;
    const v = read(text);
    bad = v === null;
    if (v === null) return;
    last = write(v);
    onchange(v);
  }
</script>

<div class="field">
  <label for={id} class={{ hidden: quiet }}>{label}</label>
  <input
    {id}
    type="text"
    autocomplete="off"
    spellcheck="false"
    value={text}
    {placeholder}
    aria-invalid={bad}
    oninput={type}
  />
  {#if hint}<small class="muted">{hint}</small>{/if}
</div>

<style>
  .field {
    display: grid;
    align-content: start;
    gap: 4px;
    min-width: 0;
  }
</style>
