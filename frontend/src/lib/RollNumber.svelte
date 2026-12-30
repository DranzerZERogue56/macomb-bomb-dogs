<script lang="ts">
	// A score that rolls up with a gold flash when it changes (not on first
	// show). Reduce motion turns the movement off (app.css).
	let { value }: { value: number } = $props();
	let first = $state(true);
	let seen: number | null = null;
	$effect(() => {
		if (seen !== null && seen !== value) first = false;
		seen = value;
	});
</script>

<span class="roll">
	{#key value}
		<span class={{ moved: !first }}>{value}</span>
	{/key}
</span>

<style>
	.roll {
		display: inline-block;
		overflow: hidden;
		vertical-align: bottom;
	}
	.roll span {
		display: inline-block;
	}
	.moved {
		animation:
			roll-in 380ms cubic-bezier(0.2, 0.8, 0.2, 1),
			flash 1.2s ease-out;
	}
	@keyframes roll-in {
		from {
			transform: translateY(70%);
			opacity: 0;
		}
		to {
			transform: none;
			opacity: 1;
		}
	}
	@keyframes flash {
		0%,
		30% {
			color: var(--gold);
			text-shadow: 0 0 18px rgb(220 160 78 / 0.7);
		}
		100% {
			color: inherit;
			text-shadow: none;
		}
	}
</style>
