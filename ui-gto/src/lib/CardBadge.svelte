<script lang="ts">
  import { SUIT_SYMBOL, type Suit } from './poker';
  let { card, size = 'md' }: { card: string; size?: 'lg' | 'md' | 'sm' } = $props();
  const rank = $derived(card[0] === 'T' ? '10' : card[0]);
  const suit = $derived(card[1] as Suit);
</script>

<span class="card {size} s-{suit}">{rank}<span class="suit">{SUIT_SYMBOL[suit]}</span></span>

<style>
  .card {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 1px;
    font-weight: 700;
    color: #fff;
    border-radius: 4px;
    line-height: 1;
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.12);
  }
  .lg { min-width: 38px; height: 46px; padding: 0 5px; font-size: 20px; border-radius: 5px; }
  .md { min-width: 26px; height: 30px; padding: 0 4px; font-size: 14px; }
  .sm { min-width: 20px; height: 20px; padding: 0 3px; font-size: 11px; border-radius: 3px; }
  .suit { font-size: 0.85em; }
  .s-s { background: var(--suit-s); }
  .s-h { background: var(--suit-h); }
  .s-d { background: var(--suit-d); }
  .s-c { background: var(--suit-c); }
</style>
