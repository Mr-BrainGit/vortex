/** Ce que noVNC donne à un décodeur : les octets reçus, et l'image à remplir. */
export interface Received {
  rQlen(): number;
  rQshiftBytes(length: number, copy: boolean): Uint8Array;
}
export interface Picture {
  pending(): boolean;
  blitImage(x: number, y: number, w: number, h: number, data: Uint8Array, offset: number): void;
}

const PIXEL = 4;

/**
 * Image envoyée sans compression. noVNC la dessine ligne par ligne, soit des milliers d'appels par
 * seconde quand l'écran défile. Ici, toutes les lignes déjà arrivées sont dessinées d'un coup.
 */
export class RawDecoder {
  /** Lignes encore attendues du rectangle en cours. */
  private left = 0;

  decodeRect(
    x: number,
    y: number,
    width: number,
    height: number,
    received: Received,
    picture: Picture,
  ): boolean {
    if (!width || !height) return true;
    this.left ||= height;
    const line = width * PIXEL;
    const ready = Math.min(this.left, Math.floor(received.rQlen() / line));
    if (ready) {
      // Une image en attente de dessin garde ses octets : ceux du tampon vont être remplacés.
      const data = received.rQshiftBytes(ready * line, picture.pending());
      // Le quatrième octet n'a pas de sens pour le serveur, mais serait lu comme une transparence.
      for (let at = PIXEL - 1; at < data.length; at += PIXEL) data[at] = 255;
      picture.blitImage(x, y + height - this.left, width, ready, data, 0);
      this.left -= ready;
    }
    return this.left === 0;
  }
}
