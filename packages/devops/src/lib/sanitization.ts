import { JSDOM } from 'jsdom';
import DOMPurify from 'dompurify';
import { marked } from 'marked';

const ULID_REGEX = /^[0123456789ABCDEFGHJKMNPQRSTVWXYZ]{26}$/;

export function _isULID(ulid: string): boolean {
	if (typeof ulid !== 'string') {
		return false;
	}
	if (ulid.length !== 26) {
		return false;
	}
	return ULID_REGEX.test(ulid.toUpperCase());
}

export async function markdownToJsonSafeString(
	markdownContent: string,
): Promise<string> {
	if (typeof markdownContent !== 'string') return '""';
	const htmlContent = await marked.parse(markdownContent);
	const window = new JSDOM('').window;
	const DOMPurifyInstance = DOMPurify(window);
	const sanitizedHtmlContent = DOMPurifyInstance.sanitize(htmlContent);
	window.document.body.innerHTML = sanitizedHtmlContent;
	const textContent = (window.document.body.textContent || '').trim();
	return JSON.stringify(textContent);
}

export function stripNonAlphanumeric(text: string): string {
	if (typeof text !== 'string') return '';
	return text.replace(/[^a-zA-Z0-9 .]/g, '');
}

export async function markdownToJsonSafeStringThenStrip(
	text: string,
): Promise<string> {
	const jsonSafeString = await markdownToJsonSafeString(text);
	const strippedString = stripNonAlphanumeric(jsonSafeString);
	return strippedString;
}

export async function _md2json(markdownContent: string): Promise<string> {
	return await markdownToJsonSafeString(markdownContent);
}

export async function __md2json(markdownContent: string): Promise<string> {
	return await markdownToJsonSafeStringThenStrip(markdownContent);
}

export function _title(title: string): string {
	if (typeof title !== 'string') return '';
	const truncatedTitle = title.slice(0, 64);

	// eslint-disable-next-line no-useless-escape
	const cleanedTitle = truncatedTitle.replace(/[^a-zA-Z0-9.\- \[\]]/g, '');

	return cleanedTitle.trim();
}

export function _md_safe_row(row: string): string {
	if (typeof row !== 'string') return '';
	const mdSafeRow = row
		.replace(/\\/g, '\\\\')
		.replace(/\|/g, '\\|')
		.replace(/_/g, '\\_')
		.replace(/\*/g, '\\*')
		.replace(/\[/g, '\\[')
		.replace(/\]/g, '\\]')
		.replace(/\(/g, '\\(')
		.replace(/\)/g, '\\)');

	return mdSafeRow;
}

export function sanitizePort(
	port: number,
	additionalRestrictedPorts: number[] = [],
): number {
	const defaultRestrictedPorts = [443, 80, 22];
	const restrictedPorts = [
		...defaultRestrictedPorts,
		...additionalRestrictedPorts,
	];

	if (!Number.isInteger(port) || port < 1 || port > 65535) {
		throw new Error(
			'Invalid port number. Port must be a number between 1 and 65535.',
		);
	}

	if (restrictedPorts.includes(port)) {
		throw new Error(`Port ${port} is restricted and cannot be used.`);
	}

	return port;
}

export function sanitizeContainerName(name: string): string {
	const sanitizedName = name.replace(/[^a-zA-Z0-9_]/g, '');

	if (!sanitizedName || sanitizedName.length === 0) {
		throw new Error(
			'Invalid container name. Container name must be alphanumeric and can include underscores.',
		);
	}

	return sanitizedName;
}

export function sanitizeContainerImage(image: string): string {
	const sanitizedImage = image.replace(/[^a-zA-Z0-9_:/.]/g, '');

	if (!sanitizedImage || sanitizedImage.length === 0) {
		throw new Error(
			'Invalid container image name. Image name must be alphanumeric and can include underscores, slashes, colons, and periods.',
		);
	}

	return sanitizedImage;
}
