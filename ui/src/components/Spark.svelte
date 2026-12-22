<!-- A small line without axes, to go with a number. -->
<script lang="ts">
  let { values, label }: { values: number[]; label: string } = $props();

  const [WIDTH, HEIGHT] = [120, 26];
  const line = $derived.by(() => {
    // Early values are wild; the scale fits what came after the first few.
    const later = values.slice(Math.min(3, Math.floor(values.length / 4)));
    const [low, high] = [Math.min(...later), Math.max(...later)];
    const spread = Math.max(high - low, 1e-9);
    const y = (v: number) => 3 + (1 - Math.min(Math.max((v - low) / spread, -0.1), 1.1)) * (HEIGHT - 6);
    return values
      .map((v, i) => `${((i / (values.length - 1)) * WIDTH).toFixed(1)},${y(v).toFixed(1)}`)
      .join(' ');
  });
</script>

{#if values.length > 7}
  <svg viewBox="0 0 {WIDTH} {HEIGHT}" width={WIDTH} height={HEIGHT} role="img" aria-label={label}>
    <polyline points={line} />
  </svg>
{/if}

<style>
  svg {
    display: block;
    margin-left: auto;
  }

  polyline {
    fill: none;
    stroke: var(--muted);
    stroke-linejoin: round;
    stroke-width: 1.5;
  }
</style>
