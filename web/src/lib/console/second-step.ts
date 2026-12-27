/** What an authenticator app reads from the QR code: whose account it is, and the key. */
export const appLink = (email: string, key: string) =>
	`otpauth://totp/${encodeURIComponent(`Рояк:${email}`)}?secret=${key}&issuer=${encodeURIComponent('Рояк')}`;

/** A key in fours, to be typed by hand. */
export const grouped = (key: string) => key.replace(/(.{4})(?=.)/g, '$1 ');
