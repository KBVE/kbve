import { useState } from 'react';
import { copyText } from './Stars';

const SITE = 'https://discord.sh';

export function BadgeSnippet({
	listingId,
	pageUrl,
}: {
	listingId: string;
	pageUrl: string;
}) {
	const [copied, setCopied] = useState<string | null>(null);
	const path = `/api/v1/ballot/listings/${encodeURIComponent(listingId)}/badge.svg`;
	const badge = `${SITE}${path}`;
	const voteUrl = pageUrl.replace(`${SITE}/s/`, `${SITE}/v/`);
	const snippets = [
		{ id: 'vote', label: 'Vote link', text: voteUrl },
		{
			id: 'markdown',
			label: 'Markdown',
			text: `[![Vote on discord.sh](${badge})](${voteUrl})`,
		},
		{
			id: 'html',
			label: 'HTML',
			text: `<a href="${voteUrl}"><img src="${badge}" alt="Vote on discord.sh"></a>`,
		},
	];

	return (
		<details className="dsl-panel dsl-embed">
			<summary>Add a vote badge</summary>
			<p className="dsl-quiet">
				Shows this month&rsquo;s votes and links to the vote page. Share
				the vote link anywhere your members are.
			</p>
			<img
				src={path}
				alt="Vote badge preview"
				className="dsl-badge-img"
			/>
			<label className="dsl-field">
				<span>Image URL</span>
				<input
					readOnly
					value={badge}
					onFocus={(e) => e.target.select()}
				/>
			</label>
			{snippets.map((s) => (
				<div key={s.id} className="dsl-field">
					<span>{s.label}</span>
					<div className="dsl-copy-row">
						<textarea
							readOnly
							rows={2}
							value={s.text}
							aria-label={`${s.label} embed`}
							onFocus={(e) => e.target.select()}
						/>
						<button
							type="button"
							className="dsl-btn"
							onClick={async () => {
								if (await copyText(s.text)) setCopied(s.id);
							}}>
							{copied === s.id ? 'Copied' : 'Copy'}
						</button>
					</div>
				</div>
			))}
		</details>
	);
}
