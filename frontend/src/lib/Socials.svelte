<script lang="ts">
	// The "Socials" box beside the LBA box on the home page. Links come from
	// links.ts; empty ones show as "soon" until Ben sends them.
	import { leagueEmail, safeUrl, socials } from '#lib/links.ts';

	const icons: Record<string, string> = {
		YouTube: 'M21.6 7.2a2.5 2.5 0 0 0-1.8-1.8C18.2 5 12 5 12 5s-6.2 0-7.8.4A2.5 2.5 0 0 0 2.4 7.2 26 26 0 0 0 2 12a26 26 0 0 0 .4 4.8 2.5 2.5 0 0 0 1.8 1.8c1.6.4 7.8.4 7.8.4s6.2 0 7.8-.4a2.5 2.5 0 0 0 1.8-1.8A26 26 0 0 0 22 12a26 26 0 0 0-.4-4.8ZM10 15V9l5.2 3L10 15Z',
		Instagram: 'M12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10Zm0 8.2a3.2 3.2 0 1 1 0-6.4 3.2 3.2 0 0 1 0 6.4ZM17.3 5.5a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4ZM12 2c-2.7 0-3 0-4.1.1C4.3 2.2 2.2 4.3 2.1 7.9 2 9 2 9.3 2 12s0 3 .1 4.1c.1 3.6 2.2 5.7 5.8 5.8 1.1.1 1.4.1 4.1.1s3 0 4.1-.1c3.6-.1 5.7-2.2 5.8-5.8.1-1.1.1-1.4.1-4.1s0-3-.1-4.1c-.1-3.6-2.2-5.7-5.8-5.8C15 2 14.7 2 12 2Zm0 1.8c2.7 0 3 0 4 .1 2.6.1 3.9 1.4 4 4 .1 1 .1 1.4.1 4.1s0 3-.1 4c-.1 2.7-1.4 4-4 4.1-1 .1-1.3.1-4 .1s-3 0-4-.1c-2.7-.1-3.9-1.4-4-4.1-.1-1-.1-1.3-.1-4s0-3 .1-4.1c.1-2.6 1.3-3.9 4-4 1-.1 1.3-.1 4-.1Z',
		TikTok: 'M16.6 2h-3.3v13.2a2.9 2.9 0 1 1-2.9-2.9c.3 0 .6 0 .9.1V9a6.3 6.3 0 1 0 5.3 6.2V8.6a7.9 7.9 0 0 0 4.4 1.4V6.7a4.5 4.5 0 0 1-4.4-4.7Z',
		Facebook: 'M14 8.5V6.8c0-.8.2-1.3 1.4-1.3H17V2.3A22 22 0 0 0 14.6 2C12.2 2 10.6 3.5 10.6 6.2v2.3H8V12h2.6v10H14V12h2.6l.4-3.5h-3Z',
		Email: 'M3 5h18a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1Zm9 7.2L4 7.4V17h16V7.4l-8 4.8ZM5.2 7 12 11l6.8-4H5.2Z'
	};
	const links = [
		...socials.map((s) => ({ name: s.name, href: safeUrl(s.url), external: true })),
		{ name: 'Email', href: /^[^\s@]+@[^\s@]+\.[a-z]{2,}$/i.test(leagueEmail) ? `mailto:${leagueEmail}` : '', external: false }
	];
</script>

<aside class="socials glass" aria-labelledby="socials-heading">
	<h2 id="socials-heading">Socials</h2>
	<ul>
		{#each links as l (l.name)}
			<li>
				{#if l.href}
					<a class="soc" href={l.href} target={l.external ? '_blank' : undefined} rel={l.external ? 'noopener noreferrer' : undefined}>
						<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><path fill="currentColor" d={icons[l.name] ?? icons.Email} /></svg>
						<span>{l.name}</span>
					</a>
				{:else}
					<span class="soc soon">
						<svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><path fill="currentColor" d={icons[l.name] ?? icons.Email} /></svg>
						<span>{l.name}</span>
						<small>soon</small>
					</span>
				{/if}
			</li>
		{/each}
	</ul>
</aside>

<style>
	.socials {
		border-radius: var(--radius-panel);
		padding: var(--space-5);
		display: grid;
		align-content: start;
		gap: var(--space-3);
	}
	h2 {
		font-size: var(--step-1);
		color: var(--gold);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(9rem, 1fr));
		gap: var(--space-2);
	}
	.soc {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 44px;
		padding: 0 var(--space-3);
		border-radius: 10px;
		border: 1px solid rgb(220 160 78 / 0.55);
		background: rgb(20 16 12 / 0.7);
		color: var(--gold);
		font-weight: 700;
		text-decoration: none;
	}
	a.soc:hover,
	a.soc:focus-visible {
		filter: brightness(1.2);
	}
	.soon {
		border-style: dashed;
		color: var(--muted);
		font-weight: 600;
	}
	.soon small {
		margin-left: auto;
		font-size: var(--step--1);
	}
</style>
