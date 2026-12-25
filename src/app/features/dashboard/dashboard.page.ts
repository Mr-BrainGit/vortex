import { Component, computed, effect, inject, untracked } from '@angular/core';
import { LucideServer, LucideStar } from '@lucide/angular';
import { Actions } from '../../core/actions/actions';
import { LibraryActions } from '../../core/actions/library-actions';
import { LibraryStore } from '../../core/state/library.store';
import { SESSION_STATES, environmentClass } from '../../shared/look';
import { Button } from '../../shared/ui/button';
import { EmptyState } from '../../shared/ui/empty-state';
import { Failure } from '../../shared/ui/failure';
import { Page } from '../../shared/ui/page';
import { DashboardStore } from './dashboard.store';
import { relativeTime } from '../../shared/relative-time';

@Component({
  selector: 'app-dashboard-page',
  imports: [Button, EmptyState, Failure, LucideServer, LucideStar, Page],
  templateUrl: './dashboard.page.html',
})
export class DashboardPage {
  protected readonly store = inject(DashboardStore);
  protected readonly actions = inject(Actions);
  protected readonly library = inject(LibraryActions);
  protected readonly states = SESSION_STATES;
  protected readonly serverIcon = LucideServer;
  protected readonly color = environmentClass;
  protected readonly time = relativeTime;

  protected readonly figures = computed(() => {
    const summary = this.store.summary();
    if (!summary) return [];
    const {
      serverCount: servers,
      activeSessionCount: sessions,
      favoriteCount: favorites,
    } = summary;
    return [
      { value: servers, label: servers > 1 ? 'serveurs enregistrés' : 'serveur enregistré' },
      { value: sessions, label: sessions > 1 ? 'sessions actives' : 'session active' },
      { value: favorites, label: favorites > 1 ? 'favoris' : 'favori' },
    ];
  });

  constructor() {
    // Relu à l'ouverture, puis après chaque modification des connexions.
    const library = inject(LibraryStore);
    effect(() => {
      library.connections();
      untracked(() => void this.store.load());
    });
  }
}
