/**
 * League branding in one place.
 *
 * To use the real logo:
 *   1. Put the file in `frontend/static/brand/` (SVG or a PNG with a see-through background works best).
 *   2. Set `logo` below to its path, e.g. '/brand/lba-logo.svg'.
 * Until then (`null`), the gold "LBA" lettering is shown instead.
 */
export const brand = {
	name: 'Liberty Basketball Association',
	short: 'LBA',
	logo: '/brand/lba-logo.webp' as string | null,
	/** Smaller copy for the top bar (optional; falls back to `logo`). */
	logoSmall: '/brand/lba-logo-small.webp' as string | null
};
