import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { commands, type GitLabAllowance } from '@/bindings';

const REFRESH_MS = 15_000;

function level(left: number): string {
	if (left <= 0.1) return 'ui-meter__fill--bad';
	if (left <= 0.25) return 'ui-meter__fill--warn';
	return '';
}

function seenText(at: number): string {
	const mins = Math.round((Date.now() / 1000 - at) / 60);
	if (mins < 1) return 'seen just now';
	if (mins < 60) return `seen ${mins}m ago`;
	return `seen ${Math.round(mins / 60)}h ago`;
}

function Token({ a }: { a: GitLabAllowance }) {
	const { t } = useTranslation();
	const known = a.limit !== null && a.limit > 0 && a.remaining !== null;
	const left = known ? Math.min(1, a.remaining! / a.limit!) : 0;
	const name = t(`devops.allowance.caller.${a.caller}`, a.caller);
	return (
		<section className="usage-provider">
			<header className="usage-provider__head">
				<h3 className="usage-provider__name">{name}</h3>
				<span className="usage-provider__ago">{seenText(a.seen_at)}</span>
			</header>
			<div className="usage-window">
				<div className="usage-window__head">
					<span className="usage-window__label">{a.host}</span>
					<span className="usage-window__label">
						{known
							? t('devops.allowance.left', {
									remaining: a.remaining,
									limit: a.limit,
								})
							: t('devops.allowance.unknown')}
					</span>
				</div>
				{known && (
					<div
						className="ui-meter"
						role="meter"
						aria-label={t('devops.allowance.meter', { caller: name })}
						aria-valuemin={0}
						aria-valuemax={a.limit!}
						aria-valuenow={a.remaining!}>
						<div
							className={`ui-meter__fill ${level(left)}`}
							style={{ transform: `scaleX(${left})` }}
						/>
					</div>
				)}
				{a.held_until !== null && (
					<span className="usage-window__reset" role="status">
						{t('devops.allowance.held', {
							time: new Date(a.held_until * 1000).toLocaleTimeString(),
						})}
					</span>
				)}
			</div>
		</section>
	);
}

/** What is left of each GitLab token's rate limit, and which tokens are told to wait. */
export function GitLabAllowances() {
	const { t } = useTranslation();
	const [all, setAll] = useState<GitLabAllowance[] | null>(null);

	useEffect(() => {
		const load = () =>
			commands
				.gitlabAllowances()
				.then(setAll)
				.catch((err: unknown) =>
					console.error('Failed to read GitLab allowances:', err),
				);
		void load();
		const id = setInterval(() => void load(), REFRESH_MS);
		return () => clearInterval(id);
	}, []);

	if (!all || all.length === 0) {
		return (
			<p className="usage-provider__note p-4">
				{t(all ? 'devops.allowance.none' : 'devops.allowance.loading')}
			</p>
		);
	}
	return (
		<div className="usage-grid">
			{all.map((a) => (
				<Token key={`${a.caller}@${a.host}`} a={a} />
			))}
		</div>
	);
}
