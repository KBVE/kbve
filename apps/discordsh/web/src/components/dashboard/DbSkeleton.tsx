/** Placeholder rows the height of real listing rows, shown until the session answers. */
export function DbSkeleton({ rows = 2 }: { rows?: number }) {
	return (
		<ul className="db-list db-skel" aria-busy="true" aria-label="Loading">
			{Array.from({ length: rows }, (_, i) => (
				<li key={i} className="db-item" aria-hidden="true">
					<div className="db-row">
						<span className="db-icon" />
						<div className="db-text">
							<div className="db-name-line">
								<span className="db-skel-bar db-name" />
							</div>
							<p className="db-summary">
								<span className="db-skel-bar" />
							</p>
							<p className="db-meta">
								<span className="db-skel-bar db-skel-short" />
							</p>
						</div>
						<div className="db-actions">
							<span className="db-btn db-skel-btn" />
						</div>
					</div>
				</li>
			))}
		</ul>
	);
}
