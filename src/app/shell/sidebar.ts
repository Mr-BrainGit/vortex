import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, inject } from '@angular/core';
import { RouterLink, RouterLinkActive } from '@angular/router';
import { LucideDynamicIcon, LucidePanelLeft, LucidePlus, LucideSearch } from '@lucide/angular';
import { Actions } from '../core/actions/actions';
import { LIBRARY_SECTIONS, SETTINGS_SECTION, TOOL_SECTIONS } from '../core/actions/sections';
import { AppStore } from '../core/state/app.store';
import { DragSession } from '../core/drag/drag-session';
import { LibraryStore } from '../core/state/library.store';
import { FolderTree } from '../features/folders/folder-tree';
import { Logo } from './logo';

@Component({
  selector: 'app-sidebar',
  imports: [
    FolderTree,
    Logo,
    NgTemplateOutlet,
    LucideDynamicIcon,
    LucidePanelLeft,
    LucidePlus,
    LucideSearch,
    RouterLink,
    RouterLinkActive,
  ],
  host: { class: 'flex h-full min-h-0 flex-col' },
  templateUrl: './sidebar.html',
})
export class Sidebar {
  protected readonly actions = inject(Actions);
  protected readonly store = inject(AppStore);
  protected readonly drag = inject(DragSession);
  private readonly data = inject(LibraryStore);
  protected readonly counts = computed<Record<string, number>>(() => ({
    connections: this.data.connections().length,
    favorites: this.data.favoriteCount(),
  }));
  protected readonly library = LIBRARY_SECTIONS;
  protected readonly tools = TOOL_SECTIONS;
  protected readonly settings = SETTINGS_SECTION;
}
