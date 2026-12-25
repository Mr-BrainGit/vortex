import { signal } from '@angular/core';
import { Text } from '@codemirror/state';

const toText = (text: string) => Text.of(text.split('\n'));

/** Texte en cours de modification. Il survit à l'éditeur qui l'affiche. */
export class TextDocument {
  private readonly current;
  private readonly saved;
  /** Change quand le texte entier est remplacé, et non à chaque frappe. */
  readonly replaced = signal(0);

  /** Créable dans un `computed` : aucun signal n'y est modifié. */
  constructor(text = '') {
    const content = toText(text);
    this.current = signal(content);
    this.saved = signal(content);
  }

  get content(): Text {
    return this.current();
  }

  get text(): string {
    return this.current().toString();
  }

  get empty(): boolean {
    return this.current().length === 0;
  }

  get dirty(): boolean {
    return !this.current().eq(this.saved());
  }

  /** Nouveau texte, sans modification à enregistrer. */
  load(text: string): void {
    this.replace(text);
    this.markSaved();
  }

  replace(text: string): void {
    this.current.set(toText(text));
    this.replaced.update((count) => count + 1);
  }

  /** Réservé à l'éditeur. */
  edit(content: Text): void {
    this.current.set(content);
  }

  markSaved(content = this.current()): void {
    this.saved.set(content);
  }
}
