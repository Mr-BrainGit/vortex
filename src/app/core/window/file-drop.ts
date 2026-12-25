import { Injectable, inject } from '@angular/core';
import { listen } from '@tauri-apps/api/event';
import { DragSession } from '../drag/drag-session';
import { AppStore } from '../state/app.store';

interface Payload {
  readonly paths?: readonly string[];
  readonly position: { readonly x: number; readonly y: number };
}

/** Reçoit des fichiers déposés. `folder` : ligne de dossier survolée, ou `null` pour le dossier affiché. */
export type DropHandler = (paths: readonly string[], folder: string | null) => void;

/** Fichiers glissés depuis le Finder ou l'Explorateur. Le système en donne les chemins, pas le contenu. */
@Injectable({ providedIn: 'root' })
export class FileDrop {
  private readonly drag = inject(DragSession);
  private readonly app = inject(AppStore);
  private readonly handlers = new Map<string, DropHandler>();
  private listening = false;

  /** `id` est la valeur de l'attribut `data-drop-files` de la zone. Rend de quoi se retirer. */
  accept(id: string, handler: DropHandler): () => void {
    this.handlers.set(id, handler);
    if (!this.listening) {
      this.listening = true;
      void this.listen();
    }
    return () => this.handlers.delete(id);
  }

  private async listen(): Promise<void> {
    const hover = ({ payload }: { payload: Payload }) => {
      const { x, y } = this.point(payload);
      this.drag.hoverFiles(x, y, (id) => this.handlers.has(id));
    };
    await listen<Payload>('tauri://drag-enter', hover);
    await listen<Payload>('tauri://drag-over', hover);
    await listen('tauri://drag-leave', () => this.drag.target.set(null));
    await listen<Payload>('tauri://drag-drop', (event) => {
      hover(event);
      const target = this.drag.target();
      this.drag.target.set(null);
      if (target?.filesId && event.payload.paths?.length) {
        this.handlers.get(target.filesId)?.(event.payload.paths, target.folderId);
      }
    });
  }

  /** Windows compte en pixels de l'écran ; macOS et Linux donnent déjà des points. */
  private point({ position }: Payload): { x: number; y: number } {
    const scale = this.app.platform() === 'windows' ? window.devicePixelRatio : 1;
    return { x: position.x / scale, y: position.y / scale };
  }
}
