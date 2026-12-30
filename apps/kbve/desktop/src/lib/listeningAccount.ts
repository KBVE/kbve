const KEY = 'kbve-desktop.amy-listens-for';

/** The KBVE account Amy may start listening for by herself, across app runs. */
export function listeningAccount(): string | null {
	try {
		return localStorage.getItem(KEY);
	} catch {
		return null;
	}
}

export function setListeningAccount(id: string): void {
	try {
		localStorage.setItem(KEY, id);
	} catch {
		/* unsaved: listening then waits for a press */
	}
}
