import { useState, type FormEvent } from 'react';
import {
	staffGrantVanity,
	staffReclaimVanity,
	type Reply,
} from '@/lib/servers/ownerApi';
import { toast } from '@/lib/toast';

/** A pasted discord.sh/s/<id> link is as good as the id. */
function listingOf(raw: string): string | null | false {
	const text = raw.trim();
	if (!text) return null;
	const m = /(?:\/s\/)?(\d{17,20})\/?$/.exec(text);
	return m ? m[1] : false;
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function StaffVanity() {
	const [name, setName] = useState('');
	const [listing, setListing] = useState('');
	const [user, setUser] = useState('');
	const [months, setMonths] = useState(12);
	const [reason, setReason] = useState('');
	const [reserve, setReserve] = useState(true);
	const [busy, setBusy] = useState(false);

	const clean = name.trim().toLowerCase();

	const run = async (go: () => Promise<Reply>) => {
		setBusy(true);
		const res = await go();
		setBusy(false);
		toast(
			`${clean}: ${res.message ?? (res.success ? 'Done.' : 'That did not work.')}`,
			res.success ? 'success' : 'error',
		);
	};

	const grant = (e: FormEvent) => {
		e.preventDefault();
		const listingId = listingOf(listing);
		if (listingId === false) {
			return toast('That is not a listing link or id.', 'error');
		}
		if (user.trim() && !UUID.test(user.trim())) {
			return toast('A user id is a uuid.', 'error');
		}
		void run(() =>
			staffGrantVanity(clean, months, listingId, user.trim() || null),
		);
	};

	const reclaim = () => {
		if (!reason.trim()) return toast('Give a reason for the log.', 'error');
		if (
			!window.confirm(
				`Reclaim discord.sh/${clean}? Unused paid rent goes back to the holder.`,
			)
		) {
			return;
		}
		void run(() => staffReclaimVanity(clean, reason.trim(), reserve));
	};

	return (
		<section className="db-panel" data-st-vanity>
			<h2>Names</h2>
			<p className="db-quiet">
				Grant any name, reserved ones included, at no charge for the
				months given. Leave the user id empty to grant it to yourself;
				the listing must belong to whoever holds the name.
			</p>
			<form className="db-panel-body" onSubmit={grant}>
				<div className="db-hook-row">
					<label htmlFor="st-v-name" className="db-sr">
						Name
					</label>
					<input
						id="st-v-name"
						className="db-input"
						placeholder="name, e.g. kbve"
						maxLength={32}
						required
						value={name}
						onChange={(e) => setName(e.target.value)}
					/>
				</div>
				<div className="db-hook-row">
					<label htmlFor="st-v-listing" className="db-sr">
						Listing
					</label>
					<input
						id="st-v-listing"
						className="db-input"
						placeholder="Listing link or id (optional)"
						value={listing}
						onChange={(e) => setListing(e.target.value)}
					/>
				</div>
				<div className="db-hook-row">
					<label htmlFor="st-v-user" className="db-sr">
						User id
					</label>
					<input
						id="st-v-user"
						className="db-input"
						placeholder="User id (empty: you)"
						value={user}
						onChange={(e) => setUser(e.target.value)}
					/>
					<label htmlFor="st-v-months" className="db-sr">
						Months
					</label>
					<select
						id="st-v-months"
						className="db-input"
						value={months}
						onChange={(e) => setMonths(Number(e.target.value))}>
						{[1, 3, 6, 12, 24, 60, 120].map((m) => (
							<option key={m} value={m}>
								{m} month{m === 1 ? '' : 's'}
							</option>
						))}
					</select>
				</div>
				<div className="db-actions st-actions">
					<button
						type="submit"
						className="db-btn db-btn-small db-btn-primary"
						disabled={busy || clean.length < 2}>
						Grant
					</button>
				</div>
			</form>
			<div className="db-panel-body">
				<div className="db-hook-row">
					<label htmlFor="st-v-reason" className="db-sr">
						Reason
					</label>
					<input
						id="st-v-reason"
						className="db-input"
						placeholder="Reason to reclaim, for the log"
						maxLength={500}
						value={reason}
						onChange={(e) => setReason(e.target.value)}
					/>
				</div>
				<label className="db-quiet">
					<input
						type="checkbox"
						checked={reserve}
						onChange={(e) => setReserve(e.target.checked)}
					/>{' '}
					Reserve it afterwards
				</label>
				<div className="db-actions st-actions">
					<button
						type="button"
						className="db-btn db-btn-small st-danger"
						disabled={busy || clean.length < 2}
						onClick={reclaim}>
						Reclaim
					</button>
				</div>
			</div>
		</section>
	);
}
