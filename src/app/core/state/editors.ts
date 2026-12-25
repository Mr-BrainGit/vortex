import { Injectable, signal } from '@angular/core';
import type { Conflict } from '../ipc/bindings/Conflict';
import type { Existing } from '../ipc/bindings/Existing';
import type { Pane } from '../sessions/sessions';

export type VaultTask = 'password' | 'recovery' | 'export' | 'import';

export type Editor =
  | { readonly kind: 'connection'; readonly id: string | null; readonly folderId: string | null }
  | { readonly kind: 'folder'; readonly id: string | null; readonly parentId: string | null }
  | { readonly kind: 'import' }
  /** Ouverture groupée : la liste est montrée avant toute connexion. */
  | { readonly kind: 'open'; readonly name: string; readonly ids: readonly string[] }
  | { readonly kind: 'broadcast' }
  | { readonly kind: 'workspaces' }
  | { readonly kind: 'secret'; readonly id: string | null }
  | { readonly kind: 'generator' }
  | { readonly kind: 'ssh-key' }
  /** `file` : clé de `~/.ssh`. Sans lui, le système demande quel fichier importer. */
  | { readonly kind: 'ssh-key-import'; readonly file: string | null; readonly encrypted: boolean }
  | { readonly kind: 'ssh-key-export'; readonly id: string; readonly name: string }
  | { readonly kind: 'ssh-key-install'; readonly name: string; readonly publicKey: string }
  | { readonly kind: 'vault'; readonly task: VaultTask }
  | {
      readonly kind: 'file-name';
      readonly heading: string;
      readonly primary: string;
      readonly value: string;
      readonly submit: (name: string) => Promise<void>;
    }
  | {
      readonly kind: 'file-mode';
      readonly label: string;
      readonly mode: number;
      readonly submit: (mode: number) => Promise<void>;
    }
  /** Noms déjà pris à l'arrivée d'un transfert. Rien n'a encore été copié. */
  | {
      readonly kind: 'file-conflict';
      readonly existing: readonly Existing[];
      readonly resolve: (choice: Conflict) => void;
    }
  | {
      readonly kind: 'file-text';
      readonly pane: Pane;
      readonly path: string;
      readonly saved: () => void;
    };

/** Feuille de saisie ouverte. Une seule à la fois, demandée de n'importe où. */
@Injectable({ providedIn: 'root' })
export class Editors {
  readonly current = signal<Editor | null>(null);

  open(editor: Editor): void {
    this.current.set(editor);
  }

  close(): void {
    this.current.set(null);
  }
}
