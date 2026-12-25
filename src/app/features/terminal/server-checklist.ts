import { Component, input, output } from '@angular/core';
import type { Server } from '../../core/state/library.store';
import { serverClass } from '../../shared/look';

export interface ServerRow {
  readonly id: string;
  readonly server: Server;
}

/** Serveurs concernés par une action groupée, avec leur adresse et leur environnement. */
@Component({
  selector: 'app-server-checklist',
  template: `
    <ul class="form-group m-0 max-h-[38vh] list-none overflow-y-auto">
      @for (row of rows(); track row.id) {
        <li class="border-line not-last:border-b">
          <label class="flex min-h-8 items-center gap-2.5" [for]="'server-' + row.id">
            @if (!locked()) {
              <input
                type="checkbox"
                [id]="'server-' + row.id"
                [checked]="selected().has(row.id)"
                (change)="toggle(row.id)"
              />
            }
            <span class="size-2 shrink-0 rounded-full bg-current" [class]="color(row)"></span>
            <span class="flex-1 truncate">{{ row.server.connection.name }}</span>
            <span class="truncate font-mono text-xs text-muted">{{
              row.server.connection.host
            }}</span>
          </label>
        </li>
      }
    </ul>
  `,
})
export class ServerChecklist {
  readonly rows = input.required<readonly ServerRow[]>();
  readonly selected = input.required<ReadonlySet<string>>();
  readonly locked = input(false);
  readonly changed = output<ReadonlySet<string>>();

  protected color({ server }: ServerRow): string {
    return serverClass(server.connection.color, server.folder);
  }

  protected toggle(id: string): void {
    const ids = new Set(this.selected());
    if (!ids.delete(id)) ids.add(id);
    this.changed.emit(ids);
  }
}
