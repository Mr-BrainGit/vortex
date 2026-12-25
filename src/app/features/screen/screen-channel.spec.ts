import { ScreenChannel } from './screen-channel';

const text = (bytes: ArrayBuffer) => new TextDecoder().decode(bytes);

describe('ScreenChannel', () => {
  it('joue le début de l’échange et ne transmet que la suite', async () => {
    const forwarded: number[][] = [];
    const channel = new ScreenChannel((bytes) => forwarded.push([...bytes]));
    const seen: ArrayBuffer[] = [];
    channel.onmessage = ({ data }) => seen.push(data);
    channel.start();
    expect(text(seen[0])).toBe('RFB 003.008\n');

    channel.send(new TextEncoder().encode('RFB 003.008\n'));
    expect(seen.length).toBe(1);
    await Promise.resolve();
    // Des images arrivées trop tôt attendent leur tour.
    channel.receive(Uint8Array.of(9, 9));
    channel.send(Uint8Array.of(1));
    await Promise.resolve();
    expect(seen.slice(1).map((data) => [...new Uint8Array(data)])).toEqual([
      [1, 1],
      [0, 0, 0, 0],
      [9, 9],
    ]);
    expect(forwarded).toEqual([]);

    channel.send(Uint8Array.of(1));
    expect(forwarded).toEqual([[1]]);
  });

  it('ne donne que les octets reçus, même s’ils viennent d’un tampon plus grand', async () => {
    const channel = new ScreenChannel(() => undefined);
    channel.send(Uint8Array.of(0));
    channel.send(Uint8Array.of(1));
    await Promise.resolve();
    const seen: number[] = [];
    channel.onmessage = ({ data }) => seen.push(data.byteLength);
    channel.receive(new Uint8Array(100).subarray(10, 13));
    expect(seen).toEqual([3]);
  });

  it('annonce sa fermeture une seule fois et n’envoie plus rien', async () => {
    const forwarded: Uint8Array[] = [];
    const channel = new ScreenChannel((bytes) => forwarded.push(bytes));
    let closed = 0;
    channel.onclose = () => closed++;
    channel.close();
    channel.close();
    channel.send(Uint8Array.of(1));
    await Promise.resolve();
    expect([closed, forwarded.length]).toEqual([1, 0]);
  });
});
