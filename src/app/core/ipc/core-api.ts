import { Injectable } from '@angular/core';
import { Channel, invoke, type InvokeOptions } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { AppFailure } from '../errors/app-failure';
import type { Answer } from './bindings/Answer';
import type { AppBootstrap } from './bindings/AppBootstrap';
import type { AppSettings } from './bindings/AppSettings';
import type { ClipboardOffer } from './bindings/ClipboardOffer';
import type { Color } from './bindings/Color';
import type { ConnectionDraft } from './bindings/ConnectionDraft';
import type { DashboardSummary } from './bindings/DashboardSummary';
import type { DnsAnswer } from './bindings/DnsAnswer';
import type { DnsKind } from './bindings/DnsKind';
import type { Document } from './bindings/Document';
import type { FolderContents } from './bindings/FolderContents';
import type { FolderDraft } from './bindings/FolderDraft';
import type { FolderListing } from './bindings/FolderListing';
import type { HttpRequest } from './bindings/HttpRequest';
import type { HttpResponse } from './bindings/HttpResponse';
import type { ImportPreview } from './bindings/ImportPreview';
import type { KeyKind } from './bindings/KeyKind';
import type { KeyRing } from './bindings/KeyRing';
import type { Library } from './bindings/Library';
import type { LocalPlace } from './bindings/LocalPlace';
import type { Metrics } from './bindings/Metrics';
import type { MonitorCommands } from './bindings/MonitorCommands';
import type { ProbeOutcome } from './bindings/ProbeOutcome';
import type { Recipe } from './bindings/Recipe';
import type { RouteProbe } from './bindings/RouteProbe';
import type { RouteReport } from './bindings/RouteReport';
import type { SavedTab } from './bindings/SavedTab';
import type { ScanProgress } from './bindings/ScanProgress';
import type { ScanReport } from './bindings/ScanReport';
import type { SecretContent } from './bindings/SecretContent';
import type { SecretDraft } from './bindings/SecretDraft';
import type { SecretEntry } from './bindings/SecretEntry';
import type { SecretField } from './bindings/SecretField';
import type { SerialPort } from './bindings/SerialPort';
import type { SessionEvent } from './bindings/SessionEvent';
import type { SessionRecord } from './bindings/SessionRecord';
import type { SettingsPatch } from './bindings/SettingsPatch';
import type { TcpReport } from './bindings/TcpReport';
import type { TerminalSize } from './bindings/TerminalSize';
import type { TextFile } from './bindings/TextFile';
import type { TextVersion } from './bindings/TextVersion';
import type { TlsReport } from './bindings/TlsReport';
import type { TransferOrder } from './bindings/TransferOrder';
import type { TransferStart } from './bindings/TransferStart';
import type { TransferState } from './bindings/TransferState';
import type { VaultStatus } from './bindings/VaultStatus';
import type { WhoisAnswer } from './bindings/WhoisAnswer';
import type { Workspace } from './bindings/Workspace';

/** Un événement, ou la sortie brute du terminal. */
export type SessionMessage = SessionEvent | ArrayBuffer;

/** Commandes du cœur Rust. Aucun autre fichier n'appelle `invoke`. */
@Injectable({ providedIn: 'root' })
export class CoreApi {
  bootstrap(): Promise<AppBootstrap> {
    return this.call('app_bootstrap');
  }

  updateSettings(patch: SettingsPatch): Promise<AppSettings> {
    return this.call('settings_update', { patch });
  }

  dashboard(): Promise<DashboardSummary> {
    return this.call('dashboard_get');
  }

  library(): Promise<Library> {
    return this.call('library_get');
  }

  /** Sans `id`, la connexion est créée. */
  saveConnection(id: string | null, draft: ConnectionDraft): Promise<string> {
    return this.call('connection_save', { id, draft });
  }

  duplicateConnection(id: string): Promise<string> {
    return this.call('connection_duplicate', { id });
  }

  moveConnections(ids: readonly string[], folderId: string | null): Promise<void> {
    return this.call('connections_move', { ids, folderId });
  }

  setFavorite(ids: readonly string[], favorite: boolean): Promise<void> {
    return this.call('connections_favorite', { ids, favorite });
  }

  /** Sans couleur, les connexions reprennent celle de leur dossier. */
  setColor(ids: readonly string[], color: Color | null): Promise<void> {
    return this.call('connections_color', { ids, color });
  }

  deleteConnections(ids: readonly string[]): Promise<void> {
    return this.call('connections_delete', { ids });
  }

  /** Sans `id`, le dossier est créé. */
  saveFolder(id: string | null, draft: FolderDraft): Promise<string> {
    return this.call('folder_save', { id, draft });
  }

  moveFolder(id: string, parentId: string | null, beforeId: string | null): Promise<void> {
    return this.call('folder_move', { id, parentId, beforeId });
  }

  deleteFolder(id: string, contents: FolderContents): Promise<void> {
    return this.call('folder_delete', { id, contents });
  }

  /** `null` si `~/.ssh/config` n'existe pas. */
  previewSshConfig(): Promise<ImportPreview | null> {
    return this.call('import_ssh_config');
  }

  /** Ouvre le sélecteur de fichier du système. `null` s'il est annulé. */
  previewFile(): Promise<ImportPreview | null> {
    return this.call('import_file');
  }

  applyImport(preview: ImportPreview, folderId: string | null): Promise<number> {
    return this.call('import_apply', { items: preview.items, folders: preview.folders, folderId });
  }

  /** `null` si l'enregistrement est annulé. */
  exportConnections(): Promise<number | null> {
    return this.call('connections_export');
  }

  pickKeyFile(): Promise<string | null> {
    return this.call('key_file_pick');
  }

  probe(host: string, port: number, timeoutSeconds: number): Promise<ProbeOutcome> {
    return this.call('connection_probe', { host, port, timeoutSeconds });
  }

  /** `share` : session ouverte vers le même serveur, dont la connexion est réutilisée. */
  openSession(
    id: string,
    connectionId: string,
    share: string | null,
    size: TerminalSize,
    receive: (message: SessionMessage) => void,
  ): Promise<void> {
    const channel = new Channel<SessionMessage>(receive);
    return this.call('session_open', { id, connectionId, share, size, channel });
  }

  openScreen(
    id: string,
    connectionId: string,
    size: TerminalSize,
    receive: (message: SessionMessage) => void,
  ): Promise<void> {
    const channel = new Channel<SessionMessage>(receive);
    return this.call('screen_open', { id, connectionId, size, channel });
  }

  sendScreen(id: string, bytes: Uint8Array): Promise<void> {
    return this.call('screen_send', bytes, { headers: { session: id } });
  }

  /** Essaie une connexion en cours de saisie, identification comprise. */
  testSession(
    id: string,
    connectionId: string | null,
    draft: ConnectionDraft,
    receive: (message: SessionMessage) => void,
  ): Promise<void> {
    const channel = new Channel<SessionMessage>(receive);
    return this.call('session_test', { id, connectionId, draft, channel });
  }

  answerSession(id: string, question: number, answer: Answer): Promise<void> {
    return this.call('session_answer', { id, question, answer });
  }

  writeSession(id: string, data: string): Promise<void> {
    return this.call('session_write', { id, data });
  }

  resizeSession(id: string, size: TerminalSize): Promise<void> {
    return this.call('session_resize', { id, size });
  }

  /** L'écran distant prend ou perd le clavier : le cœur lit, ou non, le presse-papiers. */
  shareClipboard(id: string, active: boolean): Promise<ClipboardOffer> {
    return this.call('screen_clipboard', { id, active });
  }

  breakSession(id: string): Promise<void> {
    return this.call('session_break', { id });
  }

  serialPorts(): Promise<SerialPort[]> {
    return this.call('serial_ports');
  }

  acknowledge(id: string, bytes: number): Promise<void> {
    return this.call('session_acknowledge', { id, bytes });
  }

  closeSession(id: string): Promise<void> {
    return this.call('session_close', { id });
  }

  replaceHostKey(id: string, fingerprint: string): Promise<void> {
    return this.call('host_key_replace', { id, fingerprint });
  }

  /** Rend les sessions qui n'ont rien reçu. */
  broadcast(ids: readonly string[], command: string): Promise<string[]> {
    return this.call('sessions_broadcast', { ids, command });
  }

  /** `false` si l'enregistrement est annulé. */
  exportTerminal(name: string, text: string): Promise<boolean> {
    return this.call('terminal_export', { name, text });
  }

  sessionHistory(): Promise<SessionRecord[]> {
    return this.call('session_history_get');
  }

  clearSessionHistory(): Promise<void> {
    return this.call('session_history_clear');
  }

  workspaces(): Promise<Workspace[]> {
    return this.call('workspaces_get');
  }

  /** Sans `id`, l'espace est créé. */
  saveWorkspace(id: string | null, name: string, tabs: readonly SavedTab[]): Promise<string> {
    return this.call('workspace_save', { id, name, tabs });
  }

  deleteWorkspace(id: string): Promise<void> {
    return this.call('workspace_delete', { id });
  }

  vaultStatus(): Promise<VaultStatus> {
    return this.call('vault_status');
  }

  createVault(password: string): Promise<void> {
    return this.call('vault_create', { password });
  }

  unlockVault(password: string): Promise<void> {
    return this.call('vault_unlock', { password });
  }

  /** Ouvre avec la clé de secours et remplace le mot de passe maître oublié. */
  recoverVault(code: string, password: string): Promise<void> {
    return this.call('vault_recover', { code, password });
  }

  lockVault(): Promise<void> {
    return this.call('vault_lock');
  }

  /** Repousse le verrouillage automatique. */
  touchVault(): Promise<void> {
    return this.call('vault_touch');
  }

  changeVaultPassword(current: string, password: string): Promise<void> {
    return this.call('vault_change_password', { current, password });
  }

  createRecovery(password: string): Promise<string> {
    return this.call('vault_recovery_create', { password });
  }

  /** Noms et catégories. Aucun contenu. */
  secrets(): Promise<SecretEntry[]> {
    return this.call('secrets_get');
  }

  /** Sans `id`, le secret est créé. */
  saveSecret(id: string | null, draft: SecretDraft): Promise<string> {
    return this.call('secret_save', { id, draft });
  }

  deleteSecret(id: string): Promise<void> {
    return this.call('secret_delete', { id });
  }

  revealSecret(id: string, version: string | null = null): Promise<SecretContent> {
    return this.call('secret_reveal', { id, version });
  }

  /** Le secret ne passe pas par l'interface. Rend les secondes avant son effacement. */
  copySecret(id: string, field: SecretField, version: string | null = null): Promise<number> {
    return this.call('secret_copy', { id, version, field });
  }

  copySecretText(text: string): Promise<number> {
    return this.call('secret_copy_text', { text });
  }

  generatePassword(recipe: Recipe): Promise<string> {
    return this.call('password_generate', { recipe });
  }

  /** `null` si l'enregistrement est annulé. */
  exportVault(master: string, password: string): Promise<number | null> {
    return this.call('vault_export', { master, password });
  }

  /** `null` si le choix du fichier est annulé. */
  importVault(password: string): Promise<number | null> {
    return this.call('vault_import', { password });
  }

  /** Répond à la question `prompt` d'un terminal. À n'appeler que sur un geste de l'utilisateur. */
  sendSecret(id: string, prompt: number, secretId: string, remember: boolean): Promise<void> {
    return this.call('session_send_secret', { id, prompt, secretId, remember });
  }

  /** Explorateur d'un serveur. `share` : session dont la connexion est réutilisée. */
  openFiles(
    id: string,
    connectionId: string,
    share: string | null,
    receive: (message: SessionMessage) => void,
  ): Promise<void> {
    const channel = new Channel<SessionMessage>(receive);
    return this.call('files_open', { id, connectionId, share, channel });
  }

  /** Sans chemin, le dossier personnel du compte. */
  listRemote(session: string, path: string | null): Promise<FolderListing> {
    return this.call('remote_list', { session, path });
  }

  createRemote(session: string, path: string, folder: boolean): Promise<void> {
    return this.call('remote_create', { session, path, folder });
  }

  /** Renomme ou déplace, sans jamais rien remplacer. */
  renameRemote(session: string, from: string, to: string): Promise<void> {
    return this.call('remote_rename', { session, from, to });
  }

  /** Définitif : un serveur n'a pas de corbeille. */
  deleteRemote(session: string, paths: readonly string[]): Promise<void> {
    return this.call('remote_delete', { session, paths });
  }

  setRemoteMode(session: string, paths: readonly string[], mode: number): Promise<void> {
    return this.call('remote_set_mode', { session, paths, mode });
  }

  readText(session: string, path: string): Promise<TextFile> {
    return this.call('remote_read_text', { session, path });
  }

  /** `expected` : version lue. Sans elle, le contenu actuel est remplacé quel qu'il soit. */
  writeText(
    session: string,
    path: string,
    text: string,
    crlf: boolean,
    expected: TextVersion | null,
  ): Promise<TextVersion> {
    return this.call('remote_write_text', { session, path, text, crlf, expected });
  }

  localPlaces(): Promise<LocalPlace[]> {
    return this.call('local_places');
  }

  listLocal(path: string): Promise<FolderListing> {
    return this.call('local_list', { path });
  }

  createLocalFolder(path: string, name: string): Promise<void> {
    return this.call('local_create_folder', { path, name });
  }

  /** Sélecteur du système. Vide s'il est annulé. */
  pickLocalFiles(): Promise<string[]> {
    return this.call('local_pick_files');
  }

  pickLocalFolder(): Promise<string | null> {
    return this.call('local_pick_folder');
  }

  /** Montre un élément dans le Finder ou l'Explorateur. */
  revealLocal(path: string): Promise<void> {
    return this.call('local_reveal', { path });
  }

  startTransfer(order: TransferOrder): Promise<TransferStart> {
    return this.call('transfer_start', { order });
  }

  retryTransfer(id: string, source: string | null, target: string | null): Promise<void> {
    return this.call('transfer_retry', { id, source, target });
  }

  cancelTransfer(id: string): Promise<void> {
    return this.call('transfer_cancel', { id });
  }

  forgetTransfers(ids: readonly string[]): Promise<void> {
    return this.call('transfers_forget', { ids });
  }

  /** Commandes de lecture lancées par la supervision, pour chaque système. */
  monitorCommands(): Promise<MonitorCommands[]> {
    return this.call('monitor_commands');
  }

  /** Mesure un serveur. À n'appeler que si l'utilisateur a activé la supervision. */
  measure(session: string): Promise<Metrics> {
    return this.call('session_measure', { id: session });
  }

  /** Arrête un outil. Sa promesse rend alors `null`. */
  stopTool(run: string): Promise<void> {
    return this.call('tool_stop', { run });
  }

  /** Sans `text`, rien n'est envoyé au service. */
  testTcp(run: string, host: string, port: number, text: string | null): Promise<TcpReport | null> {
    return this.call('tcp_test', { run, host, port, text });
  }

  /** Ping ou traceroute du système, ligne par ligne. */
  traceRoute(
    run: string,
    host: string,
    probe: RouteProbe,
    line: (text: string) => void,
  ): Promise<RouteReport | null> {
    return this.call('route_probe', { run, host, probe, channel: new Channel<string>(line) });
  }

  /** Sans `server`, ceux du système. */
  lookupDns(
    run: string,
    name: string,
    kind: DnsKind,
    server: string | null,
  ): Promise<DnsAnswer | null> {
    return this.call('dns_lookup', { run, name, kind, server });
  }

  lookupWhois(run: string, name: string): Promise<WhoisAnswer[] | null> {
    return this.call('whois_lookup', { run, name });
  }

  /** `authorized` : l'utilisateur vient de confirmer qu'il en a le droit. Le cœur le vérifie. */
  scanPorts(
    run: string,
    host: string,
    ports: string,
    authorized: boolean,
    progress: (step: ScanProgress) => void,
  ): Promise<ScanReport | null> {
    const channel = new Channel<ScanProgress>(progress);
    return this.call('port_scan', { run, host, ports, authorized, channel });
  }

  inspectTls(run: string, host: string, port: number): Promise<TlsReport | null> {
    return this.call('tls_inspect', { run, host, port });
  }

  sendHttp(run: string, request: HttpRequest): Promise<HttpResponse | null> {
    return this.call('http_send', { run, request });
  }

  /** Sélecteur du système. `null` s'il est annulé. */
  openDocument(): Promise<Document | null> {
    return this.call('document_open');
  }

  /** Sans `path`, l'emplacement est demandé. Rend le chemin, ou `null` si ce choix est annulé. */
  saveDocument(
    path: string | null,
    name: string,
    text: string,
    crlf: boolean,
  ): Promise<string | null> {
    return this.call('document_save', { path, name, text, crlf });
  }

  /** Clés du coffre et de `~/.ssh`. Aucune clé privée. */
  sshKeys(): Promise<KeyRing> {
    return this.call('ssh_keys_get');
  }

  /** Crée une clé dans le coffre et rend l'identifiant de son secret. */
  generateSshKey(name: string, kind: KeyKind, passphrase: string | null): Promise<string> {
    return this.call('ssh_key_generate', { name, kind, passphrase });
  }

  /** `file` : clé de `~/.ssh`. Sans lui, le sélecteur du système s'ouvre. `null` s'il est annulé. */
  importSshKey(file: string | null, passphrase: string | null): Promise<string | null> {
    return this.call('ssh_key_import', { file, passphrase });
  }

  /** `false` si l'enregistrement est annulé. */
  exportSshKey(id: string, passphrase: string | null): Promise<boolean> {
    return this.call('ssh_key_export', { id, passphrase });
  }

  /** Autorise une clé sur un serveur connecté. `false` si elle l'était déjà. */
  installSshKey(session: string, publicKey: string, comment: string): Promise<boolean> {
    return this.call('ssh_key_install', { session, publicKey, comment });
  }

  onTransferChanged(handler: (state: TransferState) => void): Promise<UnlistenFn> {
    return listen<TransferState>('transfer-changed', (event) => handler(event.payload));
  }

  onVaultChanged(handler: () => void): Promise<UnlistenFn> {
    return listen('vault-changed', () => handler());
  }

  onMenuAction(handler: (id: string) => void): Promise<UnlistenFn> {
    return listen<string>('menu-action', (event) => handler(event.payload));
  }

  onAccentChanged(handler: (accent: string | null) => void): Promise<UnlistenFn> {
    return listen<string | null>('accent-changed', (event) => handler(event.payload));
  }

  private async call<T>(
    command: string,
    args?: Record<string, unknown> | Uint8Array,
    options?: InvokeOptions,
  ): Promise<T> {
    try {
      return await invoke<T>(command, args, options);
    } catch (cause) {
      throw AppFailure.from(cause);
    }
  }
}
