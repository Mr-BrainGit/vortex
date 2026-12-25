import { Injectable, computed, inject, signal } from '@angular/core';
import { AppStore } from './app.store';

export const SIDEBAR_MIN = 200;
export const SIDEBAR_MAX = 360;
const NARROW = '(max-width: 959px)';

/**
 * Repli de la barre latérale. Le choix est mémorisé. Sous 960 px, elle se replie
 * d'office et l'ouvrir reste temporaire : le choix mémorisé n'est pas modifié.
 */
@Injectable({ providedIn: 'root' })
export class SidebarState {
  private readonly store = inject(AppStore);
  private readonly narrow = signal(false);
  private readonly openedWhileNarrow = signal(false);
  private readonly draggedWidth = signal<number | null>(null);

  readonly collapsed = computed(() =>
    this.narrow() ? !this.openedWhileNarrow() : (this.store.settings()?.sidebarCollapsed ?? false),
  );
  readonly width = computed(
    () => this.draggedWidth() ?? this.store.settings()?.sidebarWidth ?? 248,
  );

  constructor() {
    const query = matchMedia(NARROW);
    this.narrow.set(query.matches);
    query.addEventListener('change', (event) => {
      this.narrow.set(event.matches);
      this.openedWhileNarrow.set(false);
    });
  }

  toggle(): void {
    if (this.narrow()) this.openedWhileNarrow.update((open) => !open);
    else void this.store.updateSettings({ sidebarCollapsed: !this.collapsed() });
  }

  /** Pendant le glissement, rien n'est écrit dans la base. */
  preview(width: number): void {
    this.draggedWidth.set(clamp(width));
  }

  async commit(width = this.width()): Promise<void> {
    await this.store.updateSettings({ sidebarWidth: clamp(width) });
    this.draggedWidth.set(null);
  }
}

const clamp = (width: number) => Math.round(Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, width)));
