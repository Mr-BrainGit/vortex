import { computed, signal, type Signal } from '@angular/core';

/** Sélection d'une liste : simple, étendue avec Maj, ou ligne à ligne avec Cmd ou Ctrl. */
export class Selection {
  private readonly chosen = signal<ReadonlySet<string>>(new Set());
  private anchor: string | null = null;

  /** Une ligne filtrée ou supprimée quitte la sélection : on n'agit que sur ce qui se voit. */
  readonly ids = computed(() => new Set(this.order().filter((id) => this.chosen().has(id))));
  private readonly activeId = signal<string | null>(null);
  /** Rang de la ligne active, ou -1. */
  readonly active = computed(() => this.order().indexOf(this.activeId() ?? ''));

  constructor(private readonly order: Signal<readonly string[]>) {}

  only(id: string): void {
    this.anchor = id;
    this.activeId.set(id);
    this.chosen.set(new Set([id]));
  }

  toggle(id: string): void {
    this.anchor = id;
    this.activeId.set(id);
    this.chosen.update((ids) => {
      const next = new Set(ids);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  extend(id: string): void {
    const order = this.order();
    const from = order.indexOf(this.anchor ?? id);
    const to = order.indexOf(id);
    if (from < 0) {
      this.only(id);
      return;
    }
    this.activeId.set(id);
    this.chosen.set(new Set(order.slice(Math.min(from, to), Math.max(from, to) + 1)));
  }

  all(): void {
    this.chosen.set(new Set(this.order()));
  }

  clear(): void {
    this.anchor = null;
    this.activeId.set(null);
    this.chosen.set(new Set());
  }
}
