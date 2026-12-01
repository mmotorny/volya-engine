// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

import assert from "node:assert/strict";
import test from "node:test";

import worker, {
    MAX_ENVELOPE_BYTES,
    RATE_MAX_POSTS,
    RATE_WINDOW_MS,
    UploadRateLimiter,
} from "./worker.js";

const HKDF_INFO = new TextEncoder().encode("volya-engine-log-v1");

// A Durable Object namespace as Cloudflare's runtime presents it: one object
// per name, shared by every isolate and location that asks for it.
function createMockDurableObjectNamespace(objectClass) {
    const objects = new Map();
    const namespace = {
        objects,
        idFromName(name) {
            return { name };
        },
        get(id) {
            return {
                async fetch(input, init) {
                    if (!objects.has(id.name)) {
                        objects.set(id.name, new objectClass({}, {}));
                    }
                    return objects.get(id.name).fetch(new Request(input, init));
                },
            };
        },
    };
    return namespace;
}

function createMockEnv(adminToken = "a".repeat(64), limiter = undefined) {
    const store = new Map();
    return {
        ADMIN_TOKEN: adminToken,
        UPLOAD_RATE_LIMITER: limiter ?? createMockDurableObjectNamespace(UploadRateLimiter),
        store,
        LOGS: {
            async put(key, value, options = {}) {
                const copy = new Uint8Array(
                    value instanceof ArrayBuffer
                        ? value
                        : value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength),
                );
                store.set(key, {
                    bytes: copy,
                    expirationTtl: options.expirationTtl ?? null,
                    metadata: options.metadata ?? null,
                });
            },
            async get(key, options = {}) {
                const entry = store.get(key);
                if (!entry) {
                    return null;
                }
                if (options.type === "arrayBuffer") {
                    return entry.bytes.buffer.slice(
                        entry.bytes.byteOffset,
                        entry.bytes.byteOffset + entry.bytes.byteLength,
                    );
                }
                return entry.bytes;
            },
            async delete(key) {
                store.delete(key);
            },
            async list({ prefix = "", cursor } = {}) {
                const matching = [...store.entries()]
                    .filter(([k]) => k.startsWith(prefix))
                    .sort(([a], [b]) => a.localeCompare(b));
                const pageSize = 2;
                const start = cursor ? Number(cursor) : 0;
                const slice = matching.slice(start, start + pageSize);
                const next = start + slice.length;
                return {
                    keys: slice.map(([name, entry]) => ({
                        name,
                        expiration: 1800000000,
                        metadata: entry.metadata,
                    })),
                    list_complete: next >= matching.length,
                    cursor: next < matching.length ? String(next) : undefined,
                };
            },
        },
    };
}

function pushVarint(out, n) {
    let v = n;
    while (v >= 0x80) {
        out.push((v & 0x7f) | 0x80);
        v >>>= 7;
    }
    out.push(v);
}

function encodeEnvelopeProto(ephemeralPubRaw, iv, ciphertextAndTag) {
    const out = [];
    for (const [tag, field] of [
        [1, ephemeralPubRaw],
        [2, iv],
        [3, ciphertextAndTag],
    ]) {
        out.push((tag << 3) | 2);
        pushVarint(out, field.byteLength);
        for (let i = 0; i < field.byteLength; i += 1) {
            out.push(field[i]);
        }
    }
    return new Uint8Array(out);
}

export async function sealWebCrypto(recipientPubRaw, plaintext) {
    const recipientKey = await crypto.subtle.importKey(
        "raw",
        recipientPubRaw,
        { name: "ECDH", namedCurve: "P-256" },
        false,
        [],
    );
    const ephemeral = await crypto.subtle.generateKey(
        { name: "ECDH", namedCurve: "P-256" },
        true,
        ["deriveBits"],
    );
    const ephemeralPubRaw = new Uint8Array(
        await crypto.subtle.exportKey("raw", ephemeral.publicKey),
    );
    const sharedBits = await crypto.subtle.deriveBits(
        { name: "ECDH", public: recipientKey },
        ephemeral.privateKey,
        256,
    );
    const hkdfKey = await crypto.subtle.importKey(
        "raw",
        sharedBits,
        "HKDF",
        false,
        ["deriveKey"],
    );
    const salt = new Uint8Array(130);
    salt.set(ephemeralPubRaw, 0);
    salt.set(recipientPubRaw, 65);
    const aesKey = await crypto.subtle.deriveKey(
        {
            name: "HKDF",
            hash: "SHA-256",
            salt,
            info: HKDF_INFO,
        },
        hkdfKey,
        { name: "AES-GCM", length: 256 },
        false,
        ["encrypt"],
    );
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const ciphertextAndTag = new Uint8Array(
        await crypto.subtle.encrypt(
            { name: "AES-GCM", iv, additionalData: ephemeralPubRaw, tagLength: 128 },
            aesKey,
            plaintext,
        ),
    );
    return encodeEnvelopeProto(ephemeralPubRaw, iv, ciphertextAndTag);
}

async function generateRecipientPubRaw() {
    const kp = await crypto.subtle.generateKey(
        { name: "ECDH", namedCurve: "P-256" },
        true,
        ["deriveBits"],
    );
    return new Uint8Array(await crypto.subtle.exportKey("raw", kp.publicKey));
}

test("CORS preflight echoes allowed origins and rejects lookalikes", async () => {
    const env = createMockEnv();
    for (const origin of [
        "https://mmotorny.github.io",
        "http://127.0.0.1:8080",
        "http://localhost:3000",
        "http://localhost",
    ]) {
        const res = await worker.fetch(
            new Request("https://volya-engine.example/v1/logs", {
                method: "OPTIONS",
                headers: { Origin: origin },
            }),
            env,
        );
        assert.equal(res.status, 204);
        assert.equal(res.headers.get("Access-Control-Allow-Origin"), origin);
        assert.equal(res.headers.get("Vary"), "Origin");
        assert.equal(res.headers.get("Cross-Origin-Resource-Policy"), "cross-origin");
        assert.equal(res.headers.get("Access-Control-Allow-Methods"), "POST, OPTIONS");
    }

    for (const disallowed of [
        "https://evil.example",
        "http://localhost.evil.example",
        "https://localhost:3000",
    ]) {
        const opt = await worker.fetch(
            new Request("https://volya-engine.example/v1/logs", {
                method: "OPTIONS",
                headers: { Origin: disallowed },
            }),
            env,
        );
        assert.equal(opt.status, 204);
        assert.equal(opt.headers.get("Access-Control-Allow-Origin"), null);

        const post = await worker.fetch(
            new Request("https://volya-engine.example/v1/logs", {
                method: "POST",
                headers: { Origin: disallowed },
                body: new Uint8Array([0x0a, 0x01, 0x00]),
            }),
            env,
        );
        assert.equal(post.status, 403);
    }
});

test("POST /v1/logs acts as a format-agnostic opaque relay enforcing only non-empty and <= 64 KiB limits", async () => {
    const env = createMockEnv();
    const recipientPub = await generateRecipientPubRaw();
    const validEnvelope = await sealWebCrypto(
        recipientPub,
        new Uint8Array([0x01, 0x00, 0x00, 0xff, 0xff]),
    );

    // Empty body rejected with 400
    const emptyRes = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs", {
            method: "POST",
            headers: {
                Origin: "https://mmotorny.github.io",
                "CF-Connecting-IP": "198.51.100.1",
            },
            body: new Uint8Array(0),
        }),
        env,
    );
    assert.equal(emptyRes.status, 400);
    assert.equal(emptyRes.headers.get("Access-Control-Allow-Origin"), "https://mmotorny.github.io");

    // Content-Length > 64 KiB rejected immediately with 413
    const declaredHuge = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs", {
            method: "POST",
            headers: {
                Origin: "https://mmotorny.github.io",
                "CF-Connecting-IP": "198.51.100.1",
                "Content-Length": String(MAX_ENVELOPE_BYTES + 1),
            },
            body: validEnvelope,
        }),
        env,
    );
    assert.equal(declaredHuge.status, 413);

    // Actual body > 64 KiB rejected with 413
    const hugeBody = new Uint8Array(MAX_ENVELOPE_BYTES + 1);
    hugeBody.set(validEnvelope, 0);
    const actualHuge = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs", {
            method: "POST",
            headers: {
                Origin: "https://mmotorny.github.io",
                "CF-Connecting-IP": "198.51.100.1",
            },
            body: hugeBody,
        }),
        env,
    );
    assert.equal(actualHuge.status, 413);
    assert.equal(env.store.size, 0);

    // Exactly 64 KiB, streamed without Content-Length, is accepted
    assert.equal(MAX_ENVELOPE_BYTES, 64 * 1024);
    const atCap = new Uint8Array(MAX_ENVELOPE_BYTES).fill(0x5a);
    const atCapRes = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs", {
            method: "POST",
            headers: {
                Origin: "https://mmotorny.github.io",
                "CF-Connecting-IP": "198.51.100.1",
            },
            body: new Blob([atCap.subarray(0, 1000), atCap.subarray(1000)]).stream(),
            duplex: "half",
        }),
        env,
    );
    assert.equal(atCapRes.status, 201);
    const atCapKey = (await atCapRes.json()).key;
    assert.deepEqual(env.store.get(atCapKey)?.bytes, atCap);
    env.store.delete(atCapKey);

    // Arbitrary small opaque binary payload (without any magic header or fixed curve-point offset) succeeds!
    const opaqueBlob = new Uint8Array([0xff]);
    const opaqueRes = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs", {
            method: "POST",
            headers: {
                Origin: "https://mmotorny.github.io",
                "CF-Connecting-IP": "198.51.100.1",
            },
            body: opaqueBlob,
        }),
        env,
    );
    assert.equal(opaqueRes.status, 201);
    const opaqueBody = await opaqueRes.json();
    assert.deepEqual(env.store.get(opaqueBody.key)?.bytes, opaqueBlob);

    // EncryptedLogEnvelope Protobuf CORS-simple request (raw Uint8Array body, no Content-Type header) -> 201 Created
    const protoRequest = new Request("https://volya-engine.example/v1/logs", {
        method: "POST",
        headers: {
            Origin: "https://mmotorny.github.io",
            "CF-Connecting-IP": "198.51.100.1",
        },
        body: validEnvelope,
    });
    assert.equal(protoRequest.headers.get("Content-Type"), null);
    const okRes = await worker.fetch(protoRequest, env);
    assert.equal(okRes.status, 201);
    assert.equal(okRes.headers.get("Access-Control-Allow-Origin"), "https://mmotorny.github.io");
    const body = await okRes.json();
    assert.equal(body.ok, true);
    assert.match(body.key, /^logs:\d+:[0-9a-f]{8}$/);
    const stored = env.store.get(body.key);
    assert.ok(stored);
    assert.equal(stored.expirationTtl, 7 * 24 * 60 * 60);
    assert.deepEqual(stored.metadata, { bytes: validEnvelope.byteLength });
    assert.deepEqual(stored.bytes, validEnvelope);
});

test("POST /v1/logs enforces per-IP sliding-window rate limit", async () => {
    const env = createMockEnv();
    const recipientPub = await generateRecipientPubRaw();
    const validEnvelope = await sealWebCrypto(recipientPub, new Uint8Array([1, 2, 3, 4]));

    for (let i = 0; i < 10; i += 1) {
        const res = await worker.fetch(
            new Request("https://volya-engine.example/v1/logs", {
                method: "POST",
                headers: {
                    Origin: "https://mmotorny.github.io",
                    "CF-Connecting-IP": "203.0.113.9",
                },
                body: validEnvelope,
            }),
            env,
        );
        assert.equal(res.status, 201);
    }
    const eleventh = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs", {
            method: "POST",
            headers: {
                Origin: "https://mmotorny.github.io",
                "CF-Connecting-IP": "203.0.113.9",
            },
            body: validEnvelope,
        }),
        env,
    );
    assert.equal(eleventh.status, 429);
    assert.equal(eleventh.headers.get("Access-Control-Allow-Origin"), "https://mmotorny.github.io");

    const otherIp = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs", {
            method: "POST",
            headers: {
                Origin: "https://mmotorny.github.io",
                "CF-Connecting-IP": "203.0.113.10",
            },
            body: validEnvelope,
        }),
        env,
    );
    assert.equal(otherIp.status, 201);
});

function postFrom(ip, body) {
    return new Request("https://volya-engine.example/v1/logs", {
        method: "POST",
        headers: { Origin: "https://mmotorny.github.io", "CF-Connecting-IP": ip },
        body,
    });
}

test("the rate limit holds across locations and slides with the window", async () => {
    // Two locations' isolates: separate envs, one Durable Object namespace.
    const limiter = createMockDurableObjectNamespace(UploadRateLimiter);
    const here = createMockEnv(undefined, limiter);
    const there = createMockEnv(undefined, limiter);
    const body = new Uint8Array([1, 2, 3]);
    const realNow = Date.now;
    let now = 1_800_000_000_000;
    Date.now = () => now;
    try {
        for (let i = 0; i < RATE_MAX_POSTS; i += 1) {
            const env = i % 2 === 0 ? here : there;
            assert.equal((await worker.fetch(postFrom("203.0.113.20", body), env)).status, 201);
            now += 1000;
        }
        assert.equal((await worker.fetch(postFrom("203.0.113.20", body), here)).status, 429);
        assert.equal((await worker.fetch(postFrom("203.0.113.20", body), there)).status, 429);

        // The first post leaves the window: one more is allowed, then none.
        now = 1_800_000_000_000 + RATE_WINDOW_MS + 1;
        assert.equal((await worker.fetch(postFrom("203.0.113.20", body), there)).status, 201);
        assert.equal((await worker.fetch(postFrom("203.0.113.20", body), here)).status, 429);
    } finally {
        Date.now = realNow;
    }
    assert.equal(limiter.objects.size, 1);
});

test("POST /v1/logs refuses with 503 when the rate limiter fails", async () => {
    const failing = {
        idFromName(name) {
            return { name };
        },
        get() {
            return {
                async fetch() {
                    throw new Error("Durable Object quota exceeded");
                },
            };
        },
    };
    const env = createMockEnv(undefined, failing);
    const res = await worker.fetch(postFrom("203.0.113.30", new Uint8Array([1])), env);
    assert.equal(res.status, 503);
    assert.equal(res.headers.get("Access-Control-Allow-Origin"), "https://mmotorny.github.io");
    assert.equal(env.store.size, 0);
});

test("Admin list, get, delete, auth, and 404 routes", async () => {
    const token = "0123456789abcdef".repeat(4);
    const env = createMockEnv(token);
    const recipientPub = await generateRecipientPubRaw();
    const payloads = [];

    for (let i = 0; i < 3; i += 1) {
        const envBytes = await sealWebCrypto(recipientPub, new Uint8Array([0x01, i]));
        const res = await worker.fetch(
            new Request("https://volya-engine.example/v1/logs", {
                method: "POST",
                headers: {
                    Origin: "http://127.0.0.1:8000",
                    "CF-Connecting-IP": "192.0.2.5",
                },
                body: envBytes,
            }),
            env,
        );
        const { key } = await res.json();
        payloads.push({ key, envBytes });
    }

    // Missing / wrong token / unset ADMIN_TOKEN -> 401
    assert.equal(
        (await worker.fetch(new Request("https://volya-engine.example/v1/logs"), env)).status,
        401,
    );
    assert.equal(
        (
            await worker.fetch(
                new Request("https://volya-engine.example/v1/logs", {
                    headers: { Authorization: "Bearer wrong" },
                }),
                env,
            )
        ).status,
        401,
    );
    assert.equal(
        (
            await worker.fetch(
                new Request("https://volya-engine.example/v1/logs", {
                    headers: { Authorization: `Bearer ${token}` },
                }),
                { ...env, ADMIN_TOKEN: "" },
            )
        ).status,
        401,
    );

    // List paginates across pages (mock pageSize = 2, 3 keys stored)
    const listRes = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs", {
            headers: { Authorization: `Bearer ${token}` },
        }),
        env,
    );
    assert.equal(listRes.status, 200);
    const listed = await listRes.json();
    assert.equal(listed.keys.length, 3);
    assert.equal(listed.keys[0].bytes, payloads[0].envBytes.byteLength);

    // Get encoded key
    const target = payloads[0];
    const getRes = await worker.fetch(
        new Request(
            `https://volya-engine.example/v1/logs/${encodeURIComponent(target.key)}`,
            { headers: { Authorization: `Bearer ${token}` } },
        ),
        env,
    );
    assert.equal(getRes.status, 200);
    assert.equal(getRes.headers.get("Content-Type"), "application/octet-stream");
    assert.deepEqual(new Uint8Array(await getRes.arrayBuffer()), target.envBytes);

    // Invalid key prefix -> 400
    const badKeyRes = await worker.fetch(
        new Request("https://volya-engine.example/v1/logs/other%3A123", {
            headers: { Authorization: `Bearer ${token}` },
        }),
        env,
    );
    assert.equal(badKeyRes.status, 400);

    // Delete key, then GET -> 404
    const delRes = await worker.fetch(
        new Request(
            `https://volya-engine.example/v1/logs/${encodeURIComponent(target.key)}`,
            {
                method: "DELETE",
                headers: { Authorization: `Bearer ${token}` },
            },
        ),
        env,
    );
    assert.equal(delRes.status, 200);
    assert.deepEqual(await delRes.json(), { deleted: true });

    const missingRes = await worker.fetch(
        new Request(
            `https://volya-engine.example/v1/logs/${encodeURIComponent(target.key)}`,
            { headers: { Authorization: `Bearer ${token}` } },
        ),
        env,
    );
    assert.equal(missingRes.status, 404);

    // Unknown route -> 404
    const unknownRes = await worker.fetch(
        new Request("https://volya-engine.example/v2/other"),
        env,
    );
    assert.equal(unknownRes.status, 404);
    assert.deepEqual(await unknownRes.json(), { error: "not found" });
});
