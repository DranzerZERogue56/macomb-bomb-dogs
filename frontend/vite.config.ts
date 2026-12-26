import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// Static pages for Cloudflare Pages. 404.html shows our "on its way" page.
			adapter: adapter({ fallback: '404.html' }),
			prerender: {
				// Pages like /schedule and /shop don't exist yet; don't fail the build over them.
				handleHttpError: ({ status, path, message }) => {
					if (status === 404) return;
					throw new Error(`${path}: ${message}`);
				}
			}
		})
	]
});
