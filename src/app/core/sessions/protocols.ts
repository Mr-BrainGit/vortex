import type { Protocol } from '../ipc/bindings/Protocol';

/** Port habituel. Une ligne série n'en a pas. */
export const DEFAULT_PORT: Readonly<Record<Protocol, number>> = {
  ssh: 22,
  sftp: 22,
  ftp: 21,
  ftps: 21,
  vnc: 5900,
  rdp: 3389,
  telnet: 23,
  serial: 0,
};

/** Protocoles qui passent par SSH : fichiers, bastions, supervision et identification. */
export const overSsh = (protocol: Protocol): boolean => protocol === 'ssh' || protocol === 'sftp';

export const isFtp = (protocol: Protocol): boolean => protocol === 'ftp' || protocol === 'ftps';

export const hasFiles = (protocol: Protocol): boolean => overSsh(protocol) || isFtp(protocol);

/** Écran distant. */
export const hasScreen = (protocol: Protocol): boolean => protocol === 'vnc' || protocol === 'rdp';

export const hasTerminal = (protocol: Protocol): boolean =>
  protocol === 'ssh' || protocol === 'telnet' || protocol === 'serial';

/** Tout ce qui circule peut être lu et modifié en route. */
export const inClear = (protocol: Protocol): boolean => protocol === 'telnet' || protocol === 'ftp';
