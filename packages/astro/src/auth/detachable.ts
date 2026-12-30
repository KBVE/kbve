interface SessionStorage {
	getItem(key: string): string | null | Promise<string | null>;
	setItem(key: string, value: string): void | Promise<void>;
	removeItem(key: string): void | Promise<void>;
}

/**
 * Storage for a client a sign-out may abandon: once detached, a late answer
 * cannot write its old session back or delete the next one.
 */
export function detachable(inner: SessionStorage) {
	let attached = true;
	return {
		detach: () => {
			attached = false;
		},
		storage: {
			getItem: async (key: string) => (attached ? inner.getItem(key) : null),
			setItem: async (key: string, value: string) => {
				if (attached) await inner.setItem(key, value);
			},
			removeItem: async (key: string) => {
				if (attached) await inner.removeItem(key);
			},
		},
	};
}
