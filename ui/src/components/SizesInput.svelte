<!-- A list of bet sizes. -->
<script lang="ts">
  import { readSizes, writeSizes } from '../lib/setup';
  import TextInput from './TextInput.svelte';

  interface Props {
    label: string;
    value: string[] | undefined;
    onchange: (value: string[] | undefined) => void;
    /** What nothing at all means, if it may be left out. */
    otherwise?: string;
    hint?: string;
    quiet?: boolean;
  }

  let { label, value, onchange, otherwise, hint = '', quiet = false }: Props = $props();
</script>

<TextInput
  {label}
  {value}
  {hint}
  {quiet}
  {onchange}
  placeholder={otherwise ?? 'none'}
  read={(text) => readSizes(text, otherwise !== undefined)}
  write={(sizes) => (sizes?.length === 0 && otherwise === undefined ? '' : writeSizes(sizes))}
/>
