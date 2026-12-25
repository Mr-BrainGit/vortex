/** En-têtes saisis « Nom: valeur », un par ligne. Rend la première ligne illisible à la place. */
export function parseHeaders(text: string): [string, string][] | string {
  const headers: [string, string][] = [];
  for (const line of text.split('\n')) {
    if (!line.trim()) continue;
    const cut = line.indexOf(':');
    if (cut < 1) return line.trim();
    headers.push([line.slice(0, cut).trim(), line.slice(cut + 1).trim()]);
  }
  return headers;
}
