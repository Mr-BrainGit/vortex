import { Injectable } from '@angular/core';
import { LogicalPosition } from '@tauri-apps/api/dpi';
import { Menu, type MenuOptions } from '@tauri-apps/api/menu';
import { readText, writeText } from '@tauri-apps/plugin-clipboard-manager';
import { message } from '@tauri-apps/plugin-dialog';

export type MenuEntry =
  | 'separator'
  | {
      readonly label: string;
      readonly keys?: string;
      readonly disabled?: boolean;
      /** Choix en cours, marqué d'une coche. */
      readonly checked?: boolean;
      readonly run: () => void;
    }
  | { readonly label: string; readonly items: readonly MenuEntry[] };

type NativeItem = NonNullable<MenuOptions['items']>[number];

function toNative(entry: MenuEntry): NativeItem {
  if (entry === 'separator') return { item: 'Separator' };
  if ('items' in entry) return { text: entry.label, items: entry.items.map(toNative) };
  return {
    text: entry.label,
    enabled: !entry.disabled,
    accelerator: entry.keys,
    action: () => entry.run(),
    ...(entry.checked !== undefined && { checked: entry.checked }),
  };
}

/** Menus contextuels, alertes et presse-papiers du système. */
@Injectable({ providedIn: 'root' })
export class Native {
  private menu: Menu | null = null;

  /** Au pointeur après un clic droit, sinon sous l'élément qui a le focus. */
  async contextMenu(event: MouseEvent, entries: readonly MenuEntry[]): Promise<void> {
    event.preventDefault();
    const pointer = event.button === 2 || event.ctrlKey;
    const box = (event.target as Element).getBoundingClientRect();
    // L'action d'un menu arrive après sa fermeture : il n'est libéré qu'à l'ouverture du suivant.
    const previous = this.menu;
    this.menu = await Menu.new({ items: entries.map(toNative) });
    void previous?.close();
    await this.menu.popup(pointer ? undefined : new LogicalPosition(box.left + 24, box.top + 24));
  }

  async confirm(text: string, detail: string, confirmLabel: string): Promise<boolean> {
    const answer = await message(detail, {
      title: text,
      kind: 'warning',
      buttons: { ok: confirmLabel, cancel: 'Annuler' },
    });
    return answer === confirmLabel || answer === 'Ok';
  }

  /** Deux façons de poursuivre, ou `null` pour annuler. */
  async choose(text: string, detail: string, first: string, second: string): Promise<1 | 2 | null> {
    const answer = await message(detail, {
      title: text,
      kind: 'warning',
      buttons: { yes: first, no: second, cancel: 'Annuler' },
    });
    if (answer === first || answer === 'Yes') return 1;
    return answer === second || answer === 'No' ? 2 : null;
  }

  paste(): Promise<string> {
    return readText();
  }

  copy(text: string): Promise<void> {
    return writeText(text);
  }
}
