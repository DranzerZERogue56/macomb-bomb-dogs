<!--
	Preview of the loading (skeleton) state of the home page.
	Not linked anywhere; for design review only.
-->
<script lang="ts">
	import NextGame from '#lib/NextGame.svelte';
	import TeamList from '#lib/TeamList.svelte';
</script>

<svelte:head>
	<title>Loading preview | LBA</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<section class="explore" aria-label="League (loading)">
	<NextGame loading />
	<TeamList loading />
	<div class="guest" aria-hidden="true">
		{#each [1, 2, 3, 4] as i (i)}
			<div class="panel glass tile">
				<span class="skeleton" style:width="55%" style:height="1.2rem"></span>
				<span class="skeleton" style:width="80%" style:height="0.9rem"></span>
			</div>
		{/each}
	</div>
</section>

<style>
	.explore {
		display: grid;
		gap: 1rem;
		margin-top: 2rem;
	}
	@media (min-width: 48rem) {
		.explore {
			grid-template-columns: 3fr 2fr;
		}
		.guest {
			grid-column: 1 / -1;
		}
	}
	.guest {
		display: grid;
		gap: 0.75rem;
	}
	@media (min-width: 34rem) {
		.guest {
			grid-template-columns: repeat(2, 1fr);
		}
	}
	@media (min-width: 64rem) {
		.guest {
			grid-template-columns: repeat(4, 1fr);
		}
	}
	.tile {
		display: grid;
		gap: 0.6rem;
		border-radius: 14px;
		padding: 1.25rem;
	}
</style>
