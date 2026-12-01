// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Real envelopes stay under 63 KiB (Fetch's 64 KiB keepalive quota,
// docs/architecture/diagnostics.md); anything larger isn't the app's.
export const MAX_ENVELOPE_BYTES = 64 * 1024;
const LOG_TTL_SECONDS = 7 * 24 * 60 * 60; // 7 days
const MAX_LIST_KEYS = 1000;

export const RATE_WINDOW_MS = 60 * 1000;
export const RATE_MAX_POSTS = 10;

// The upload rate limit: one Durable Object per client IP (`idFromName`), so
// it holds across Cloudflare's edge, where the Workers rate-limiting binding
// counts per location and only approximately (documented). The window's
// timestamps live only in the object's memory, never in its storage, KV or
// the console; an object is evicted only after 70-140 s without requests
// (documented), longer than the window, so eviction drops no live timestamp.
export class UploadRateLimiter {
    constructor() {
        this.timestamps = [];
    }

    // 204 when the upload is allowed (and counted), 429 when over the limit.
    async fetch() {
        const nowMs = Date.now();
        const cutoff = nowMs - RATE_WINDOW_MS;
        this.timestamps = this.timestamps.filter((t) => t > cutoff);
        if (this.timestamps.length >= RATE_MAX_POSTS) {
            return new Response(null, { status: 429 });
        }
        this.timestamps.push(nowMs);
        return new Response(null, { status: 204 });
    }
}

// Whether this client may upload now; throws when the limiter can't answer.
async function allowUpload(env, ipKey) {
    const namespace = env.UPLOAD_RATE_LIMITER;
    const stub = namespace.get(namespace.idFromName(ipKey));
    const response = await stub.fetch("https://upload-rate-limiter/allow", { method: "POST" });
    if (response.status === 204) {
        return true;
    }
    if (response.status === 429) {
        return false;
    }
    throw new Error(`rate limiter answered ${response.status}`);
}

// The body, or null once it exceeds `maxBytes` (read no further).
async function readCapped(request, maxBytes) {
    if (request.body === null) {
        return new Uint8Array(0);
    }
    const reader = request.body.getReader();
    const chunks = [];
    let total = 0;
    for (;;) {
        const { done, value } = await reader.read();
        if (done) {
            break;
        }
        total += value.byteLength;
        if (total > maxBytes) {
            await reader.cancel();
            return null;
        }
        chunks.push(value);
    }
    const bytes = new Uint8Array(total);
    let offset = 0;
    for (const chunk of chunks) {
        bytes.set(chunk, offset);
        offset += chunk.byteLength;
    }
    return bytes;
}

function isAllowedOrigin(origin) {
    if (typeof origin !== "string" || origin.length === 0) {
        return false;
    }
    if (origin === "https://mmotorny.github.io") {
        return true;
    }
    let url;
    try {
        url = new URL(origin);
    } catch {
        return false;
    }
    if (url.protocol !== "http:") {
        return false;
    }
    if (url.hostname !== "127.0.0.1" && url.hostname !== "localhost") {
        return false;
    }
    return url.origin === origin;
}

function corsHeaders(origin) {
    const headers = {
        Vary: "Origin",
        "Cross-Origin-Resource-Policy": "cross-origin",
    };
    if (isAllowedOrigin(origin)) {
        headers["Access-Control-Allow-Origin"] = origin;
    }
    return headers;
}

function jsonResponse(body, status, extraHeaders = {}) {
    return new Response(JSON.stringify(body), {
        status,
        headers: {
            "Content-Type": "application/json; charset=utf-8",
            "Cache-Control": "no-store",
            ...extraHeaders,
        },
    });
}

async function verifyAdminToken(request, env) {
    const expected = env?.ADMIN_TOKEN;
    if (typeof expected !== "string" || expected.length === 0) {
        return false;
    }
    const auth = request.headers.get("Authorization") ?? "";
    if (!auth.startsWith("Bearer ")) {
        return false;
    }
    const provided = auth.slice("Bearer ".length);
    if (provided.length === 0) {
        return false;
    }
    const encoder = new TextEncoder();
    const [providedDigest, expectedDigest] = await Promise.all([
        crypto.subtle.digest("SHA-256", encoder.encode(provided)),
        crypto.subtle.digest("SHA-256", encoder.encode(expected)),
    ]);
    const a = new Uint8Array(providedDigest);
    const b = new Uint8Array(expectedDigest);
    let diff = 0;
    for (let i = 0; i < a.length; i += 1) {
        diff |= a[i] ^ b[i];
    }
    return diff === 0;
}

async function handlePostLogs(request, env) {
    const origin = request.headers.get("Origin") ?? "";
    if (!isAllowedOrigin(origin)) {
        return jsonResponse({ error: "forbidden origin" }, 403, corsHeaders(origin));
    }
    const cors = corsHeaders(origin);

    const contentLengthHeader = request.headers.get("Content-Length");
    if (contentLengthHeader !== null && /^\d+$/.test(contentLengthHeader.trim())) {
        const declaredLength = Number(contentLengthHeader.trim());
        if (declaredLength > MAX_ENVELOPE_BYTES) {
            return jsonResponse({ error: "payload too large" }, 413, cors);
        }
    }

    const ipKey = request.headers.get("CF-Connecting-IP") ?? "unknown";
    let allowed;
    try {
        allowed = await allowUpload(env, ipKey);
    } catch {
        // The free plan's daily Durable Object quota spent, or the object
        // failed: refuse rather than relay without a limit (the page keeps
        // the envelope and retries).
        return jsonResponse({ error: "unavailable" }, 503, { ...cors, "Retry-After": "60" });
    }
    if (!allowed) {
        return jsonResponse(
            { error: "rate limit exceeded" },
            429,
            { ...cors, "Retry-After": "60" },
        );
    }

    const bytes = await readCapped(request, MAX_ENVELOPE_BYTES);
    if (bytes === null) {
        return jsonResponse({ error: "payload too large" }, 413, cors);
    }
    if (bytes.length === 0) {
        return jsonResponse({ error: "empty payload" }, 400, cors);
    }

    const key = `logs:${Date.now()}:${crypto.randomUUID().slice(0, 8)}`;
    await env.LOGS.put(key, bytes, {
        expirationTtl: LOG_TTL_SECONDS,
        metadata: { bytes: bytes.byteLength },
    });
    return jsonResponse({ ok: true, key }, 201, cors);
}

async function handleListLogs(env) {
    const keys = [];
    let cursor = undefined;
    while (keys.length < MAX_LIST_KEYS) {
        const page = await env.LOGS.list(
            cursor === undefined
                ? { prefix: "logs:" }
                : { prefix: "logs:", cursor },
        );
        for (const entry of page.keys ?? []) {
            keys.push({
                name: entry.name,
                bytes: entry.metadata?.bytes ?? null,
                expiration: entry.expiration ?? null,
            });
            if (keys.length >= MAX_LIST_KEYS) {
                break;
            }
        }
        if (page.list_complete || !page.cursor) {
            break;
        }
        cursor = page.cursor;
    }
    return jsonResponse({ keys }, 200);
}

function decodeLogKey(rawSegment) {
    if (rawSegment.length === 0) {
        return null;
    }
    let decoded;
    try {
        decoded = decodeURIComponent(rawSegment);
    } catch {
        return null;
    }
    if (!decoded.startsWith("logs:") || decoded.length <= "logs:".length) {
        return null;
    }
    return decoded;
}

export default {
    async fetch(request, env) {
        const url = new URL(request.url);
        const { pathname } = url;
        const { method } = request;

        if (pathname === "/v1/logs") {
            if (method === "OPTIONS") {
                const origin = request.headers.get("Origin") ?? "";
                return new Response(null, {
                    status: 204,
                    headers: {
                        ...corsHeaders(origin),
                        "Access-Control-Allow-Methods": "POST, OPTIONS",
                        "Access-Control-Allow-Headers": "Content-Type",
                        "Access-Control-Max-Age": "86400",
                    },
                });
            }
            if (method === "POST") {
                return handlePostLogs(request, env);
            }
            if (method === "GET") {
                if (!(await verifyAdminToken(request, env))) {
                    return jsonResponse({ error: "unauthorized" }, 401);
                }
                return handleListLogs(env);
            }
            return jsonResponse({ error: "not found" }, 404);
        }

        if (pathname.startsWith("/v1/logs/")) {
            if (method !== "GET" && method !== "DELETE") {
                return jsonResponse({ error: "not found" }, 404);
            }
            if (!(await verifyAdminToken(request, env))) {
                return jsonResponse({ error: "unauthorized" }, 401);
            }
            const key = decodeLogKey(pathname.slice("/v1/logs/".length));
            if (key === null) {
                return jsonResponse({ error: "invalid key" }, 400);
            }
            if (method === "GET") {
                const body = await env.LOGS.get(key, { type: "arrayBuffer" });
                if (body === null) {
                    return jsonResponse({ error: "not found" }, 404);
                }
                return new Response(body, {
                    status: 200,
                    headers: {
                        "Content-Type": "application/octet-stream",
                        "Cache-Control": "no-store",
                    },
                });
            }
            await env.LOGS.delete(key);
            return jsonResponse({ deleted: true }, 200);
        }

        return jsonResponse({ error: "not found" }, 404);
    },
};
