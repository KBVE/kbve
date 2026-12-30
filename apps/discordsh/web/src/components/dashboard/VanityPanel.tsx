import { useCallback, useEffect, useState } from 'react';
import {
	checkVanity,
	claimVanity,
	myVanities,
	pointVanity,
	renewVanity,
	type OwnedListing,
	type Vanity,
	type VanityCheck,
} from '@/lib/servers/ownerApi';
import {
	MARKET,
	marketListingUrl,
	myNameSales,
	sellName,
	unsellName,
	type Sale,
} from '@/lib/servers/marketApi';
import { toast } from '@/lib/toast';

const NAME_RE = /^[a-z0-9](?:[a-z0-9-]{0,30}[a-z0-9])$/;

const STATE: Record<Vanity['state'], { label: string; tone: string }> = {
	active: { label: 'Active', tone: 'ok' },
	grace: { label: 'Rent due', tone: 'wait' },
	held: { label: 'Off until renewed', tone: 'bad' },
	lapsed: { label: 'Releasing', tone: 'bad' },
};

function day(iso: string): string {
	return new Date(iso).toLocaleDateString('en', {
		day: 'numeric',
		month: 'short',
		year: 'numeric',
		timeZone: 'UTC',
	});
}

function plus(iso: string, days: number): string {
	return new Date(Date.parse(iso) + days * 86_400_000).toISOString();
}

function credits(n: number): string {
	return `${n.toLocaleString('en')} credits`;
}

function ListingSelect({
	listings,
	value,
	onChange,
	label,
	disabled,
}: {
	listings: OwnedListing[];
	value: string | null;
	onChange: (id: string | null) => void;
	label: string;
	disabled?: boolean;
}) {
	return (
		<select
			className="db-select"
			aria-label={label}
			value={value ?? ''}
			disabled={disabled}
			onChange={(e) => onChange(e.target.value || null)}>
			<option value="">Nowhere yet</option>
			{listings.map((l) => (
				<option key={l.listing_id} value={l.listing_id}>
					{l.name}
				</option>
			))}
		</select>
	);
}

function Claim({
	listings,
	onClaimed,
}: {
	listings: OwnedListing[];
	onClaimed: () => void;
}) {
	const [name, setName] = useState('');
	const [check, setCheck] = useState<VanityCheck | null>(null);
	const [listing, setListing] = useState<string | null>(
		listings[0]?.listing_id ?? null,
	);
	const [busy, setBusy] = useState(false);
	const shaped = NAME_RE.test(name) && !name.includes('--');

	useEffect(() => {
		setCheck(null);
		if (!shaped) return;
		const t = setTimeout(() => {
			void checkVanity(name).then((c) => c?.name === name && setCheck(c));
		}, 350);
		return () => clearTimeout(t);
	}, [name, shaped]);

	const claim = useCallback(async () => {
		setBusy(true);
		const res = await claimVanity(name, listing);
		setBusy(false);
		toast(
			res.message ?? (res.success ? 'Claimed.' : 'That did not work.'),
			res.success ? 'success' : 'error',
		);
		if (res.success) {
			setName('');
			onClaimed();
		}
	}, [name, listing, onClaimed]);

	const free = check?.rent === 0;
	const hint =
		name === ''
			? 'Six or more characters cost nothing while the name points at a live listing, up to 3 names an account. Two letters cost 1,000 credits a month, three letters 300, four or five letters 100.'
			: !shaped
				? '2 to 32 lowercase letters, digits and hyphens, starting and ending with a letter or digit.'
				: (check?.message ?? 'Checking…');

	return (
		<div className="db-vanity-claim">
			<label className="db-vanity-field">
				<span className="db-vanity-prefix">discord.sh/</span>
				<input
					type="text"
					value={name}
					maxLength={32}
					placeholder="yourname"
					aria-label="Name to claim"
					autoComplete="off"
					spellCheck={false}
					onChange={(e) =>
						setName(e.target.value.toLowerCase().replace(/\s/g, ''))
					}
				/>
			</label>
			<p
				className={`db-vanity-hint ${check && !check.available ? 'db-vanity-no' : ''}`}
				aria-live="polite">
				{hint}
			</p>
			{check?.available && check.rent !== null && (
				<div className="db-vanity-claim-row">
					<ListingSelect
						listings={listings}
						value={listing}
						onChange={setListing}
						label="Point it at"
					/>
					<button
						type="button"
						className="db-btn db-btn-primary"
						disabled={busy || (free && !listing)}
						onClick={claim}>
						{busy
							? 'Claiming…'
							: free
								? 'Claim it'
								: `Claim for ${credits(check.rent)}`}
					</button>
				</div>
			)}
			{check?.available && free && !listing && (
				<p className="db-vanity-hint">
					This name has to point at one of your live listings.
				</p>
			)}
		</div>
	);
}

const SALE_DAYS = [1, 3, 7, 14, 30];

function SellForm({
	vanity,
	paidUntil,
	onListed,
	onClose,
}: {
	vanity: Vanity;
	paidUntil: string;
	onListed: () => void;
	onClose: () => void;
}) {
	const [price, setPrice] = useState('');
	// A sale must end before the paid time and its grace run out.
	const room = Math.floor(
		(Date.parse(plus(paidUntil, 7)) - Date.now()) / 86_400_000,
	);
	const lengths = SALE_DAYS.filter((d) => d <= room);
	const [days, setDays] = useState(
		lengths.includes(7) ? 7 : (lengths.at(-1) ?? 1),
	);
	const [busy, setBusy] = useState(false);
	const amount = Number(price);
	const valid = Number.isInteger(amount) && amount > 0;

	const sell = useCallback(async () => {
		setBusy(true);
		const res = await sellName(vanity.item_id, amount, days);
		setBusy(false);
		if (res.ok) {
			toast(
				`discord.sh/${vanity.name} is on the market for ${amount.toLocaleString('en')} KHash.`,
				'success',
			);
			onListed();
		} else toast(res.message, 'error');
	}, [vanity.item_id, vanity.name, amount, days, onListed]);

	return (
		<div className="db-vanity-sell" data-db-sell>
			<p className="db-meta">
				Listed on the kbve.com market, where the name is held in escrow
				until someone buys it. The buyer gets it with the{' '}
				{vanity.state === 'active'
					? 'rent paid up to ' + day(paidUntil)
					: 'rent as it stands'}
				; the market keeps 1%.
			</p>
			<div className="db-vanity-claim-row">
				<label className="db-vanity-price">
					<input
						type="number"
						min={1}
						step={1}
						inputMode="numeric"
						value={price}
						placeholder="Price"
						aria-label="Price in KHash"
						onChange={(e) => setPrice(e.target.value)}
					/>
					<span>KHash</span>
				</label>
				<select
					className="db-select"
					aria-label="How long to list it"
					value={days}
					onChange={(e) => setDays(Number(e.target.value))}>
					{lengths.map((d) => (
						<option key={d} value={d}>
							for {d} day{d === 1 ? '' : 's'}
						</option>
					))}
				</select>
				<button
					type="button"
					className="db-btn db-btn-primary"
					disabled={!valid || busy}
					onClick={sell}>
					{busy ? 'Listing…' : 'List it'}
				</button>
				<button type="button" className="db-btn" onClick={onClose}>
					Cancel
				</button>
			</div>
		</div>
	);
}

function Row({
	vanity,
	sale,
	listings,
	onChanged,
}: {
	vanity: Vanity;
	sale: Sale | undefined;
	listings: OwnedListing[];
	onChanged: () => void;
}) {
	const [selling, setSelling] = useState(false);
	const [months, setMonths] = useState(1);
	const [busy, setBusy] = useState(false);
	const [rent, setRent] = useState(vanity.rent);
	useEffect(() => setRent(vanity.rent), [vanity]);
	const free = rent === 0;
	const until = vanity.paid_until;
	const state =
		free && (vanity.state === 'grace' || vanity.state === 'held')
			? { label: 'No live listing', tone: 'bad' }
			: STATE[vanity.state];
	const works =
		vanity.state === 'active' || (!free && vanity.state === 'grace');

	const run = useCallback(
		async (action: () => ReturnType<typeof renewVanity>) => {
			setBusy(true);
			const res = await action();
			setBusy(false);
			toast(
				res.message ?? (res.success ? 'Done.' : 'That did not work.'),
				res.success ? 'success' : 'error',
			);
			if (res.price_changed) setRent(res.price_changed.rent);
			if (res.success || res.unknown) onChanged();
		},
		[onChanged],
	);

	return (
		<li className="db-vanity" data-db-vanity={vanity.name}>
			<div className="db-vanity-top">
				{works ? (
					<a className="db-vanity-name" href={`/${vanity.name}`}>
						discord.sh/{vanity.name}
					</a>
				) : (
					<span className="db-vanity-name">
						discord.sh/{vanity.name}
					</span>
				)}
				<span className={`db-status db-${state.tone}`}>
					{state.label}
				</span>
				{vanity.for_sale && (
					<span className="db-status db-wait">
						On the market
						{sale?.buy_now_price
							? ` for ${sale.buy_now_price.toLocaleString('en')} KHash`
							: ''}
					</span>
				)}
			</div>
			{free ? (
				<p className="db-meta">
					{vanity.state !== 'active' && until ? (
						<>
							Point it at a live listing by {day(plus(until, 37))}{' '}
							or it is released
						</>
					) : until ? (
						<>Granted until {day(until)}; no rent</>
					) : (
						<>No rent while it points at a live listing</>
					)}
				</p>
			) : (
				<p className="db-meta">
					{vanity.state === 'active' && until && (
						<>Paid until {day(until)}</>
					)}
					{vanity.state === 'grace' && until && (
						<>
							Rent was due {day(until)}; it stops working on{' '}
							{day(plus(until, 7))}
						</>
					)}
					{(vanity.state === 'held' || vanity.state === 'lapsed') &&
						until && (
							<>
								Not working; renew by {day(plus(until, 37))} or
								it is released
							</>
						)}
					{' · '}
					{credits(rent)} a month
				</p>
			)}
			<div className="db-vanity-actions">
				<ListingSelect
					listings={listings}
					value={vanity.listing_id}
					label={`Where discord.sh/${vanity.name} points`}
					disabled={busy}
					onChange={(id) =>
						void run(() => pointVanity(vanity.name, id))
					}
				/>
				{!free && (
					<>
						<select
							className="db-select"
							aria-label="Months to renew"
							value={months}
							disabled={busy}
							onChange={(e) => setMonths(Number(e.target.value))}>
							{[1, 3, 6, 12].map((m) => (
								<option key={m} value={m}>
									{m} month{m === 1 ? '' : 's'}
								</option>
							))}
						</select>
						<button
							type="button"
							className="db-btn"
							disabled={busy}
							onClick={() =>
								void run(() =>
									renewVanity(vanity.name, months, rent),
								)
							}>
							Renew for {credits(rent * months)}
						</button>
					</>
				)}
				{vanity.for_sale ? (
					<>
						<a
							className="db-btn"
							href={
								sale
									? marketListingUrl(sale.listing_id)
									: MARKET
							}
							target="_blank"
							rel="noopener noreferrer">
							View on the market
						</a>
						{sale && (
							<button
								type="button"
								className="db-btn"
								disabled={busy}
								onClick={async () => {
									setBusy(true);
									const res = await unsellName(
										sale.listing_id,
									);
									setBusy(false);
									toast(
										res.ok
											? `discord.sh/${vanity.name} is off the market.`
											: res.message,
										res.ok ? 'success' : 'error',
									);
									if (res.ok) onChanged();
								}}>
								Take it off the market
							</button>
						)}
					</>
				) : (
					vanity.state === 'active' &&
					!free && (
						<button
							type="button"
							className="db-btn"
							aria-expanded={selling}
							onClick={() => setSelling((v) => !v)}>
							Sell
						</button>
					)
				)}
			</div>
			{selling && !vanity.for_sale && until && (
				<SellForm
					vanity={vanity}
					paidUntil={until}
					onClose={() => setSelling(false)}
					onListed={() => {
						setSelling(false);
						onChanged();
					}}
				/>
			)}
		</li>
	);
}

export function VanityPanel({ listings }: { listings: OwnedListing[] }) {
	const [state, setState] = useState<
		Vanity[] | 'loading' | 'unavailable' | 'anon'
	>('loading');
	const [sales, setSales] = useState<Map<string, Sale>>(new Map());
	const load = useCallback(() => {
		void myVanities().then((v) => {
			setState(v);
			if (Array.isArray(v) && v.some((n) => n.for_sale))
				void myNameSales().then(setSales);
		});
	}, []);
	useEffect(load, [load]);

	// Before the vanity migration there is nothing to offer.
	if (state === 'loading' || state === 'unavailable' || state === 'anon')
		return null;
	const pointable = listings.filter((l) => l.status === 1 || l.status === 2);

	return (
		<section className="db-vanities" aria-labelledby="db-vanities-title">
			<h2 id="db-vanities-title">Your names</h2>
			<p className="db-lede">
				A name gives your listing a short link,{' '}
				<code>discord.sh/yourname</code>, and <code>/join</code> after
				it goes straight to your invite. A name of six or more
				characters costs nothing and stays yours while it points at a
				live listing, up to 3 an account; pointing at nothing for 37
				days releases it. Shorter names are paid monthly in credits and
				are yours to sell on the kbve.com market; whoever buys one gets
				the paid time too. A name that poses as a brand, a person or
				another community can be taken back by staff, with any unused
				rent refunded.
			</p>
			{state.length > 0 && (
				<ul className="db-vanity-list">
					{state.map((v) => (
						<Row
							key={v.name}
							vanity={v}
							sale={sales.get(v.name)}
							listings={pointable}
							onChanged={load}
						/>
					))}
				</ul>
			)}
			<Claim listings={pointable} onClaimed={load} />
		</section>
	);
}
