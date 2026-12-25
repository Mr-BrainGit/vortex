import type { SessionEvent } from '../ipc/bindings/SessionEvent';
import type { CoreApi, SessionMessage } from '../ipc/core-api';
import { Session } from './session';

const CONNECTED: SessionEvent = {
  kind: 'connected',
  info: {
    address: null,
    username: 'a',
    algorithm: 'ED25519',
    fingerprint: 'f',
    encrypted: true,
    via: [],
  },
};
const ended = (outcome: 'interrupted' | 'failed' | 'closed', code = 'ssh_unreachable') =>
  ({
    kind: 'ended',
    outcome,
    exitStatus: null,
    error: { code, message: '', action: null, detail: null },
    hostKey: null,
  }) as SessionEvent;

function setup(autoReconnect = true) {
  const writes: string[] = [];
  const release: (() => void)[] = [];
  const attempts: ((message: SessionMessage) => void)[] = [];
  const acknowledged: number[] = [];
  const api = {
    writeSession: (_: string, data: string) => {
      writes.push(data);
      return new Promise<void>((resolve) => release.push(resolve));
    },
    acknowledge: async (_: string, bytes: number) => void acknowledged.push(bytes),
    closeSession: async () => undefined,
    resizeSession: async () => undefined,
  } as unknown as CoreApi;
  const session = new Session({
    api,
    start: async (_id, _size, receive) => void attempts.push(receive),
    autoReconnect: () => autoReconnect,
  });
  return { session, writes, release, attempts, acknowledged };
}

describe('Session', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('envoie les frappes une par une, dans l’ordre', async () => {
    const { session, writes, release, attempts } = setup();
    session.write('perdu : rien n’est connecté');
    void session.connect();
    attempts[0](CONNECTED);
    session.write('a');
    session.write('b');
    session.write('c');
    expect(writes).toEqual(['a']);
    release[0]();
    await vi.advanceTimersByTimeAsync(0);
    expect(writes).toEqual(['a', 'bc']);
  });

  it('garde la sortie reçue avant l’affichage', () => {
    const { session, attempts, acknowledged } = setup();
    void session.connect();
    attempts[0](new Uint8Array([104, 105]).buffer);
    const shown: unknown[] = [];
    session.attach({
      write: (data: Uint8Array | string, done?: () => void) => {
        shown.push(data);
        done?.();
      },
    } as never);
    expect(shown).toEqual([new Uint8Array([104, 105])]);
    expect(acknowledged).toEqual([2]);
  });

  it('se reconnecte en espaçant ses essais, jusqu’à un vrai refus', async () => {
    const { session, attempts } = setup();
    void session.connect();
    attempts[0](CONNECTED);
    attempts[0](ended('interrupted'));
    expect(session.retry()).toEqual({ attempt: 1, seconds: 2 });
    await vi.advanceTimersByTimeAsync(2000);
    expect(attempts).toHaveLength(2);
    attempts[1](ended('failed'));
    expect(session.retry()).toEqual({ attempt: 2, seconds: 5 });
    await vi.advanceTimersByTimeAsync(5000);
    attempts[2](ended('failed', 'ssh_authentication'));
    expect(session.retry()).toBeNull();
    await vi.advanceTimersByTimeAsync(600_000);
    expect(attempts).toHaveLength(3);
  });

  it('ne se reconnecte ni après une fermeture, ni après un premier échec, ni si c’est désactivé', () => {
    for (const [auto, first, last] of [
      [true, CONNECTED, ended('closed')],
      [true, null, ended('failed')],
      [false, CONNECTED, ended('interrupted')],
    ] as const) {
      const { session, attempts } = setup(auto);
      void session.connect();
      if (first) attempts[0](first);
      attempts[0](last);
      expect(session.retry()).toBeNull();
    }
  });

  it('ignore une tentative abandonnée', () => {
    const { session, attempts } = setup();
    void session.connect();
    session.close();
    attempts[0](CONNECTED);
    expect(session.status()).toBe('idle');
  });
});
