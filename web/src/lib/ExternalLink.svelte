<script lang="ts">
  import { safeHttpUrl } from './safeUrl';

  let { url, label }: { url: unknown; label: string } = $props();
  const href = $derived(safeHttpUrl(url));
</script>

{#if href}
  <a class="external-link" href={href} target="_blank" rel="noopener noreferrer" data-gamepad-focusable>
    {label}
  </a>
{:else}
  <span class="unsafe-link" data-testid="unsafe-link">{label} link unavailable</span>
{/if}
