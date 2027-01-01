// The encrypted way in for the soak test's other computers (spec 0026): TLS 1.3 in front of the
// coordinator or the site, which listen only on their own machine.
//
//   node scripts/soak-front.mjs CERT KEY PORT SERVER_PORT
import { readFileSync } from 'node:fs';
import { connect } from 'node:net';
import { createServer } from 'node:tls';

const [cert, key, port, to] = process.argv.slice(2);
createServer({ cert: readFileSync(cert), key: readFileSync(key), minVersion: 'TLSv1.3' }, (outer) => {
	const inner = connect(Number(to), 'localhost');
	outer.pipe(inner).pipe(outer);
	outer.on('error', () => inner.destroy()).on('close', () => inner.destroy());
	// What the server sent before it closed still goes out.
	inner.on('error', () => outer.destroy()).on('close', () => outer.end());
}).listen(Number(port), () => console.log(`TLS on ${port}, to localhost:${to}`));
