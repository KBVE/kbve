// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { editDraft, replyDraft, replyTarget } from './forum-reply';

const ann = { id: 'a1', author: 'ann' };

const page = (ids: string[]) => {
	document.body.innerHTML = `
		<div>${ids.map((id) => `<article id="c${id}"><div class="forum-comment__main"></div></article>`).join('')}</div>
		<section><form>
			<span data-reply-to hidden>to <a data-reply-to-link href="#"></a></span>
			<button data-reply-cancel hidden></button>
		</form></section>`;
	return document.querySelector('form')!;
};

beforeEach(() => localStorage.clear());

describe('replyDraft', () => {
	it('keeps whom a reply answers, not only its text', () => {
		replyDraft('t').write('hi ann', ann);
		expect(replyDraft('t').read()).toEqual({ body: 'hi ann', to: ann });
		expect(replyDraft('other').read()).toEqual({ body: '', to: null });
	});

	it('forgets the person once the reply is to the thread', () => {
		const draft = replyDraft('t');
		draft.write('hi', ann);
		draft.write('hi', null);
		expect(draft.read()).toEqual({ body: 'hi', to: null });
	});

	it('keeps nothing of an emptied or posted reply', () => {
		const draft = replyDraft('t');
		draft.write('hi', ann);
		draft.write('  ', ann);
		expect(localStorage).toHaveLength(0);
		draft.write('hi', ann);
		draft.clear();
		expect(localStorage).toHaveLength(0);
	});

	it('reads a draft saved as text alone', () => {
		localStorage.setItem('forum:reply:t', 'old');
		expect(replyDraft('t').read()).toEqual({ body: 'old', to: null });
	});

	it('does without storage', () => {
		const blocked = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
			throw new Error('blocked');
		});
		expect(replyDraft('t').read()).toEqual({ body: '', to: null });
		blocked.mockRestore();
	});
});

describe('editDraft', () => {
	it('keeps an edit until it is saved or given up', () => {
		editDraft('a1', 'was').write('will be');
		expect(editDraft('a1', 'was').read()).toBe('will be');
		expect(editDraft('b2', 'was').read()).toBeNull();
		editDraft('a1', 'was').clear();
		expect(editDraft('a1', 'was').read()).toBeNull();
	});

	it('does not put an old edit over a comment changed since', () => {
		editDraft('a1', 'was').write('will be');
		expect(editDraft('a1', 'changed elsewhere').read()).toBeNull();
	});

	it('keeps nothing of an edit taken back', () => {
		const draft = editDraft('a1', 'was');
		draft.write('will be');
		draft.write('was');
		expect(localStorage).toHaveLength(0);
	});
});

describe('replyTarget', () => {
	it('puts a restored reply back under the comment it answers', () => {
		replyDraft('t').write('hi ann', ann);
		const form = page(['b2', 'a1']);
		const target = replyTarget(form);
		target.aim(replyDraft('t').read().to);
		expect(form.closest('article')?.id).toBe('ca1');
		expect(target.to).toEqual(ann);
		expect(form.querySelector('a')!.textContent).toBe('@ann');
		expect(form.querySelector<HTMLElement>('[data-reply-to]')!.hidden).toBe(false);
	});

	it('still answers a comment that is not on this page', () => {
		const form = page(['b2']);
		const target = replyTarget(form);
		target.aim(ann);
		expect(form.closest('section')).not.toBeNull();
		expect(target.to).toEqual(ann);
		expect(form.querySelector<HTMLElement>('[data-reply-to]')!.hidden).toBe(false);
	});

	it('goes back to the thread', () => {
		const form = page(['a1']);
		const target = replyTarget(form);
		target.aim(ann);
		target.aim(null);
		expect(form.closest('section')).not.toBeNull();
		expect(target.to).toBeNull();
		expect(form.querySelector<HTMLElement>('[data-reply-cancel]')!.hidden).toBe(true);
	});
});
