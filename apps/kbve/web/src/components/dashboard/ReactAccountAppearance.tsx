import { useEffect, useId, useMemo, useState } from 'react';
import {
	PROFILE_LINK_SITES,
	ProfileAppearanceSchema,
	ProfileLinkKinds,
	profileLinkHref,
	type ProfileAppearance,
} from '@kbve/proto/profile-schema';
import { forumSession } from '@/lib/forum-auth';
import {
	appearanceBody,
	draftOf,
	photoIdFrom,
	type AppearanceDraft,
} from './accountAppearance';

const ENDPOINT = '/api/v1/profile/me/appearance';

type Status =
	| { kind: 'loading' }
	| { kind: 'idle' }
	| { kind: 'saving' }
	| { kind: 'saved' }
	| { kind: 'error'; message: string; field?: string };

async function call(method: 'GET' | 'PUT', body?: unknown): Promise<Response> {
	const session = await forumSession();
	if (!session) throw new Error('Sign in to edit your page.');
	return fetch(ENDPOINT, {
		method,
		headers: {
			Authorization: `Bearer ${session.access_token}`,
			...(body ? { 'Content-Type': 'application/json' } : {}),
		},
		body: body ? JSON.stringify(body) : undefined,
	});
}

export default function ReactAccountAppearance() {
	const id = useId();
	const [draft, setDraft] = useState<AppearanceDraft>(() => draftOf({}));
	const [status, setStatus] = useState<Status>({ kind: 'loading' });
	// A save replaces the whole appearance, so the form stays shut until the
	// stored one has loaded: saving a blank draft would erase it.
	const [loaded, setLoaded] = useState(false);

	useEffect(() => {
		let live = true;
		call('GET')
			.then(async (res) => {
				if (!res.ok)
					throw new Error(`Could not load your page settings (${res.status}).`);
				const parsed = ProfileAppearanceSchema.safeParse(await res.json());
				if (!parsed.success)
					throw new Error('Your saved page settings could not be read.');
				if (!live) return;
				setDraft(draftOf(parsed.data));
				setLoaded(true);
				setStatus({ kind: 'idle' });
			})
			.catch((e: unknown) => {
				if (live)
					setStatus({
						kind: 'error',
						message: e instanceof Error ? e.message : String(e),
					});
			});
		return () => {
			live = false;
		};
	}, []);

	const body = useMemo(() => appearanceBody(draft), [draft]);
	const check = useMemo(() => ProfileAppearanceSchema.safeParse(body), [body]);
	const invalid = new Set(
		check.success ? [] : check.error.issues.map((i) => String(i.path[0] ?? '')),
	);
	if (status.kind === 'error' && status.field)
		invalid.add(status.field.split('.')[0]);
	const set = (patch: Partial<AppearanceDraft>) => {
		setDraft((d) => ({ ...d, ...patch }));
		if (status.kind === 'saved' || status.kind === 'error')
			setStatus({ kind: 'idle' });
	};

	async function save(e: React.SyntheticEvent<HTMLFormElement>) {
		e.preventDefault();
		if (!check.success) return;
		setStatus({ kind: 'saving' });
		try {
			const res = await call('PUT', body);
			const json = (await res.json().catch(() => ({}))) as {
				field?: string;
				message?: string;
				error?: string;
			};
			if (!res.ok) {
				setStatus({
					kind: 'error',
					field: json.field,
					message: json.message ?? json.error ?? `Save failed (${res.status}).`,
				});
				return;
			}
			const parsed = ProfileAppearanceSchema.safeParse(json);
			if (parsed.success) setDraft(draftOf(parsed.data as ProfileAppearance));
			setStatus({ kind: 'saved' });
		} catch (err) {
			setStatus({
				kind: 'error',
				message: err instanceof Error ? err.message : String(err),
			});
		}
	}

	const photoId = photoIdFrom(draft.photo);
	const busy = !loaded || status.kind === 'saving';
	const linkCount = ProfileLinkKinds.filter((k) =>
		draft.links[k].trim(),
	).length;

	return (
		<form
			className="ac-card ac-span ac-look"
			onSubmit={save}
			noValidate
			aria-busy={busy}>
			<div className="ac-look__cols">
				<fieldset className="ac-look__group" disabled={busy}>
					<legend className="ac-card__sub">Photo and words</legend>
					<label className="ac-look__field">
						<span>Unsplash photo</span>
						<input
							value={draft.photo}
							onChange={(e) => set({ photo: e.target.value })}
							placeholder="images.unsplash.com/photo-… or its id"
							aria-invalid={invalid.has('banner_photo_id')}
							spellCheck={false}
							autoComplete="off"
						/>
					</label>
					{photoId && (
						<img
							className="ac-look__photo"
							src={`https://images.unsplash.com/photo-${photoId}?auto=format&fit=crop&w=640&q=60`}
							alt=""
							referrerPolicy="no-referrer"
						/>
					)}
					<label className="ac-look__field">
						<span>
							Status <small>{[...draft.status].length} / 80</small>
						</span>
						<input
							value={draft.status}
							onChange={(e) => set({ status: e.target.value })}
							aria-invalid={invalid.has('status')}
						/>
					</label>
					<label className="ac-look__field">
						<span>
							Bio <small>{[...draft.bio].length} / 160</small>
						</span>
						<textarea
							value={draft.bio}
							onChange={(e) =>
								set({ bio: e.target.value.replace(/\s*\n\s*/g, ' ') })
							}
							rows={3}
							aria-invalid={invalid.has('bio')}
						/>
					</label>
					<div className="ac-look__colors">
						{(['accent', 'backdrop'] as const).map((k) => (
							<div className="ac-look__color" key={k}>
								<label htmlFor={`${id}-${k}`}>
									{k === 'accent' ? 'Link colour' : 'Backdrop'}
								</label>
								<input
									id={`${id}-${k}`}
									type="color"
									value={draft[k] || (k === 'accent' ? '#3a7bd5' : '#101418')}
									onChange={(e) => set({ [k]: e.target.value.toLowerCase() })}
								/>
								{draft[k] ? (
									<button
										type="button"
										className="gf-filter"
										onClick={() => set({ [k]: '' })}>
										Use the site's
									</button>
								) : (
									<button
										type="button"
										className="gf-filter"
										onClick={() =>
											set({ [k]: k === 'accent' ? '#3a7bd5' : '#101418' })
										}>
										Use this colour
									</button>
								)}
							</div>
						))}
					</div>
				</fieldset>

				<fieldset className="ac-look__group" disabled={busy}>
					<legend className="ac-card__sub">
						Links, by handle ({linkCount} of 5)
					</legend>
					{ProfileLinkKinds.map((kind) => {
						const handle = draft.links[kind].trim();
						const href = handle ? profileLinkHref(kind, handle) : null;
						const site = PROFILE_LINK_SITES[kind];
						return (
							<label className="ac-look__field ac-look__link" key={kind}>
								<span>{site.label}</span>
								<input
									value={draft.links[kind]}
									onChange={(e) =>
										set({
											links: {
												...draft.links,
												[kind]: e.target.value.toLowerCase(),
											},
										})
									}
									placeholder="handle"
									aria-invalid={(!!handle && !href) || invalid.has('links')}
									spellCheck={false}
									autoComplete="off"
									autoCapitalize="none"
								/>
								<small className="ac-look__url">
									{handle
										? (href ?? 'Not a handle this site accepts')
										: site.url('…')}
								</small>
							</label>
						);
					})}
				</fieldset>
			</div>

			<div className="ac-look__bar">
				<button
					type="submit"
					className="gf-filter ac-look__save"
					disabled={busy || !check.success}>
					{status.kind === 'saving' ? 'Saving' : 'Save my page'}
				</button>
				<p className="ac-look__state" role="status">
					{status.kind === 'saved' &&
						'Saved. Your page shows it within a few minutes.'}
					{status.kind === 'error' && status.message}
					{status.kind !== 'error' &&
						!check.success &&
						(check.error.issues[0]?.message ??
							'Something here is not accepted.')}
				</p>
			</div>
		</form>
	);
}
