import { useCallback, useEffect, useState } from 'react';
import { useForm } from 'react-hook-form';
import { zodResolver } from '@hookform/resolvers/zod';
import { z } from 'zod';
import { CATEGORIES } from '@/lib/servers/types';
import { inviteCode } from '@/lib/servers/discordshEdge';
import {
	LANGUAGES,
	submitBot,
	updateBot,
	type BotFields,
	type ListingDetail,
} from '@/lib/servers/ownerApi';
import { useHCaptcha } from '@/lib/servers/useHCaptcha';
import { authBridge } from '@/lib/authBridge';
import { requestSignIn } from '@/lib/navAuth';
import { MarkdownPreview } from '@/lib/markdown';
import { toast } from '@/lib/toast';

const httpsUrl = z
	.string()
	.trim()
	.refine(
		(v) => v === '' || /^https:\/\/\S+$/.test(v),
		'Must be an https:// URL',
	)
	.optional();

const FormSchema = z.object({
	bot_id: z
		.string()
		.trim()
		.regex(/^\d{17,20}$/, 'The bot’s application ID: 17-20 digits'),
	name: z.string().trim().max(100, '100 characters at most').optional(),
	summary: z
		.string()
		.trim()
		.min(1, 'Summary is required')
		.max(200, '200 characters at most'),
	description: z.string().max(2000, '2000 characters at most').optional(),
	tags_input: z.string().max(500, 'Tags input too long').optional(),
	slug: z
		.string()
		.trim()
		.refine(
			(v) => v === '' || /^[a-z0-9-]{1,32}$/.test(v),
			'Lowercase letters, digits and dashes, 32 at most',
		)
		.optional(),
	language: z.string().optional(),
	invite_permissions: z
		.string()
		.trim()
		.refine(
			(v) => v === '' || /^\d{1,20}$/.test(v),
			'A permissions integer',
		)
		.optional(),
	prefix: z.string().trim().max(20, '20 characters at most').optional(),
	support_invite: z
		.string()
		.refine(
			(v) => v === '' || /^[a-zA-Z0-9_-]{2,32}$/.test(v),
			'Invalid invite code',
		)
		.optional(),
	website_url: httpsUrl,
	source_url: httpsUrl,
	banner_url: httpsUrl,
});

type FormValues = z.infer<typeof FormSchema>;

interface Props {
	/** Edit this bot rather than submit a new one. */
	bot?: ListingDetail;
	onSaved?: () => void;
}

function text(v: string | undefined): string | undefined {
	const t = v?.trim();
	return t ? t : undefined;
}

export function ReactBotForm({ bot, onSaved }: Props) {
	const editing = !!bot;
	const [signedIn, setSignedIn] = useState<boolean | null>(
		editing ? true : null,
	);
	const [categories, setCategories] = useState<number[]>(
		bot?.categories ?? [],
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
	const [submitted, setSubmitted] = useState(false);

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
		formState: { errors },
	} = useForm<FormValues>({
		resolver: zodResolver(FormSchema),
		defaultValues: {
			bot_id: bot?.listing_id ?? '',
			name: bot?.name ?? '',
			summary: bot?.summary ?? '',
			description: bot?.description ?? '',
			tags_input: bot?.tags.join(', ') ?? '',
			slug: bot?.slug ?? '',
			language: bot?.language ?? '',
			invite_permissions: bot?.invite_permissions
				? String(bot.invite_permissions)
				: '',
			prefix: bot?.prefix ?? '',
			support_invite: bot?.support_invite ?? '',
			website_url: bot?.website_url ?? '',
			source_url: bot?.source_url ?? '',
			banner_url: bot?.banner_url ?? '',
		},
	});

	const {
		containerRef: captchaRef,
		execute: executeCaptcha,
		reset: resetCaptcha,
	} = useHCaptcha();

	const summary = watch('summary') ?? '';
	const description = watch('description') ?? '';

	const toggleCategory = useCallback((n: number) => {
		setCategories((prev) =>
			prev.includes(n)
				? prev.filter((c) => c !== n)
				: prev.length >= 3
					? prev
					: [...prev, n],
		);
	}, []);

	const onSubmit = useCallback(
		async (data: FormValues) => {
			setResult(null);
			setSubmitting(true);
			try {
				const fields: BotFields = {
					bot_id: data.bot_id.trim(),
					name: text(data.name),
					summary: data.summary.trim(),
					description: text(data.description),
					banner_url: text(data.banner_url),
					categories,
					tags: (data.tags_input ?? '')
						.split(',')
						.map((t) => t.trim().toLowerCase())
						.filter((t) => t.length > 0)
						.slice(0, 10),
					slug: text(data.slug),
					language: text(data.language),
					invite_permissions: data.invite_permissions
						? Number(data.invite_permissions)
						: undefined,
					prefix: text(data.prefix),
					support_invite: text(data.support_invite),
					website_url: text(data.website_url),
					source_url: text(data.source_url),
				};

				if (editing) {
					const res = await updateBot(fields);
					setResult({
						success: res.success,
						message: res.success
							? 'Saved.'
							: (res.message ?? 'Saving failed.'),
					});
					if (res.success) onSaved?.();
					return;
				}

				const captcha_token = await executeCaptcha();
				const res = await submitBot({ ...fields, captcha_token });
				setResult({
					success: res.success,
					message: res.success
						? 'Submitted. Staff review every bot before it goes live.'
						: (res.message ?? 'Submission failed.'),
				});
				if (res.success) {
					setSubmitted(true);
					reset();
					setCategories([]);
				}
			} catch (err: unknown) {
				setResult({
					success: false,
					message:
						err instanceof Error ? err.message : 'Unexpected error',
				});
			} finally {
				setSubmitting(false);
				if (!editing) resetCaptcha();
			}
		},
		[
			categories,
			editing,
			executeCaptcha,
			onSaved,
			reset,
			resetCaptcha,
			setResult,
		],
	);

	// Mounted from the first render: the captcha binds to it once, on mount,
	// and the sign-in check can finish after that.
	const captcha = !editing && <div ref={captchaRef} className="hidden" />;

	if (signedIn === null)
		return (
			<>
				{captcha}
				<p className="sf-hint">Checking sign-in…</p>
			</>
		);

	if (!signedIn) {
		return (
			<>
				{captcha}
				<div className="flex flex-col items-start gap-3">
					<p className="sf-hint m-0">
						Listings are signed with your account, so the bot stays
						yours to edit. Sign in to list one.
					</p>
					<button
						type="button"
						onClick={requestSignIn}
						className="sf-submit">
						Sign in
					</button>
				</div>
			</>
		);
	}

	const field = (
		key: keyof FormValues,
		label: string,
		opts: { hint?: string; placeholder?: string } = {},
	) => (
		<div>
			<label className="sf-label" htmlFor={`bf-${key}`}>
				{label} <span className="sf-hint font-normal">(optional)</span>
			</label>
			<input
				id={`bf-${key}`}
				type="text"
				{...register(
					key,
					key === 'support_invite'
						? { setValueAs: (v: string) => inviteCode(v ?? '') }
						: {},
				)}
				placeholder={opts.placeholder}
				className="sf-input"
			/>
			{errors[key] && <p className="sf-error">{errors[key]?.message}</p>}
			{opts.hint && <p className="sf-hint">{opts.hint}</p>}
		</div>
	);

	return (
		<>
			{captcha}
			<form
				onSubmit={handleSubmit(onSubmit)}
				className="flex flex-col gap-5">
				{result && (
					<div
						role="status"
						className={`sf-result ${result.success ? 'sf-result-ok' : 'sf-result-err'}`}>
						{result.message}
						{submitted && (
							<>
								{' '}
								<a href="/dashboard/" className="underline">
									Follow it from your dashboard
								</a>
							</>
						)}
					</div>
				)}

				<div>
					<label className="sf-label" htmlFor="bf-bot_id">
						Bot ID
					</label>
					<input
						id="bf-bot_id"
						type="text"
						inputMode="numeric"
						readOnly={editing}
						{...register('bot_id')}
						placeholder="Application ID, e.g. 159985870458322944"
						className="sf-input"
					/>
					{errors.bot_id && (
						<p className="sf-error">{errors.bot_id.message}</p>
					)}
					<p className="sf-hint">
						The bot’s user ID, from the Developer Portal or by
						right-clicking it with developer mode on. Its name and
						avatar come from Discord.
					</p>
				</div>

				{field('name', 'Name', {
					hint: 'Leave empty to use the bot’s Discord name.',
				})}

				<div>
					<label className="sf-label" htmlFor="bf-summary">
						Summary
					</label>
					<input
						id="bf-summary"
						type="text"
						{...register('summary')}
						placeholder="One line people see on your card"
						maxLength={200}
						className="sf-input"
					/>
					{errors.summary && (
						<p className="sf-error">{errors.summary.message}</p>
					)}
					<p className="sf-hint">{summary.length}/200 characters</p>
				</div>

				<div>
					<label className="sf-label" htmlFor="bf-description">
						Description{' '}
						<span className="sf-hint font-normal">(optional)</span>
					</label>
					<textarea
						id="bf-description"
						{...register('description')}
						placeholder="Commands, features, what it is for..."
						maxLength={2000}
						rows={4}
						className="sf-input resize-y"
					/>
					{errors.description && (
						<p className="sf-error">{errors.description.message}</p>
					)}
					<MarkdownPreview text={description} />
				</div>

				<div>
					<span className="sf-label">
						Categories{' '}
						<span className="sf-hint font-normal">(up to 3)</span>
					</span>
					<div className="flex flex-wrap gap-2">
						{CATEGORIES.map((cat, idx) => {
							const n = idx + 1;
							const on = categories.includes(n);
							return (
								<button
									key={cat.id}
									type="button"
									aria-pressed={on}
									onClick={() => toggleCategory(n)}
									className={`sg-pill ${on ? 'sg-pill-active' : 'sg-pill-inactive'}`}>
									{cat.label}
								</button>
							);
						})}
					</div>
				</div>

				{field('tags_input', 'Tags', {
					placeholder: 'e.g. moderation, music, leveling',
					hint: 'Comma-separated, 10 at most.',
				})}
				{field('slug', 'Page address', {
					placeholder: 'my-bot',
					hint: 'Its page becomes discord.sh/s/<address>.',
				})}

				<div>
					<label className="sf-label" htmlFor="bf-language">
						Language{' '}
						<span className="sf-hint font-normal">(optional)</span>
					</label>
					<select
						id="bf-language"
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

				{field('invite_permissions', 'Invite permissions', {
					placeholder: '8',
					hint: 'The permissions integer the invite asks for.',
				})}
				{field('prefix', 'Command prefix', { placeholder: '! or /' })}
				{field('support_invite', 'Support server invite', {
					placeholder: 'discord.gg/your-support',
				})}
				{field('website_url', 'Website', { placeholder: 'https://' })}
				{field('source_url', 'Source code', {
					placeholder: 'https://github.com/…',
				})}
				{field('banner_url', 'Banner image', {
					placeholder: 'https://',
				})}

				<button
					type="submit"
					disabled={submitting}
					className="sf-submit">
					{editing
						? submitting
							? 'Saving...'
							: 'Save changes'
						: submitting
							? 'Submitting...'
							: 'Submit bot'}
				</button>
			</form>
		</>
	);
}
