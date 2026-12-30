// See https://svelte.dev/docs/kit/types#app.d.ts
declare global {
	namespace App {
		// Shallow-routing state: lets the phone back gesture close open menus.
		interface PageState {
			menuOpen?: boolean;
		}
	}
}

export {};
