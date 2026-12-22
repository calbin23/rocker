<!-- Something that has to be dealt with before going on. -->
<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    onclose: () => void;
    children: Snippet;
    width?: number;
  }

  let { title, onclose, children, width = 440 }: Props = $props();
  let dialog: HTMLDialogElement;

  $effect(() => {
    dialog.showModal();
    return () => dialog.close();
  });

  // Closing by pressing outside only counts if the press began there as well.
  let outside = false;
</script>

<dialog
  bind:this={dialog}
  style:width="min({width}px, calc(100vw - 24px))"
  aria-label={title}
  oncancel={(e) => {
    e.preventDefault();
    onclose();
  }}
  onpointerdown={(e) => (outside = e.target === dialog)}
  onclick={(e) => outside && e.target === dialog && onclose()}
>
  <div class="content">
    <div class="head">
      <h2>{title}</h2>
      <button class="button small" onclick={onclose}>Close</button>
    </div>
    {@render children()}
  </div>
</dialog>

<style>
  dialog {
    padding: 0;
    border: 1px solid var(--line-strong);
    border-radius: 10px;
    background: var(--panel);
    color: var(--text);
    box-shadow: var(--shadow);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 50%);
  }

  .content {
    display: grid;
    gap: 14px;
    padding: 16px;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
</style>
