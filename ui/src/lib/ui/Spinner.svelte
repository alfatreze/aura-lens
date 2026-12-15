<script lang="ts">
  interface Props {
    size?: number;
  }

  let { size = 14 }: Props = $props();
</script>

<svg
  class="ds-spinner"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  aria-hidden="true"
>
  <circle
    cx="12"
    cy="12"
    r="9"
    stroke="currentColor"
    stroke-opacity="0.24"
    stroke-width="3"
  />
  <path
    d="M21 12a9 9 0 0 0-9-9"
    stroke="currentColor"
    stroke-width="3"
    stroke-linecap="round"
  />
</svg>

<style>
  .ds-spinner {
    flex-shrink: 0;
    display: inline-block;
    animation: ds-spin 750ms linear infinite;
  }

  @keyframes ds-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ds-spinner {
      animation: ds-pulse 1.4s ease-in-out infinite;
    }

    @keyframes ds-pulse {
      0%,
      100% {
        opacity: 1;
      }
      50% {
        opacity: 0.4;
      }
    }
  }
</style>
