// Whether someone is logged in, shared by the header and the home page.
// A saved hint shows the right buttons at once; loadMe() then confirms it.

export const session = $state({ signedIn: false });

export function setSignedIn(value: boolean): void {
	session.signedIn = value;
	try {
		localStorage.setItem('lba:signed-in', value ? '1' : '0');
	} catch {
		// Private mode: the hint is only a speed-up.
	}
}

export function readHint(): void {
	try {
		session.signedIn = localStorage.getItem('lba:signed-in') === '1';
	} catch {
		session.signedIn = false;
	}
}
