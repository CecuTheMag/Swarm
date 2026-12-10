// This browser's device key (spec 0023, L4): an ECDSA P-256 key pair whose private half
// cannot be read out of the browser (non-extractable), kept in IndexedDB across visits.
// With it the device proves on each connection that it is the one its reputation
// belongs to. Where IndexedDB is unavailable (some private windows) a key for this visit
// only is used: the device is then new each visit, as it was without storage before.

const DB_NAME = 'swarm-device';
const STORE = 'keys';
const ENTRY = 'device';

export interface DeviceKey {
	/** The public key, uncompressed (65 bytes). */
	publicKey: Uint8Array;
	/** An ECDSA P-256 SHA-256 signature, r‖s (64 bytes). */
	sign(message: Uint8Array): Promise<Uint8Array>;
}

async function generate(): Promise<CryptoKeyPair> {
	return crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
		'sign',
		'verify'
	]);
}

function request<T>(r: IDBRequest<T>): Promise<T> {
	return new Promise((resolve, reject) => {
		r.onsuccess = () => resolve(r.result);
		r.onerror = () => reject(r.error);
	});
}

/** The stored pair, or a new one stored for next time. */
async function stored(): Promise<CryptoKeyPair> {
	const open = indexedDB.open(DB_NAME, 1);
	open.onupgradeneeded = () => open.result.createObjectStore(STORE);
	const db = await request(open);
	try {
		const read = db.transaction(STORE, 'readonly').objectStore(STORE).get(ENTRY);
		const existing = (await request(read)) as CryptoKeyPair | undefined;
		if (existing?.privateKey && existing.publicKey) return existing;
		const pair = await generate();
		await request(db.transaction(STORE, 'readwrite').objectStore(STORE).put(pair, ENTRY));
		return pair;
	} finally {
		db.close();
	}
}

async function wrap(pair: CryptoKeyPair): Promise<DeviceKey> {
	const publicKey = new Uint8Array(await crypto.subtle.exportKey('raw', pair.publicKey));
	return {
		publicKey,
		sign: async (message) =>
			new Uint8Array(
				await crypto.subtle.sign(
					{ name: 'ECDSA', hash: 'SHA-256' },
					pair.privateKey,
					message as BufferSource
				)
			)
	};
}

/** The device's key; undefined only where the browser has no WebCrypto (not secure). */
export async function deviceKey(): Promise<DeviceKey | undefined> {
	if (!globalThis.crypto?.subtle) return undefined;
	try {
		if (typeof indexedDB !== 'undefined') return await wrap(await stored());
	} catch {
		// Storage refused: a key for this visit.
	}
	try {
		return await wrap(await generate());
	} catch {
		return undefined;
	}
}

/** A host as the coordinator compares it: lower case, no default port (protocol::normal_host). */
export function normalHost(host: string): string {
	const h = host.trim().toLowerCase();
	for (const port of [':443', ':80']) if (h.endsWith(port)) return h.slice(0, -port.length);
	return h;
}

/** What the device signs (protocol::device_proof_message). */
export function proofMessage(host: string, nonce: string): Uint8Array {
	return new TextEncoder().encode(`swarm-device-proof-v1\n${normalHost(host)}\n${nonce}`);
}

export function base64url(bytes: Uint8Array): string {
	let s = '';
	for (const b of bytes) s += String.fromCharCode(b);
	return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}
