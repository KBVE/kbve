export interface ReplyTo {
	id: string;
	author: string;
}

/** An unposted reply to a thread, kept across a sign-in or a reload. */
export function replyDraft(slug: string) {
	const bodyKey = `forum:reply:${slug}`;
	const toKey = `${bodyKey}:to`;
	const clear = () => {
		try {
			localStorage.removeItem(bodyKey);
			localStorage.removeItem(toKey);
		} catch {
			/* storage blocked */
		}
	};
	return {
		clear,
		read(): { body: string; to: ReplyTo | null } {
			try {
				const body = localStorage.getItem(bodyKey) ?? '';
				const to = JSON.parse(localStorage.getItem(toKey) ?? 'null') as ReplyTo | null;
				return { body, to: body && to?.id ? to : null };
			} catch {
				/* storage blocked: the draft lives only in the page */
				return { body: '', to: null };
			}
		},
		write(body: string, to: ReplyTo | null) {
			if (!body.trim()) return clear();
			try {
				// First, so a body never outlives a failed write of whom it answers.
				if (to) localStorage.setItem(toKey, JSON.stringify(to));
				else localStorage.removeItem(toKey);
				localStorage.setItem(bodyKey, body);
			} catch {
				/* storage blocked */
			}
		},
	};
}

/** An unsaved edit of a comment, dropped once the comment is no longer what it was made from. */
export function editDraft(id: string, current: string) {
	const key = `forum:edit:${id}`;
	const clear = () => {
		try {
			localStorage.removeItem(key);
		} catch {
			/* storage blocked */
		}
	};
	return {
		clear,
		read(): string | null {
			try {
				const held = JSON.parse(localStorage.getItem(key) ?? 'null') as {
					from: string;
					body: string;
				} | null;
				return held && held.from === current && held.body !== current ? held.body : null;
			} catch {
				return null;
			}
		},
		write(body: string) {
			if (!body.trim() || body === current) return clear();
			try {
				localStorage.setItem(key, JSON.stringify({ from: current, body }));
			} catch {
				/* storage blocked */
			}
		},
	};
}

/** Whom the reply form answers: a comment, or the thread itself. */
export function replyTarget(form: HTMLElement) {
	const label = form.querySelector<HTMLElement>('[data-reply-to]')!;
	const link = form.querySelector<HTMLAnchorElement>('[data-reply-to-link]')!;
	const cancel = form.querySelector<HTMLElement>('[data-reply-cancel]')!;
	const home = document.createComment('reply');
	form.before(home);
	let to: ReplyTo | null = null;
	return {
		get to() {
			return to;
		},
		/** A comment that is on another page of replies is answered from the foot of this one. */
		aim(next: ReplyTo | null) {
			to = next;
			const main =
				next &&
				document
					.getElementById(`c${next.id}`)
					?.querySelector('.forum-comment__main');
			if (main) main.append(form);
			else home.after(form);
			if (next) {
				link.textContent = `@${next.author}`;
				link.href = `#c${next.id}`;
			}
			label.hidden = !next;
			cancel.hidden = !next;
		},
	};
}
