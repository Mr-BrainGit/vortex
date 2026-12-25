import { DOCUMENT, Injectable, inject, signal } from '@angular/core';

export type DragPayload =
  | { readonly kind: 'connections'; readonly ids: readonly string[] }
  | { readonly kind: 'folder'; readonly id: string }
  /** `from` : liste de fichiers d'où part le geste. */
  | { readonly kind: 'files'; readonly from: string };

/** `folderId` nul désigne la racine, ou le dossier affiché dans une liste de fichiers. */
export interface DropTarget {
  /** Liste de fichiers visée. */
  readonly filesId?: string;
  readonly folderId: string | null;
  readonly zone: 'before' | 'inside' | 'after';
}

export interface DragOptions {
  readonly label: string;
  readonly accepts: (target: DropTarget) => boolean;
  readonly drop: (target: DropTarget) => void;
}

const THRESHOLD = 5;
const EDGE = 28;

/**
 * Glisser-déposer au pointeur, identique sur les trois systèmes. Celui du navigateur entrerait en
 * conflit, sous Windows, avec le dépôt de fichiers prévu pour le transfert.
 * Une cible porte l'attribut `data-drop-folder`, vide pour la racine. Une liste de fichiers porte
 * `data-drop-files`, et ses lignes de dossier `data-drop-name`.
 */
@Injectable({ providedIn: 'root' })
export class DragSession {
  private readonly document = inject(DOCUMENT);
  readonly active = signal<{ payload: DragPayload; label: string; x: number; y: number } | null>(
    null,
  );
  readonly target = signal<DropTarget | null>(null);

  arm(start: PointerEvent, payload: DragPayload, options: DragOptions): void {
    if (start.button !== 0) return;
    const listeners = new AbortController();
    const { signal: abort } = listeners;

    const finish = () => {
      listeners.abort();
      this.active.set(null);
      this.target.set(null);
    };
    const move = (event: PointerEvent) => {
      const distance = Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY);
      if (!this.active() && distance < THRESHOLD) return;
      this.active.set({ payload, label: options.label, x: event.clientX, y: event.clientY });
      const target = this.locate(event, payload);
      this.target.set(target && options.accepts(target) ? target : null);
    };
    const up = () => {
      const target = this.target();
      if (this.active()) this.swallowClick();
      finish();
      if (target) options.drop(target);
    };

    this.document.addEventListener('pointermove', move, { signal: abort });
    this.document.addEventListener('pointerup', up, { signal: abort });
    this.document.addEventListener('pointercancel', finish, { signal: abort });
    this.document.addEventListener(
      'keydown',
      (event) => {
        if (event.key !== 'Escape' || !this.active()) return;
        event.stopPropagation();
        finish();
      },
      { signal: abort, capture: true },
    );
  }

  /** Fichiers venus d'une autre application : le système suit le pointeur à notre place. */
  hoverFiles(x: number, y: number, accepts: (filesId: string) => boolean): void {
    const target = this.files(this.document.elementFromPoint(x, y));
    this.target.set(target?.filesId && accepts(target.filesId) ? target : null);
  }

  private files(under: Element | null): DropTarget | null {
    const filesId = under?.closest<HTMLElement>('[data-drop-files]')?.dataset['dropFiles'];
    if (!filesId) return null;
    const name = under?.closest<HTMLElement>('[data-drop-name]')?.dataset['dropName'];
    return { filesId, folderId: name ?? null, zone: 'inside' };
  }

  private locate(event: PointerEvent, payload: DragPayload): DropTarget | null {
    const under = this.document.elementFromPoint(event.clientX, event.clientY);
    this.scroll(under?.closest('[data-drag-scroll]') ?? null, event.clientY);
    if (payload.kind === 'files') return this.files(under);
    const element = under?.closest<HTMLElement>('[data-drop-folder]');
    if (!element) return null;
    const folderId = element.dataset['dropFolder'] || null;
    if (payload.kind === 'connections' || !folderId) return { folderId, zone: 'inside' };
    const box = element.getBoundingClientRect();
    const ratio = (event.clientY - box.top) / box.height;
    return { folderId, zone: ratio < 0.28 ? 'before' : ratio > 0.72 ? 'after' : 'inside' };
  }

  private scroll(container: Element | null, y: number): void {
    if (!container) return;
    const box = container.getBoundingClientRect();
    if (y < box.top + EDGE) container.scrollBy({ top: -14 });
    else if (y > box.bottom - EDGE) container.scrollBy({ top: 14 });
  }

  /** Le relâchement ne doit pas compter comme un clic sur la ligne survolée. */
  private swallowClick(): void {
    const stop = (event: Event) => event.stopPropagation();
    this.document.addEventListener('click', stop, { capture: true, once: true });
    setTimeout(() => this.document.removeEventListener('click', stop, { capture: true }));
  }
}
