import { Injectable, signal, type WritableSignal } from '@angular/core';

/**
 * Saisies et résultats des outils, gardés d'un écran à l'autre jusqu'à la fermeture de Vortex.
 * Rien n'est écrit sur le disque : une requête HTTP peut contenir un jeton.
 */
@Injectable({ providedIn: 'root' })
export class ToolMemory {
  private readonly values = new Map<string, unknown>();

  keep<T>(key: string, create: () => T): T {
    if (!this.values.has(key)) this.values.set(key, create());
    return this.values.get(key) as T;
  }

  signal<T>(key: string, initial: T): WritableSignal<T> {
    return this.keep(key, () => signal(initial));
  }
}
