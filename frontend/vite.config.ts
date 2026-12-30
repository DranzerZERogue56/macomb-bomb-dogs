import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig, loadEnv } from 'vite';

export default defineConfig(({ command, mode }) => {
	const api = loadEnv(mode, '.', 'VITE_').VITE_API_URL;
	// A real build without this would send logins to the visitor's own computer.
	if (command === 'build' && mode === 'production' && !api) {
		throw new Error('Set VITE_API_URL to the address of the server before building.');
	}
	const server = new URL(api ?? 'http://localhost:8080').origin;
	return {
	plugins: [
		sveltekit({
			compilerOptions: {
				// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
				runes: ({ filename }) =>
					filename.split(/[/\\]/).includes('node_modules') ? undefined : true
			},
			// What the pages may load (design U9). Scripts built into the page are
			// listed by fingerprint; nothing else may run.
			csp: {
				mode: 'hash',
				directives: {
					'default-src': ['self'],
					'script-src': ['self'],
					'style-src': ['self', 'unsafe-inline'],
					'img-src': ['self', 'data:', 'blob:', 'https://i.ytimg.com', server as `${string}.${string}`],
					'font-src': ['self', 'data:'],
					'connect-src': ['self', server as `${string}.${string}`],
					'frame-src': ['https://www.youtube-nocookie.com'],
					'object-src': ['none'],
					'base-uri': ['self'],
					'form-action': ['self']
				}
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
	};
});
