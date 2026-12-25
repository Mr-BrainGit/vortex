/** Base64 d'un texte en UTF-8. `url` : alphabet sans « + », « / » ni « = », pour une adresse web. */
export function toBase64(text: string, url: boolean): string {
  let binary = '';
  for (const byte of new TextEncoder().encode(text)) binary += String.fromCharCode(byte);
  const encoded = btoa(binary);
  return url ? encoded.replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '') : encoded;
}

export type Decoded = { readonly text: string } | { readonly error: string };

/** Accepte les deux alphabets, les retours à la ligne et l'absence de « = ». */
export function fromBase64(encoded: string): Decoded {
  const clean = encoded.replace(/\s/g, '').replace(/-/g, '+').replace(/_/g, '/').replace(/=+$/, '');
  if (!/^[A-Za-z\d+/]*$/.test(clean) || clean.length % 4 === 1)
    return { error: 'Ce texte n’est pas du Base64.' };
  const bytes = Uint8Array.from(atob(clean), (char) => char.charCodeAt(0));
  try {
    return { text: new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes) };
  } catch {
    return { error: `Ce Base64 est valide, mais ses ${bytes.length} octets ne sont pas du texte.` };
  }
}

const hex = (bytes: Uint8Array) =>
  Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');

/** UUID version 7 : l'heure d'abord, puis du hasard. Ils se trient par date de création. */
export function uuid7(now = Date.now()): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  for (let i = 0; i < 6; i++) bytes[i] = Math.floor(now / 256 ** (5 - i)) % 256;
  bytes[6] = (bytes[6] & 0x0f) | 0x70;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  return hex(bytes).replace(/^(.{8})(.{4})(.{4})(.{4})/, '$1-$2-$3-$4-');
}
