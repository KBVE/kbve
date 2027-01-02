import {
	_isULID,
	markdownToJsonSafeString,
	markdownToJsonSafeStringThenStrip,
	_md2json,
	__md2json,
} from './sanitization';

interface FunctionParameter {
	type: string;
	properties: {
		[key: string]: {
			type: string;
			description: string;
		};
	};
	required: string[];
}

interface ToolFunction {
	name: string;
	description: string;
	parameters: FunctionParameter;
}

interface Tool {
	type: string;
	function: ToolFunction;
}

interface PathwayAction {
	condition: string;
	action: string;
}

interface Pathways {
	[key: string]: {
		prompt: string;
		next: PathwayAction[];
	};
}

interface PromptItem {
	name: string;
	description: string;
	items: string[];
	task: string;
	tools: Tool[];
	output: string;
	pathways: Pathways;
	ulid: string;
}

interface PromptEngine {
	key: {
		[key: string]: PromptItem;
	};
}

export interface GroqResponse {
	choices?: {
		message?: {
			content?: string;
		};
	}[];
	[key: string]: unknown;
}

const sanitizationFunctions: {
	[key: number]: (text: string) => Promise<string>;
} = {
	1: markdownToJsonSafeString,
	2: markdownToJsonSafeStringThenStrip,
	3: _md2json,
	4: __md2json,
};

export async function _prompt(ulid: string): Promise<PromptItem> {
	if (!_isULID(ulid)) {
		throw new Error(`Invalid ULID: ${ulid}`);
	}

	try {
		const res = await fetch('https://kbve.com/api/prompt/engine.json');
		if (!res.ok) throw new Error(`HTTP error! status: ${res.status}`);
		const response = (await res.json()) as PromptEngine;
		const data = response.key;

		const prompt = data[ulid];

		if (!prompt) {
			throw new Error(`Prompt with ULID ${ulid} not found`);
		}

		return prompt;
	} catch (error) {
		console.error(`Error fetching prompt for ULID ${ulid}:`, error);
		throw error;
	}
}

export function _headers(kbve_api?: string): Record<string, string> {
	const headers: Record<string, string> = {
		'Content-Type': 'application/json',
	};

	if (kbve_api) {
		headers['Authorization'] = `Bearer ${kbve_api}`;
	}

	return headers;
}

export async function _post<T>(
	url: string,
	payload: object,
	headers: Record<string, string>,
): Promise<T> {
	try {
		const response = await fetch(url, {
			method: 'POST',
			headers,
			body: JSON.stringify(payload),
		});

		if (!response.ok) {
			throw new Error(`HTTP error! status: ${response.status}`);
		}

		return (await response.json()) as T;
	} catch (error) {
		console.error(`Error making POST request to ${url}:`, error);
		throw error;
	}
}

export async function _message(
	message: string,
	level: number,
): Promise<string> {
	if (sanitizationFunctions[level]) {
		return await sanitizationFunctions[level](message);
	}
	return message;
}

export async function _groq(
	system: string,
	message: string,
	kbve_api: string,
	model: string,
	sanitizationLevel: number,
): Promise<GroqResponse> {
	try {
		const headers = _headers(kbve_api);

		if (_isULID(system)) {
			const prompt = await _prompt(system);
			system = prompt.task;
		}

		message = await _message(message, sanitizationLevel);

		const payload = {
			system,
			message,
			model,
		};

		const apiResponse = await _post<GroqResponse>(
			'https://rust.kbve.com/api/v1/call_groq',
			payload,
			headers,
		);
		return apiResponse;
	} catch (error) {
		console.error('Error processing groq request:', error);
		throw error;
	}
}
