/** Requests a `/dashboard/...` path as the signed-in user; the caller owns base URL, token and timeout. */
export type DashGet = (path: string, init?: RequestInit) => Promise<Response>;
