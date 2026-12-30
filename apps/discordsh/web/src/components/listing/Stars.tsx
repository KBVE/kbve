export function Stars({ value, size }: { value: number; size?: 'sm' }) {
	const full = Math.round(value);
	return (
		<span
			className={`dsl-stars ${size === 'sm' ? 'dsl-stars-sm' : ''}`}
			role="img"
			aria-label={`${value.toFixed(1).replace(/\.0$/, '')} out of 5`}>
			{[1, 2, 3, 4, 5].map((n) => (
				<span
					key={n}
					className={n <= full ? 'dsl-star-on' : 'dsl-star-off'}>
					★
				</span>
			))}
		</span>
	);
}

/** https only: API data never becomes a javascript: or http: link. */
export function httpsUrl(url: string | null | undefined): string | null {
	if (!url) return null;
	try {
		const u = new URL(url);
		return u.protocol === 'https:' ? u.href : null;
	} catch {
		return null;
	}
}

export async function copyText(text: string): Promise<boolean> {
	try {
		await navigator.clipboard.writeText(text);
		return true;
	} catch {
		return false;
	}
}
