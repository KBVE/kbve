import { afterEach, describe, expect, it, vi } from 'vitest';
import { routeExternalLinks } from './externalLinks';

describe('routeExternalLinks', () => {
	let stop = () => {};
	afterEach(() => {
		stop();
		document.body.innerHTML = '';
	});

	function click(html: string): string[] {
		const opened: string[] = [];
		stop = routeExternalLinks(document, async (url) => {
			opened.push(url);
		});
		document.body.innerHTML = html;
		const target = document.querySelector('[data-click]') as HTMLElement;
		target.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
		return opened;
	}

	it('opens a forge link in the default browser, even from an icon inside it', () => {
		const opened = click(
			'<a href="https://gitlab.com/kbve/workspace/-/merge_requests/1157" target="_blank"><svg data-click></svg></a>',
		);
		expect(opened).toEqual(['https://gitlab.com/kbve/workspace/-/merge_requests/1157']);
	});

	it('opens a link whose own handler stops the click from bubbling', () => {
		const opened: string[] = [];
		stop = routeExternalLinks(document, async (url) => {
			opened.push(url);
		});
		document.body.innerHTML = '<a href="https://gitlab.com/kbve/workspace/-/merge_requests/2">mr</a>';
		const a = document.querySelector('a') as HTMLAnchorElement;
		a.addEventListener('click', (e) => e.stopPropagation());
		a.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
		expect(opened).toEqual(['https://gitlab.com/kbve/workspace/-/merge_requests/2']);
	});

	it('leaves in-app links and buttons alone', () => {
		expect(click(`<a data-click href="${location.origin}/board">board</a>`)).toEqual([]);
		expect(click('<a data-click href="#top">top</a>')).toEqual([]);
		expect(click('<button data-click>open</button>')).toEqual([]);
	});

	it('stops once removed', () => {
		const open = vi.fn(async () => {});
		routeExternalLinks(document, open)();
		document.body.innerHTML = '<a data-click href="https://kbve.com/">kbve</a>';
		(document.querySelector('[data-click]') as HTMLElement).click();
		expect(open).not.toHaveBeenCalled();
	});
});
