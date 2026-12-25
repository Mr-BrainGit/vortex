import {
  ApplicationConfig,
  ErrorHandler,
  inject,
  provideAppInitializer,
  provideBrowserGlobalErrorListeners,
} from '@angular/core';
import { provideRouter, withComponentInputBinding, withHashLocation } from '@angular/router';
import { routes } from './app.routes';
import { NoticeErrorHandler } from './core/errors/notices';
import { AppStore } from './core/state/app.store';

export const appConfig: ApplicationConfig = {
  providers: [
    provideBrowserGlobalErrorListeners(),
    provideRouter(routes, withComponentInputBinding(), withHashLocation()),
    provideAppInitializer(() => inject(AppStore).load()),
    { provide: ErrorHandler, useClass: NoticeErrorHandler },
  ],
};
