import { Component, inject } from '@angular/core';
import { Editors } from '../core/state/editors';
import { ConnectionEditor } from '../features/connections/connection-editor';
import { ImportSheet } from '../features/exchange/import-sheet';
import { ConflictSheet } from '../features/files/conflict-sheet';
import { ModeSheet } from '../features/files/mode-sheet';
import { NameSheet } from '../features/files/name-sheet';
import { TextEditor } from '../features/files/text-editor';
import { BroadcastSheet } from '../features/terminal/broadcast-sheet';
import { OpenServersSheet } from '../features/terminal/open-servers-sheet';
import { GeneratorSheet } from '../features/secrets/generator-sheet';
import { KeyExportSheet } from '../features/ssh-keys/key-export-sheet';
import { KeyImportSheet } from '../features/ssh-keys/key-import-sheet';
import { KeyInstallSheet } from '../features/ssh-keys/key-install-sheet';
import { KeySheet } from '../features/ssh-keys/key-sheet';
import { SecretEditor } from '../features/secrets/secret-editor';
import { VaultSheet } from '../features/secrets/vault-sheet';
import { WorkspacesSheet } from '../features/terminal/workspaces-sheet';
import { FolderEditor } from '../features/folders/folder-editor';

/** Les feuilles de saisie s'ouvrent depuis n'importe quel écran. Leur code n'est chargé qu'au besoin. */
@Component({
  selector: 'app-editor-host',
  imports: [
    BroadcastSheet,
    ConflictSheet,
    ConnectionEditor,
    FolderEditor,
    GeneratorSheet,
    ImportSheet,
    KeyExportSheet,
    KeyImportSheet,
    KeyInstallSheet,
    KeySheet,
    ModeSheet,
    NameSheet,
    OpenServersSheet,
    SecretEditor,
    TextEditor,
    VaultSheet,
    WorkspacesSheet,
  ],
  template: `
    @if (editors.current(); as editor) {
      @switch (editor.kind) {
        @case ('connection') {
          @defer (on immediate) {
            <app-connection-editor
              [id]="editor.id"
              [folderId]="editor.folderId"
              (closed)="editors.close()"
            />
          }
        }
        @case ('folder') {
          @defer (on immediate) {
            <app-folder-editor
              [id]="editor.id"
              [parentId]="editor.parentId"
              (closed)="editors.close()"
            />
          }
        }
        @case ('import') {
          @defer (on immediate) {
            <app-import-sheet (closed)="editors.close()" />
          }
        }
        @case ('open') {
          @defer (on immediate) {
            <app-open-servers-sheet
              [name]="editor.name"
              [ids]="editor.ids"
              (closed)="editors.close()"
            />
          }
        }
        @case ('broadcast') {
          @defer (on immediate) {
            <app-broadcast-sheet (closed)="editors.close()" />
          }
        }
        @case ('workspaces') {
          @defer (on immediate) {
            <app-workspaces-sheet (closed)="editors.close()" />
          }
        }
        @case ('secret') {
          @defer (on immediate) {
            <app-secret-editor [id]="editor.id" (closed)="editors.close()" />
          }
        }
        @case ('generator') {
          @defer (on immediate) {
            <app-generator-sheet (closed)="editors.close()" />
          }
        }
        @case ('ssh-key') {
          @defer (on immediate) {
            <app-key-sheet (closed)="editors.close()" />
          }
        }
        @case ('ssh-key-import') {
          @defer (on immediate) {
            <app-key-import-sheet
              [file]="editor.file"
              [encrypted]="editor.encrypted"
              (closed)="editors.close()"
            />
          }
        }
        @case ('ssh-key-export') {
          @defer (on immediate) {
            <app-key-export-sheet
              [id]="editor.id"
              [name]="editor.name"
              (closed)="editors.close()"
            />
          }
        }
        @case ('ssh-key-install') {
          @defer (on immediate) {
            <app-key-install-sheet
              [name]="editor.name"
              [publicKey]="editor.publicKey"
              (closed)="editors.close()"
            />
          }
        }
        @case ('file-name') {
          @defer (on immediate) {
            <app-name-sheet
              [heading]="editor.heading"
              [primary]="editor.primary"
              [value]="editor.value"
              [submit]="editor.submit"
              (closed)="editors.close()"
            />
          }
        }
        @case ('file-mode') {
          @defer (on immediate) {
            <app-mode-sheet
              [label]="editor.label"
              [mode]="editor.mode"
              [submit]="editor.submit"
              (closed)="editors.close()"
            />
          }
        }
        @case ('file-conflict') {
          @defer (on immediate) {
            <app-conflict-sheet
              [existing]="editor.existing"
              [resolve]="editor.resolve"
              (closed)="editors.close()"
            />
          }
        }
        @case ('file-text') {
          @defer (on immediate) {
            <app-text-editor
              [pane]="editor.pane"
              [path]="editor.path"
              [saved]="editor.saved"
              (closed)="editors.close()"
            />
          }
        }
        @case ('vault') {
          @defer (on immediate) {
            <app-vault-sheet [task]="editor.task" (closed)="editors.close()" />
          }
        }
      }
    }
  `,
})
export class EditorHost {
  protected readonly editors = inject(Editors);
}
