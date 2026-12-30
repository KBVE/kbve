export function Bar({ className = '' }: { className?: string }) {
	return <div className={`animate-pulse rounded bg-zinc-800 ${className}`} />;
}
