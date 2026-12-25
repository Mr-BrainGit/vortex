import { Injectable, signal } from '@angular/core';

const KEY = 'vortex.expanded-folders';

function read(): ReadonlySet<string> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return new Set(Array.isArray(value) ? value.filter((id) => typeof id === 'string') : []);
  } catch {
    return new Set();
  }
}

/** Dossiers ouverts, gardés d'un lancement à l'autre. Confort d'affichage, pas une donnée. */
@Injectable({ providedIn: 'root' })
export class ExpandedFolders {
  private readonly state = signal(read());
  readonly ids = this.state.asReadonly();

  set(id: string, expanded: boolean): void {
    this.state.update((ids) => {
      const next = new Set(ids);
      if (expanded) next.add(id);
      else next.delete(id);
      return next;
    });
    localStorage.setItem(KEY, JSON.stringify([...this.state()]));
  }

  toggle(id: string): void {
    this.set(id, !this.state().has(id));
  }
}
