import type { Protocol } from '../ipc/bindings/Protocol';

/** Port habituel. Une ligne série n'en a pas. */
export const DEFAULT_PORT: Readonly<Record<Protocol, number>> = {
  ssh: 22,
  sftp: 22,
  telnet: 23,
  serial: 0,
};

/** Protocoles qui passent par SSH : fichiers, bastions, supervision et identification. */
export const overSsh = (protocol: Protocol): boolean => protocol === 'ssh' || protocol === 'sftp';

export const hasTerminal = (protocol: Protocol): boolean => protocol !== 'sftp';
