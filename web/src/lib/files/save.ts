/** Hands a file made on this page to the browser's downloads. */
export function saveFile(name: string, type: string, content: string | Uint8Array<ArrayBuffer>) {
	const a = document.createElement('a');
	a.href = URL.createObjectURL(new Blob([content], { type }));
	// What file systems refuse in a name; people name schools and recordings freely.
	a.download = name.replace(/[\\/:*?"<>|]/g, ' ').trim();
	a.click();
	URL.revokeObjectURL(a.href);
}
