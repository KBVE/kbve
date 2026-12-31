export const ADULT_KEY = 'sd_adult';
const YEAR = 60 * 60 * 24 * 365;

export function adultCookie(secure: boolean): string {
	return `${ADULT_KEY}=1; Max-Age=${YEAR}; Path=/; SameSite=Lax${secure ? '; Secure' : ''}`;
}

/** Keeps the answer wherever the browser allows, and says whether it can be read back. */
export function confirmAdult(): boolean {
	let kept = false;
	try {
		document.cookie = adultCookie(location.protocol === 'https:');
		kept = document.cookie.split('; ').includes(`${ADULT_KEY}=1`);
	} catch {}
	try {
		localStorage.setItem(ADULT_KEY, '1');
		kept ||= localStorage.getItem(ADULT_KEY) === '1';
	} catch {}
	return kept;
}

/** Inline in the head: a stylesheet that fails to load must not open the site. */
export const ADULT_STYLE =
	'html:not(.adult) body > :not(.gate), html.adult .gate, html:not(.js) .needs-js { display: none !important; }';

/** Runs in the head, so a confirmed visitor never sees the question flash by. */
export const ADULT_HEAD = `(function () {
	var root = document.documentElement, yes = false;
	root.classList.add('js');
	try { yes = document.cookie.split('; ').indexOf('${ADULT_KEY}=1') >= 0; } catch (e) {}
	try { yes = yes || localStorage.getItem('${ADULT_KEY}') === '1'; } catch (e) {}
	if (yes) root.classList.add('adult');
})();`;
