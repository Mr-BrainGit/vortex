import { Injectable, signal } from '@angular/core';

/** Serveurs que l'utilisateur a accepté de superviser, jusqu'à la fermeture de Vortex. */
@Injectable({ providedIn: 'root' })
export class Monitoring {
  private readonly servers = signal<ReadonlySet<string>>(new Set());

  enabled(connectionId: string): boolean {
    return this.servers().has(connectionId);
  }

  set(connectionId: string, on: boolean): void {
    const servers = new Set(this.servers());
    if (on) servers.add(connectionId);
    else servers.delete(connectionId);
    this.servers.set(servers);
  }
}
