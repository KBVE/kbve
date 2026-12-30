import { useState, useCallback, useEffect } from 'react';
import { useForm, type Resolver } from 'react-hook-form';
import { zodResolver } from '@hookform/resolvers/zod';
import { CATEGORIES, type ServerCard } from '@/lib/servers/types';
import { ReactServerCard } from './ReactServerCard';
import { SubmitServerRequestSchema } from '@/schemas/generated/discordsh-schema';
import {
	inviteCode,
	previewInvite,
	submitServer,
	updateServer,
	verifyServer,
	type InvitePreview,
	type OwnedGuild,
} from '@/lib/servers/discordshEdge';
import { useBotPopup } from '@/lib/servers/useBotPopup';
import { LANGUAGES, type OwnedListing } from '@/lib/servers/ownerApi';
import { useHCaptcha } from '@/lib/servers/useHCaptcha';
import { authBridge } from '@/lib/authBridge';
import { requestSignIn } from '@/lib/navAuth';
import { MarkdownPreview } from '@/lib/markdown';
import { toast } from '@/lib/toast';
import { z } from 'zod';

const FormSchema = SubmitServerRequestSchema.omit({
	server_id: true,
	tags: true,
	member_count: true,
}).extend({
	tags_input: z.string().max(500, 'Tags input too long').optional(),
	language: z.string().optional(),
});

// A picked server may leave the invite to the bot.
const PickedSchema = FormSchema.extend({
	invite_code: z
		.union([z.literal(''), FormSchema.shape.invite_code])
		.optional(),
});

type FormValues = z.infer<typeof PickedSchema>;

type InviteMode = 'bot' | 'paste';

interface Props {
	/** Edit this listing rather than submit a new one. */
	listing?: OwnedListing;
	/** A server picked from the visitor's own; its invite can come from the bot. */
	guild?: OwnedGuild;
	onSaved?: () => void;
}

export function ReactSubmitForm({ listing, guild, onSaved }: Props) {
	const editing = !!listing;
	const [inviteMode, setInviteMode] = useState<InviteMode>(
		guild && !guild.bot && !guild.bot_invite_url ? 'paste' : 'bot',
	);
	const bot = useBotPopup(guild?.id ?? '', guild?.bot ?? false);
	const byBot = !!guild && inviteMode === 'bot';
	const [listedNow, setListedNow] = useState<{ verified: boolean } | null>(
		null,
	);
	const [signedIn, setSignedIn] = useState<boolean | null>(
		editing ? true : null,
	);
	const [selectedCategories, setSelectedCategories] = useState<number[]>(
		listing?.categories ?? [],
	);
	const [submitting, setSubmitting] = useState(false);
	const [result, setResultState] = useState<{
		success: boolean;
		message: string;
	} | null>(null);
	const setResult = useCallback(
		(r: { success: boolean; message: string } | null) => {
			setResultState(r);
			if (r) toast(r.message, r.success ? 'success' : 'error');
		},
		[],
	);
	const [preview, setPreview] = useState<InvitePreview | null>(null);
	const [previewError, setPreviewError] = useState<string | null>(null);
	const [checked, setChecked] = useState<string | null>(
		listing?.invite_code ?? null,
	);
	// Verifying is optional: it earns the badge and settles who owns it.
	const [pendingId, setPendingId] = useState<string | null>(null);
	const [verifying, setVerifying] = useState(false);
	const [botInviteUrl, setBotInviteUrl] = useState<string | null>(null);
	// Ballot's link once a submit says the bot must be added again: the pick
	// carries none for a guild the bot was already in.
	const [reAddUrl, setReAddUrl] = useState<string | null>(null);

	useEffect(() => {
		if (editing) return;
		void authBridge
			.getSession()
			.then((s) => setSignedIn(!!s?.access_token))
			.catch(() => setSignedIn(false));
	}, [editing]);

	const {
		register,
		handleSubmit,
		watch,
		reset,
		getValues,
		setValue,
		clearErrors,
		formState: { errors },
	} = useForm<FormValues>({
		resolver: zodResolver(
			guild ? PickedSchema : FormSchema,
		) as Resolver<FormValues>,
		defaultValues: {
			name: listing?.name ?? guild?.name.slice(0, 100) ?? '',
			summary: listing?.summary ?? '',
			invite_code: listing?.invite_code ?? '',
			description: listing?.description ?? '',
			tags_input: listing?.tags.join(', ') ?? '',
			language: listing?.language ?? '',
		},
	});

	const {
		containerRef: captchaRef,
		execute: executeCaptcha,
		reset: resetCaptcha,
	} = useHCaptcha();

	const summary = watch('summary') ?? '';
	const description = watch('description') ?? '';

	const checkInvite = useCallback(async () => {
		const code = getValues('invite_code') ?? '';
		if (!/^[a-zA-Z0-9_-]{2,32}$/.test(code) || code === checked) return;
		setChecked(code);
		setPreviewError(null);
		const res = await previewInvite(code);
		if ('error' in res) {
			setPreview(null);
			setPreviewError(res.error);
			return;
		}
		const expected = listing?.listing_id ?? guild?.id;
		if (expected && res.server_id !== expected) {
			setPreview(null);
			setPreviewError('That invite is for a different server.');
			return;
		}
		setPreview(res);
		if (res.name && !getValues('name')) {
			setValue('name', res.name.slice(0, 100), { shouldValidate: true });
		}
	}, [checked, getValues, setValue, listing, guild]);

	const toggleCategory = useCallback((catValue: number) => {
		setSelectedCategories((prev) => {
			if (prev.includes(catValue)) {
				return prev.filter((c) => c !== catValue);
			}
			if (prev.length >= 3) return prev;
			return [...prev, catValue];
		});
	}, []);

	const onSubmit = useCallback(
		async (data: FormValues) => {
			setResult(null);
			const pasted = data.invite_code?.trim() || undefined;
			if (byBot && bot.state !== 'arrived') {
				setResult({
					success: false,
					message:
						'Add the discord.sh bot first, or paste an invite instead.',
				});
				return;
			}
			if (guild && !byBot && !pasted) {
				setResult({
					success: false,
					message: 'Paste an invite for the server.',
				});
				return;
			}
			setSubmitting(true);

			try {
				const tags = parseTags(data.tags_input ?? '');
				const fields = {
					name: data.name.trim(),
					summary: data.summary.trim(),
					invite_code: byBot ? undefined : pasted,
					description: data.description?.trim() || undefined,
					categories: selectedCategories,
					tags,
					// Sent only when there is something to say: a ballot from
					// before languages refuses the field outright.
					...(data.language || listing?.language !== undefined
						? { language: data.language || null }
						: {}),
				};

				if (listing) {
					// The icon is left out so ballot refreshes it from Discord;
					// the banner has no other source, so it goes back as it was.
					const res = await updateServer(listing.listing_id, {
						...fields,
						invite_code: pasted ?? '',
						banner_url: listing.banner_url ?? undefined,
					});
					setResult({
						success: res.success,
						message: res.success
							? 'Saved.'
							: (res.message ?? 'Saving failed.'),
					});
					if (res.success) onSaved?.();
					return;
				}

				const captchaToken = await executeCaptcha();
				const res = await submitServer({
					...fields,
					...(guild ? { server_id: guild.id } : {}),
					captcha_token: captchaToken,
				});

				if (guild) {
					// The bot left, or cannot make an invite, since the pick.
					if (!res.success && byBot && res.bot_invite_url) {
						setReAddUrl(res.bot_invite_url);
						bot.lost(res.bot_present);
					}
					if (res.success) {
						setListedNow({
							verified: res.message === 'Listed and verified.',
						});
						if (res.message !== 'Listed and verified.') {
							setPendingId(res.server_id ?? guild.id);
						}
						toast(res.message ?? 'Listed.', 'success');
						return;
					}
				}

				setResult({
					success: res.success,
					message: res.success
						? 'Listed. It is in the directory now.'
						: (res.message ?? 'Submission failed.'),
				});

				// A server already listed, by its owner or by someone else,
				// is claimed for good by verifying it.
				const id =
					res.server_id ?? guild?.id ?? preview?.server_id ?? null;
				const listed =
					!res.success &&
					(res.message ?? '').startsWith('Server already listed');
				if (listed) setPendingId(id);

				if (res.success) {
					setPendingId(id);
					setBotInviteUrl(null);
					reset();
					setPreview(null);
					setChecked(null);
					setSelectedCategories([]);
				}
			} catch (err: unknown) {
				const msg =
					err instanceof Error ? err.message : 'Unexpected error';
				setResult({ success: false, message: msg });
			} finally {
				setSubmitting(false);
				if (!listing) resetCaptcha();
			}
		},
		[
			selectedCategories,
			executeCaptcha,
			resetCaptcha,
			reset,
			listing,
			onSaved,
			preview,
			setResult,
			guild,
			byBot,
			bot,
		],
	);

	const onVerify = useCallback(async () => {
		if (!pendingId) return;
		setVerifying(true);
		try {
			const res = await verifyServer(pendingId);
			setBotInviteUrl(res.bot_invite_url ?? null);
			setResult({
				success: res.success,
				message: res.success
					? 'Verified. Your server is live.'
					: (res.message ?? 'Verification failed.'),
			});
			if (res.success) {
				setPendingId(null);
				if (guild) setListedNow({ verified: true });
			}
		} catch (err: unknown) {
			const msg = err instanceof Error ? err.message : 'Unexpected error';
			setResult({ success: false, message: msg });
		} finally {
			setVerifying(false);
		}
	}, [pendingId, setResult, guild]);

	// A pasted value stays in the form when its field unmounts, and a bad one
	// would then fail validation with nowhere to show the error.
	const chooseMode = useCallback(
		(mode: InviteMode) => {
			setInviteMode(mode);
			if (mode !== 'bot') return;
			setValue('invite_code', '');
			clearErrors('invite_code');
			setPreview(null);
			setPreviewError(null);
			setChecked(null);
		},
		[setValue, clearErrors],
	);

	const name = watch('name') ?? '';
	const language = watch('language') ?? '';
	const tags = parseTags(watch('tags_input') ?? '');

	if (signedIn === null) return <p className="sf-hint">Checking sign-in…</p>;

	const draft: ServerCard = {
		server_id:
			guild?.id ?? preview?.server_id ?? listing?.listing_id ?? 'preview',
		name: name.trim() || guild?.name || preview?.name || 'Your server',
		summary: summary.trim() || 'The one line people see on your card.',
		icon_url:
			guild?.icon_url ?? preview?.icon_url ?? listing?.icon_url ?? null,
		banner_url: null,
		invite_code: '',
		categories: selectedCategories
			.map((n) => CATEGORIES[n - 1]?.id)
			.filter((id): id is string => !!id),
		member_count: guild?.member_count ?? preview?.member_count ?? 0,
		vote_count: 0,
		is_online: false,
		language: language || null,
	};

	const aside = (
		<aside className="sf-aside">
			{signedIn && (
				<div>
					<p className="sf-aside-label">Your card</p>
					{/* The real card, so what is previewed is what is listed. */}
					<div className="sf-card-preview" inert>
						<ReactServerCard server={draft} />
					</div>
				</div>
			)}
			<div className="sf-how">
				<p className="sf-aside-label">How listing works</p>
				<ol>
					<li>
						<strong>Pick it.</strong> Choose a server you own. It is
						in the directory as soon as you list it.
					</li>
					<li>
						<strong>Add the bot, if you like.</strong> It makes a
						permanent invite for you and earns the Verified badge.
						It asks only to create invites, and reads who owns the
						server.
					</li>
					<li>
						<strong>Grow it.</strong> Votes and bumps move it up the
						directory.
					</li>
				</ol>
				<p className="sf-hint m-0">
					Edit it, see its stats and set up vote webhooks from your{' '}
					<a href="/dashboard/">dashboard</a>.
				</p>
			</div>
		</aside>
	);

	if (!signedIn) {
		return (
			<div className="sf-layout">
				<section className="sf-step sf-signin">
					<h2 className="sf-step-title">Sign in to list a server</h2>
					<p className="sf-hint m-0">
						Listings are signed with your account, so the server
						stays yours to edit, and only you can verify it.
					</p>
					<button
						type="button"
						onClick={requestSignIn}
						className="sf-submit">
						Sign in
					</button>
				</section>
				{aside}
			</div>
		);
	}

	const inviteField = (
		<div>
			<label className="sf-label" htmlFor="sf-invite">
				Invite link
			</label>
			<input
				id="sf-invite"
				type="text"
				{...register('invite_code', {
					setValueAs: (v: string) => inviteCode(v ?? ''),
					onBlur: () => void checkInvite(),
				})}
				placeholder="discord.gg/your-invite"
				className="sf-input"
			/>
			{errors.invite_code && (
				<p className="sf-error">{errors.invite_code.message}</p>
			)}
			{previewError && <p className="sf-error">{previewError}</p>}
			{preview && (
				<div className="sf-preview" data-sf-preview>
					{preview.icon_url ? (
						<img src={preview.icon_url} alt="" />
					) : (
						<span>{(preview.name ?? '?').charAt(0)}</span>
					)}
					<div>
						<strong>{preview.name ?? 'Unnamed server'}</strong>
						{preview.member_count != null && (
							<p className="sf-hint m-0">
								{preview.member_count.toLocaleString('en')}{' '}
								members
							</p>
						)}
					</div>
				</div>
			)}
			<p className="sf-hint">
				Use an invite that never expires (server settings → Invites), or
				the listing goes dead with it.
			</p>
		</div>
	);

	if (guild && listedNow) {
		return (
			<div className="sf-layout">
				<section className="sf-step sf-signin">
					<h2 className="sf-step-title">
						{guild.name} is listed
						{listedNow.verified ? ' and verified' : ''}.
					</h2>
					<p className="sf-hint m-0">
						It is in the directory now. Edit it, see its stats and
						set up vote webhooks from your dashboard.
					</p>
					{pendingId && (
						<div className="sf-result sf-verify">
							<p className="m-0">
								Want the Verified badge? Add the discord.sh bot,
								then verify from your dashboard.
							</p>
						</div>
					)}
					<a href="/dashboard/" className="sf-submit gp-link-button">
						Open dashboard
					</a>
				</section>
				{aside}
			</div>
		);
	}

	const form = (
		<form onSubmit={handleSubmit(onSubmit)} className="sf-form">
			{!editing && <div ref={captchaRef} className="hidden" />}

			{result && (
				<div
					role="status"
					className={`sf-result ${result.success ? 'sf-result-ok' : 'sf-result-err'}`}>
					{result.message}
				</div>
			)}

			{pendingId && (
				<div className="sf-result sf-verify">
					{guild ? (
						<p className="m-0">
							Someone has already listed this server. Verify to
							move the listing to your account: the bot reads who
							owns it, so only the owner can.
						</p>
					) : (
						<p className="m-0">
							Want the Verified badge? Add the discord.sh bot to
							your server, then verify: the bot reads who owns it,
							so only the owner can. It is optional; the listing
							is live either way.
						</p>
					)}
					{botInviteUrl && (
						<a
							href={botInviteUrl}
							target="_blank"
							rel="noopener noreferrer"
							className="underline">
							Add the discord.sh bot to your server
						</a>
					)}
					<button
						type="button"
						onClick={onVerify}
						disabled={verifying}
						className="sf-submit">
						{verifying ? 'Verifying...' : 'Verify ownership'}
					</button>
					<a href="/dashboard/" className="underline">
						Or do it later from your dashboard
					</a>
				</div>
			)}

			<Step
				n={1}
				plain={editing}
				title="Your invite"
				hint={
					guild
						? 'How people get in from your card.'
						: 'The server is read from it: its name, icon and members.'
				}>
				{guild ? (
					<InviteChoice
						guild={guild}
						mode={inviteMode}
						onMode={chooseMode}
						bot={bot}
						addUrl={reAddUrl}
						pasteField={inviteField}
					/>
				) : (
					inviteField
				)}
			</Step>

			<Step
				n={2}
				plain={editing}
				title="Your card"
				hint="What people read before they join.">
				<div>
					<label className="sf-label" htmlFor="sf-name">
						Server name
					</label>
					<input
						id="sf-name"
						type="text"
						{...register('name')}
						placeholder="Filled in from the invite"
						maxLength={100}
						className="sf-input"
					/>
					{errors.name && (
						<p className="sf-error">{errors.name.message}</p>
					)}
				</div>

				<div>
					<div className="sf-label-row">
						<label className="sf-label" htmlFor="sf-summary">
							Summary
						</label>
						<span className="sf-count">{summary.length}/200</span>
					</div>
					<input
						id="sf-summary"
						type="text"
						{...register('summary')}
						placeholder="One line people see on your card"
						maxLength={200}
						className="sf-input"
					/>
					{errors.summary && (
						<p className="sf-error">{errors.summary.message}</p>
					)}
				</div>

				<div>
					<div className="sf-label-row">
						<label className="sf-label" htmlFor="sf-description">
							Description{' '}
							<span className="sf-optional">optional</span>
						</label>
						<span className="sf-count">
							{description.length}/2000
						</span>
					</div>
					<textarea
						id="sf-description"
						{...register('description')}
						placeholder="What happens there, who it is for, what makes it worth joining."
						maxLength={2000}
						rows={6}
						className="sf-input resize-y"
					/>
					{errors.description && (
						<p className="sf-error">{errors.description.message}</p>
					)}
					<MarkdownPreview text={description} />
				</div>
			</Step>

			<Step
				n={3}
				plain={editing}
				title="Help people find it"
				hint="Categories and tags are how the directory is browsed and searched.">
				<div>
					<div className="sf-label-row">
						<span className="sf-label">Categories</span>
						<span className="sf-count">
							{selectedCategories.length}/3
						</span>
					</div>
					<div className="sf-pills">
						{CATEGORIES.map((cat, idx) => {
							const catValue = idx + 1;
							const selected =
								selectedCategories.includes(catValue);
							return (
								<button
									key={cat.id}
									type="button"
									aria-pressed={selected}
									onClick={() => toggleCategory(catValue)}
									className={`sg-pill ${selected ? 'sg-pill-active' : 'sg-pill-inactive'}`}>
									{cat.label}
								</button>
							);
						})}
					</div>
				</div>

				<div>
					<div className="sf-label-row">
						<label className="sf-label" htmlFor="sf-tags">
							Tags <span className="sf-optional">optional</span>
						</label>
						<span className="sf-count">{tags.length}/10</span>
					</div>
					<input
						id="sf-tags"
						type="text"
						{...register('tags_input')}
						placeholder="competitive, friendly, eu"
						className="sf-input"
					/>
					{tags.length > 0 ? (
						<div className="sf-tags">
							{tags.map((t) => (
								<span key={t} className="sf-tag">
									#{t}
								</span>
							))}
						</div>
					) : (
						<p className="sf-hint">Separate tags with commas.</p>
					)}
				</div>

				<div>
					<label className="sf-label" htmlFor="sf-language">
						Language <span className="sf-optional">optional</span>
					</label>
					<select
						id="sf-language"
						{...register('language')}
						className="sf-input">
						<option value="">Not set</option>
						{LANGUAGES.map((l) => (
							<option key={l.code} value={l.code}>
								{l.label}
							</option>
						))}
					</select>
				</div>
			</Step>

			<button type="submit" disabled={submitting} className="sf-submit">
				{editing
					? submitting
						? 'Saving...'
						: 'Save changes'
					: submitting
						? 'Listing...'
						: 'List server'}
			</button>
		</form>
	);

	if (editing) return form;

	return (
		<div className="sf-layout">
			{form}
			{aside}
		</div>
	);
}

function parseTags(input: string): string[] {
	return input
		.split(',')
		.map((t) => t.trim().toLowerCase())
		.filter((t) => t.length > 0)
		.slice(0, 10);
}

interface StepProps {
	n: number;
	title: string;
	hint?: string;
	/** The dashboard's inline editor has no room for steps. */
	plain?: boolean;
	children: React.ReactNode;
}

function Step({ n, title, hint, plain, children }: StepProps) {
	if (plain) return <>{children}</>;
	return (
		<section className="sf-step" aria-labelledby={`sf-step-${n}`}>
			<header className="sf-step-head">
				<span className="sf-step-n" aria-hidden="true">
					{n}
				</span>
				<div>
					<h2 className="sf-step-title" id={`sf-step-${n}`}>
						{title}
					</h2>
					{hint && <p className="sf-hint m-0">{hint}</p>}
				</div>
			</header>
			<div className="sf-step-body">{children}</div>
		</section>
	);
}

interface InviteChoiceProps {
	guild: OwnedGuild;
	mode: InviteMode;
	onMode: (m: InviteMode) => void;
	bot: ReturnType<typeof useBotPopup>;
	addUrl: string | null;
	pasteField: React.ReactNode;
}

function InviteChoice({
	guild,
	mode,
	onMode,
	bot,
	addUrl,
	pasteField,
}: InviteChoiceProps) {
	const url = addUrl ?? guild.bot_invite_url;
	return (
		<div className="ic">
			<div className="sf-preview ic-server">
				{guild.icon_url ? (
					<img src={`${guild.icon_url}?size=96`} alt="" />
				) : (
					<span>{guild.name.charAt(0)}</span>
				)}
				<div>
					<strong>{guild.name}</strong>
					{guild.member_count != null && (
						<p className="sf-hint m-0">
							{guild.member_count.toLocaleString('en')}{' '}
							{guild.member_count === 1 ? 'member' : 'members'}
						</p>
					)}
				</div>
			</div>

			<div
				className="ic-choices"
				role="radiogroup"
				aria-label="Where the invite comes from">
				<label className={`ic-choice ${mode === 'bot' ? 'ic-on' : ''}`}>
					<input
						type="radio"
						name="invite-mode"
						checked={mode === 'bot'}
						onChange={() => onMode('bot')}
					/>
					<span>
						<strong>Make one for me</strong>{' '}
						<span className="ic-rec">Recommended</span>
						<span className="sf-hint ic-sub">
							Add the discord.sh bot. It makes an invite that
							never expires and verifies you own the server.
						</span>
					</span>
				</label>
				<label
					className={`ic-choice ${mode === 'paste' ? 'ic-on' : ''}`}>
					<input
						type="radio"
						name="invite-mode"
						checked={mode === 'paste'}
						onChange={() => onMode('paste')}
					/>
					<span>
						<strong>Paste an invite</strong>
						<span className="sf-hint ic-sub">
							No bot. You can verify later from your dashboard.
						</span>
					</span>
				</label>
			</div>

			{mode === 'paste' && pasteField}

			{mode === 'bot' && bot.state === 'arrived' && (
				<p className="sf-result sf-result-ok m-0" role="status">
					✓ The bot is in {guild.name}. Your invite is made and your
					server verified when you list it.
				</p>
			)}

			{mode === 'bot' && bot.state === 'idle' && (
				<div className="ic-bot">
					{url ? (
						<>
							<button
								type="button"
								className="sf-submit"
								onClick={() => bot.open(url)}>
								Add the bot to {guild.name}
							</button>
							<p className="sf-hint m-0">
								Opens Discord in a small window; this page stays
								as it is. The bot asks only to create invites.
							</p>
						</>
					) : (
						<p className="sf-hint m-0">
							The bot link is unavailable right now. Paste an
							invite instead.
						</p>
					)}
				</div>
			)}

			{mode === 'bot' && bot.state === 'waiting' && (
				<div className="ic-bot" role="status">
					<p className="m-0 ic-wait">
						<span className="gp-spin" aria-hidden="true">
							↻
						</span>{' '}
						Waiting for the bot. Finish in the Discord window.
					</p>
					<div className="ic-row">
						<button
							type="button"
							className="gp-action gp-action-quiet"
							onClick={() => void bot.check()}>
							I've added it, check now
						</button>
						{url && (
							<a
								href={url}
								target="_blank"
								rel="noopener noreferrer"
								className="sg-link">
								Window didn't open?
							</a>
						)}
					</div>
				</div>
			)}

			{mode === 'bot' && bot.state === 'timeout' && (
				<div className="ic-bot" role="status">
					<p className="m-0">The bot has not shown up yet.</p>
					<div className="ic-row">
						<button
							type="button"
							className="gp-action gp-action-quiet"
							onClick={() => void bot.check()}>
							Check again
						</button>
						{url && (
							<button
								type="button"
								className="gp-action gp-action-quiet"
								onClick={() => bot.open(url)}>
								Open Discord again
							</button>
						)}
					</div>
				</div>
			)}
		</div>
	);
}
