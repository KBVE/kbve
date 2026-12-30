import { useEffect, useRef, useState } from 'react';
import { createApiReference } from '@scalar/api-reference';
import { getConfiguration } from '@scalar/client-side-rendering';
import scalarCssUrl from '@scalar/api-reference/style.css?url';
import { attachScalarAuthBridge } from '@/components/api/scalar-auth-bridge';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { loadSpecs, staffNote, type LoadedSource, type Source } from './staffSpecs';

interface Props {
	sources?: Source[];
	specUrl?: string;
	title?: string;
}

type ScalarInstance = {
	updateConfiguration?: (cfg: Record<string, unknown>) => void;
	destroy?: () => void;
};
type Status = 'loading' | 'ready' | 'error';

// A side-effect `import '...style.css'` is hoisted by Astro into the <head> of
// every Starlight doc page (266 KB, render-blocking) because the content
// route's module graph reaches this island. A URL import is opaque to that
// walk, so the sheet is attached only when the island actually mounts.
function loadScalarCss(): Promise<void> {
	if (document.querySelector('link[data-scalar-css]'))
		return Promise.resolve();
	return new Promise((resolve) => {
		const link = document.createElement('link');
		link.rel = 'stylesheet';
		link.href = scalarCssUrl;
		link.dataset.scalarCss = '';
		// Resolve on error too: an unstyled reference beats a stuck spinner.
		link.onload = link.onerror = () => resolve();
		document.head.appendChild(link);
	});
}

export default function ReactScalar({
	sources,
	specUrl = '/api/openapi.json',
	title = 'KBVE API Reference',
}: Props) {
	const hostRef = useRef<HTMLDivElement>(null);
	const [status, setStatus] = useState<Status>('loading');
	const [note, setNote] = useState('');
	const [attempt, setAttempt] = useState(0);

	useEffect(() => {
		const el = hostRef.current;
		if (!el) return;

		let disposed = false;
		let teardown: (() => void) | undefined;

		// Fetched here rather than by Scalar, which draws its empty shell first
		// and reports a spec it cannot read as a document of that name. The page
		// preloads it, so this is usually already in hand.
		const all = sources ?? [{ url: specUrl, title, default: true }];
		const open = all.filter((s) => !s.staff);
		void Promise.all([loadScalarCss(), loadSpecs(open, null, DASH_PROXY_BASE)]).then(
			([, specs]) => {
				if (disposed) return;
				if (open.length && !specs.length) setStatus('error');
				else teardown = mount(el, specs);
			},
		);

		return () => {
			disposed = true;
			teardown?.();
		};

		function mount(el: HTMLDivElement, specs: LoadedSource[]): () => void {
			const staff = all.filter((s) => s.staff);

			const config = getConfiguration({
				sources: specs,
				theme: 'none',
				hideClientButton: false,
				defaultHttpClient: { targetKey: 'shell', clientKey: 'curl' },
				metaData: { title },
				// Route "Try it" requests for relative-server specs through the
				// dev proxy (→ kbve.com, same-origin, no CORS). Empty in prod.
				...(DASH_PROXY_BASE ? { baseServerURL: DASH_PROXY_BASE } : {}),
			});

			const instance = createApiReference(el, config) as ScalarInstance;
			// The auth bridge reads these to inject the Supabase JWT into the
			// live instance (and re-inject on token refresh).
			window.__scalarRef = instance;
			window.__scalarBaseConfig = config as Record<string, unknown>;
			void attachScalarAuthBridge().then(async (token) => {
				if (!staff.length) return;
				const mine = token
					? await loadSpecs(staff, token, DASH_PROXY_BASE)
					: null;
				if (disposed) return;
				setNote(staffNote(staff, mine));
				if (!mine?.length || window.__scalarRef !== instance) return;
				window.__scalarBaseConfig = {
					...(config as Record<string, unknown>),
					sources: [...specs, ...mine],
				};
				// Applies the new base, token included.
				void attachScalarAuthBridge();
			});

			const drawn = () => {
				if (!el.querySelector('.scalar-app :is(h1, h2)')) return;
				setStatus('ready');
				observer.disconnect();
			};
			const observer = new MutationObserver(drawn);
			observer.observe(el, { childList: true, subtree: true });
			drawn();

			const timer = window.setTimeout(() => {
				setStatus((s) => (s === 'ready' ? s : 'error'));
			}, 12000);

			return () => {
				observer.disconnect();
				window.clearTimeout(timer);
				try {
					instance?.destroy?.();
				} catch {
					/* already gone */
				}
				if (window.__scalarRef === instance) {
					window.__scalarRef = undefined;
				}
			};
		}
	}, [attempt]);

	const rawHref = `${DASH_PROXY_BASE}${sources?.find((s) => !s.staff)?.url ?? specUrl}`;
	const retry = () => {
		setStatus('loading');
		setAttempt((n) => n + 1);
	};

	return (
		<div className="scalar-host" data-status={status}>
			{note && (
				<p className="scalar-note" role="status">
					{note}
				</p>
			)}
			<div id="scalar-app" ref={hostRef} />
			{status === 'error' && (
				<div className="scalar-state" role="alert">
					<span>Couldn’t load the API reference.</span>
					<span className="scalar-state__actions">
						<button type="button" className="scalar-btn" onClick={retry}>
							Try again
						</button>
						<a className="scalar-btn" href={rawHref}>
							Open the raw spec
						</a>
					</span>
				</div>
			)}
		</div>
	);
}
