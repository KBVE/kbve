export function vtName(
	kind: string,
	key: string,
): { viewTransitionName: string } {
	return {
		viewTransitionName: `${kind}-${key.replace(/[^A-Za-z0-9_-]/g, '_')}`,
	};
}
