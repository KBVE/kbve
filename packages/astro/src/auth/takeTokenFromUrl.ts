export function takeTokenFromUrl(url: URL, params: Record<string, string>): boolean {
	if (params['access_token'])
		window.history.replaceState(window.history.state, '', url.pathname + url.search);
	return Boolean(
		params['access_token'] ||
			params['error'] ||
			params['error_description'] ||
			params['error_code'],
	);
}
