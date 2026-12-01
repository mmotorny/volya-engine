// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

const MAGIC = new Uint8Array([0x56, 0x4c, 0x4f, 0x47, 0x01]); // "VLOG\x01"
const MIN_ENVELOPE_BYTES = 94; // 5 (magic) + 65 (P-256 pub) + 12 (IV) + 16 (GCM tag)
const MAX_ENVELOPE_BYTES = 2 * 1024 * 1024; // 2 MiB
const LOG_TTL_SECONDS = 7 * 24 * 60 * 60; // 7 days
const MAX_LIST_KEYS = 1000;

const RATE_WINDOW_MS = 60 * 1000;
const RATE_MAX_POSTS = 10;
const MAX_RATE_BUCKETS = 4096;

// Per-isolate sliding-window timestamps keyed only in memory by client IP.
// Client IPs and headers are never persisted to KV or written to console.
const rateBuckets = new Map();

export function resetRateLimitsForTest() {
    rateBuckets.clear();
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

function allowRateLimit(ipKey, nowMs = Date.now()) {
    const cutoff = nowMs - RATE_WINDOW_MS;
    if (rateBuckets.size >= MAX_RATE_BUCKETS && !rateBuckets.has(ipKey)) {
        for (const [key, timestamps] of rateBuckets) {
            const active = timestamps.filter((t) => t > cutoff);
            if (active.length === 0) {
                rateBuckets.delete(key);
            } else {
                rateBuckets.set(key, active);
            }
        }
        if (rateBuckets.size >= MAX_RATE_BUCKETS) {
            const oldestKey = rateBuckets.keys().next().value;
            if (oldestKey !== undefined) {
                rateBuckets.delete(oldestKey);
            }
        }
    }

    const previous = rateBuckets.get(ipKey) ?? [];
    const active = previous.filter((t) => t > cutoff);
    if (active.length >= RATE_MAX_POSTS) {
        rateBuckets.set(ipKey, active);
        return false;
    }
    active.push(nowMs);
    rateBuckets.set(ipKey, active);
    return true;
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

    const ipKey = request.headers.get("CF-Connecting-IP") ?? "unknown";
    if (!allowRateLimit(ipKey)) {
        return jsonResponse(
            { error: "rate limit exceeded" },
            429,
            { ...cors, "Retry-After": "60" },
        );
    }

    const contentLengthHeader = request.headers.get("Content-Length");
    if (contentLengthHeader !== null && /^\d+$/.test(contentLengthHeader.trim())) {
        const declaredLength = Number(contentLengthHeader.trim());
        if (declaredLength > MAX_ENVELOPE_BYTES) {
            return jsonResponse({ error: "payload too large" }, 413, cors);
        }
        if (declaredLength < MIN_ENVELOPE_BYTES) {
            return jsonResponse({ error: "payload too short" }, 400, cors);
        }
    }

    const buffer = await request.arrayBuffer();
    const bytes = new Uint8Array(buffer);
    if (bytes.byteLength > MAX_ENVELOPE_BYTES) {
        return jsonResponse({ error: "payload too large" }, 413, cors);
    }
    if (bytes.byteLength < MIN_ENVELOPE_BYTES) {
        return jsonResponse({ error: "payload too short" }, 400, cors);
    }

    for (let i = 0; i < MAGIC.length; i += 1) {
        if (bytes[i] !== MAGIC[i]) {
            return jsonResponse({ error: "invalid envelope magic" }, 400, cors);
        }
    }
    if (bytes[5] !== 0x04) {
        return jsonResponse({ error: "invalid ephemeral public key" }, 400, cors);
    }

    try {
        await crypto.subtle.importKey(
            "raw",
            bytes.subarray(5, 70),
            { name: "ECDH", namedCurve: "P-256" },
            false,
            [],
        );
    } catch {
        return jsonResponse({ error: "invalid ephemeral public key" }, 400, cors);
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
