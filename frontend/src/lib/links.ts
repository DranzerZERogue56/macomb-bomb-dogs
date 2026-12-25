// The league's social pages and gyms, shown on the Contact page.
// Ben will send the real links; until then empty entries show "coming soon".
// Only https:// links are shown, so a typo can't turn into a broken or unsafe link.

export type Social = { name: string; url: string };
export type Gym = { name: string; address: string; mapUrl: string };

export const socials: Social[] = [
	{ name: 'Facebook', url: '' },
	{ name: 'Instagram', url: '' },
	{ name: 'YouTube', url: '' },
	{ name: 'TikTok', url: '' }
];

export const gyms: Gym[] = [];

export const leagueEmail = '';

export const safeUrl = (u: string) => (/^https:\/\/[^\s]+$/.test(u) ? u : '');
