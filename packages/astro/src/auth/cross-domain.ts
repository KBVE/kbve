const COOKIE_NAME = 'kbve_auth_token';
const COOKIE_DOMAIN = '.kbve.com';
const COOKIE_MAX_AGE = 3600;

export function setSharedToken(accessToken: string): void {
	if (typeof document === 'undefined') return;

	const isLocalhost = window.location.hostname === 'localhost';
	const domain = isLocalhost ? '' : `; Domain=${COOKIE_DOMAIN}`;
	const secure = isLocalhost ? '' : '; Secure';

	document.cookie = [
		`${COOKIE_NAME}=${encodeURIComponent(accessToken)}`,
		`Path=/`,
		`Max-Age=${COOKIE_MAX_AGE}`,
		`SameSite=Lax`,
		secure,
		domain,
	]
		.filter(Boolean)
		.join('; ');
}

export function getSharedToken(): string | null {
	if (typeof document === 'undefined') return null;

	const match = document.cookie
		.split('; ')
		.find((c) => c.startsWith(`${COOKIE_NAME}=`));

	if (!match) return null;

	const value = decodeURIComponent(match.split('=')[1]);
	return value || null;
}

export function clearSharedToken(): void {
	if (typeof document === 'undefined') return;

	const isLocalhost = window.location.hostname === 'localhost';
	const domain = isLocalhost ? '' : `; Domain=${COOKIE_DOMAIN}`;

	document.cookie = [`${COOKIE_NAME}=`, `Path=/`, `Max-Age=0`, domain]
		.filter(Boolean)
		.join('; ');
}
