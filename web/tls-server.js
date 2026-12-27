// The built site (adapter-node's handlers, one per language) over HTTPS, TLS 1.3 only, for Swarm's proxy in
// front of it: the hop between them is encrypted like every other on the server
// (spec 0023). Certificate and key from `coordinator tls-init`, named by TLS_CERT and
// TLS_KEY; HOST, PORT and the proxy headers as for `node build`.
import { readFileSync } from 'node:fs';
import { createServer } from 'node:https';
import { handler as bulgarian } from './build/handler.js';
import { handler as english } from './build-en/handler.js';
import { wantsEnglish } from './languages.js';

const { TLS_CERT, TLS_KEY, HOST = '0.0.0.0', PORT = '3000' } = process.env;
if (!TLS_CERT || !TLS_KEY) {
	console.error('TLS_CERT and TLS_KEY must name the certificate and key (spec 0023)');
	process.exit(1);
}

const server = createServer(
	{ cert: readFileSync(TLS_CERT), key: readFileSync(TLS_KEY), minVersion: 'TLSv1.3' },
	(req, res) => (wantsEnglish(req) ? english : bulgarian)(req, res)
);
server.listen(Number(PORT), HOST, () => console.log(`Listening on https://${HOST}:${PORT}`));

// As `node build` does: finish the requests in flight, then stop.
for (const signal of ['SIGTERM', 'SIGINT']) {
	process.on(signal, () => server.close(() => process.exit(0)));
}
