const MOVES = [
	'Ask a question you have been saving for the right moment.',
	'Invite someone to play a round with you.',
	'Send a kind message without waiting for a reason.',
	'Take ten quiet minutes before making a plan.',
	'Let someone else choose the next game or activity.',
	'Say what you need in one honest sentence.',
	'Notice a small win and tell someone about it.',
	'Make room for a conversation without an agenda.',
	'Choose one thing to finish and let the rest wait.',
	'Check in with a friend you have not heard from lately.',
	'Leave a little space for an unexpected invitation.',
] as const;

export const SIGNS = [
	{
		slug: 'aries',
		name: 'Aries',
		notes: [
			'Your energy is useful when it gives someone else room to join in.',
			'Take the first step, then pause long enough to hear an answer.',
			'A friendly challenge can turn into a good conversation today.',
			'You do not have to win every round to enjoy playing together.',
			'The brave move may be saying exactly what you hope for.',
		],
	},
	{
		slug: 'taurus',
		name: 'Taurus',
		notes: [
			'A familiar routine can feel new when you invite someone into it.',
			'Let comfort be a starting point, not a reason to stay still.',
			'Your steady pace may be just what a conversation needs.',
			'Save a little time for something that feels good and costs nothing.',
			'You can change your mind without losing your footing.',
		],
	},
	{
		slug: 'gemini',
		name: 'Gemini',
		notes: [
			'One curious question could take the conversation somewhere new.',
			'You have plenty to say; leave space for the surprising reply.',
			'Try sharing the thought you almost kept to yourself.',
			'A change of plans might be the best part of the day.',
			'Follow a small curiosity without needing to know where it leads.',
		],
	},
	{
		slug: 'cancer',
		name: 'Cancer',
		notes: [
			'Care can look like asking for company, not only offering it.',
			'Choose a place or activity that helps you feel at ease.',
			'You can be kind and still keep a boundary today.',
			'An old memory might make a lovely story to share.',
			'Let somebody know when their presence makes the day lighter.',
		],
	},
	{
		slug: 'leo',
		name: 'Leo',
		notes: [
			'Your warmth is at its best when everyone gets a turn.',
			'Share something you enjoy without making it a performance.',
			'Give a little applause to someone who usually goes unnoticed.',
			'A playful invitation may land better than a grand plan.',
			'Being seen feels good; seeing someone else can feel even better.',
		],
	},
	{
		slug: 'virgo',
		name: 'Virgo',
		notes: [
			'Leave one small thing imperfect and enjoy the time it gives back.',
			'Your attention to detail can make someone feel understood.',
			'A simple plan is enough; you can work out the rest together.',
			'Listen for what someone means, not only what they say.',
			'The useful answer might be a question rather than a fix.',
		],
	},
	{
		slug: 'libra',
		name: 'Libra',
		notes: [
			'Your own preference deserves a place in the plan.',
			'Pick what sounds fun before asking everyone else to decide.',
			'A gentle disagreement can still lead to a good afternoon.',
			'You can bring people together without carrying every decision.',
			'An honest answer is often kinder than an easy yes.',
		],
	},
	{
		slug: 'scorpio',
		name: 'Scorpio',
		notes: [
			'A deeper conversation can begin with a light question.',
			'Share a little of what matters to you and see what comes back.',
			'You do not need to know everything to enjoy the moment.',
			'Give trust time to grow instead of testing it all at once.',
			'Your focus can make a shared game feel like an adventure.',
		],
	},
	{
		slug: 'sagittarius',
		name: 'Sagittarius',
		notes: [
			'A small detour may be enough adventure for today.',
			'Tell someone about the idea that has you looking ahead.',
			'Your optimism works best when you notice where others are starting.',
			'Try a new game before deciding whether you are good at it.',
			'Freedom can include making a plan with someone else.',
		],
	},
	{
		slug: 'capricorn',
		name: 'Capricorn',
		notes: [
			'You have done enough to earn a little unplanned fun.',
			'Progress is easier to notice when you share it with someone.',
			'A good connection does not need a useful outcome.',
			'Let a playful pause count as part of the day.',
			'Ask for help with one thing you usually carry alone.',
		],
	},
	{
		slug: 'aquarius',
		name: 'Aquarius',
		notes: [
			'Your unusual idea might be exactly what makes today memorable.',
			'Invite someone into your train of thought before it speeds away.',
			'A new perspective is easier to find when you listen closely.',
			'Choose a shared experiment over a perfect explanation.',
			'Being independent does not mean doing everything alone.',
		],
	},
	{
		slug: 'pisces',
		name: 'Pisces',
		notes: [
			'Give a daydream a small, practical first step.',
			'Your imagination can turn an ordinary moment into a story.',
			'Check what you need before taking on someone else’s mood.',
			'A gentle invitation may be enough to open a door.',
			'Let play be play; it does not have to mean more today.',
		],
	},
] as const;

export type Sign = (typeof SIGNS)[number];

export function localDateKey(date: Date): string {
	const year = date.getFullYear();
	const month = String(date.getMonth() + 1).padStart(2, '0');
	const day = String(date.getDate()).padStart(2, '0');
	return `${year}-${month}-${day}`;
}

export function dailyReading(sign: Sign, date: Date) {
	const day = Math.floor(
		Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) /
			86_400_000,
	);
	const signIndex = SIGNS.indexOf(sign);
	return {
		note: sign.notes[(day + signIndex) % sign.notes.length],
		move: MOVES[(day + signIndex * 3) % MOVES.length],
	};
}
