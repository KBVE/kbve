import { useState } from 'react';
import { REPORT_REASONS, reportListing } from '@/lib/servers';
import { requestSignIn } from '@/lib/navAuth';
import { toast } from '@/lib/toast';

export function ReportDialog({
	listingId,
	captcha,
	onClose,
}: {
	listingId: string;
	captcha: () => Promise<string>;
	onClose: () => void;
}) {
	const [reason, setReason] = useState<number | null>(null);
	const [detail, setDetail] = useState('');
	const [busy, setBusy] = useState(false);
	const [note, setNote] = useState<string | null>(null);

	async function submit() {
		if (!reason || busy) return;
		setBusy(true);
		setNote(null);
		try {
			const token = await captcha();
			const res = await reportListing(listingId, reason, detail, token);
			if (res.anon) {
				requestSignIn();
				return;
			}
			if (res.success) {
				toast('Report sent. Staff will take a look.', 'success');
				onClose();
			} else setNote(res.message ?? 'The report could not be sent.');
		} catch {
			setNote('The captcha could not be completed. Try again.');
		} finally {
			setBusy(false);
		}
	}

	return (
		<div
			className="dsl-panel dsl-report"
			role="dialog"
			aria-modal="false"
			aria-labelledby="dsl-report-title">
			<h2 id="dsl-report-title">Report this listing</h2>
			<form
				onSubmit={(e) => {
					e.preventDefault();
					void submit();
				}}>
				<fieldset className="dsl-reasons">
					<legend>What is wrong with it?</legend>
					{REPORT_REASONS.map((label, i) => (
						<label key={label}>
							<input
								type="radio"
								name="dsl-reason"
								value={i + 1}
								checked={reason === i + 1}
								onChange={() => setReason(i + 1)}
							/>
							{label}
						</label>
					))}
				</fieldset>
				<label className="dsl-field">
					<span>Details (optional)</span>
					<textarea
						rows={3}
						maxLength={500}
						value={detail}
						onChange={(e) => setDetail(e.target.value)}
					/>
				</label>
				{note && (
					<p className="dsl-note" role="alert">
						{note}
					</p>
				)}
				<div className="dsl-row">
					<button
						type="submit"
						className="dsl-btn dsl-btn-primary"
						disabled={!reason || busy}>
						{busy ? 'Sending…' : 'Send report'}
					</button>
					<button type="button" className="dsl-btn" onClick={onClose}>
						Cancel
					</button>
				</div>
			</form>
		</div>
	);
}
