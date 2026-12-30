/** A view-transition-name shared by a record's card and its page, so the router morphs one into the other. */
export function vtName(
	kind: string,
	key: string,
): { viewTransitionName: string } {
	return {
		viewTransitionName: `${kind}-${key.replace(/[^A-Za-z0-9_-]/g, '_')}`,
	};
}
