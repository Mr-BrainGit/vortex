import { RawDecoder } from './raw-decoder';

describe('RawDecoder', () => {
  function receiver(bytes: number[]) {
    let queue = Uint8Array.from(bytes);
    return {
      add: (more: number[]) => (queue = Uint8Array.from([...queue, ...more])),
      rQlen: () => queue.length,
      rQshiftBytes: (length: number) => {
        const part = queue.slice(0, length);
        queue = queue.slice(length);
        return part;
      },
    };
  }

  it('dessine d’un coup les lignes complètes, et attend la suite', () => {
    const drawn: number[][] = [];
    const picture = {
      pending: () => false,
      blitImage: (x: number, y: number, w: number, h: number, data: Uint8Array) =>
        void drawn.push([x, y, w, h, ...data]),
    };
    const decoder = new RawDecoder();
    // Un rectangle d'un point de large et de trois lignes. Il manque la fin de la dernière.
    const received = receiver([1, 2, 3, 0, 4, 5, 6, 0, 7]);
    expect(decoder.decodeRect(10, 20, 1, 3, received, picture)).toBe(false);
    received.add([8, 9, 0]);
    expect(decoder.decodeRect(10, 20, 1, 3, received, picture)).toBe(true);
    expect(drawn).toEqual([
      [10, 20, 1, 2, 1, 2, 3, 255, 4, 5, 6, 255],
      [10, 22, 1, 1, 7, 8, 9, 255],
    ]);
    // Le rectangle suivant repart de sa première ligne.
    received.add([1, 1, 1, 0]);
    expect(decoder.decodeRect(0, 0, 1, 1, received, picture)).toBe(true);
    expect(drawn[2].slice(0, 4)).toEqual([0, 0, 1, 1]);
  });
});
