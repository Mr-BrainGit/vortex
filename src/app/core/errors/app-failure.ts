import type { AppError } from '../ipc/bindings/AppError';

/** Erreur du cœur Rust, déjà rédigée pour l'utilisateur. */
export class AppFailure extends Error {
  readonly code: AppError['code'];
  readonly action: string | null;
  readonly detail: string | null;

  constructor(error: AppError) {
    super(error.message);
    this.name = 'AppFailure';
    this.code = error.code;
    this.action = error.action;
    this.detail = error.detail;
  }

  /** Tauri rejette avec l'objet sérialisé, ou avec un texte si l'appel lui-même est refusé. */
  static from(cause: unknown): AppFailure {
    if (cause instanceof AppFailure) return cause;
    if (isAppError(cause)) return new AppFailure(cause);
    return new AppFailure({
      code: 'internal',
      message: 'Vortex a rencontré une erreur inattendue.',
      action: 'Réessayez. Si l’erreur revient, redémarrez Vortex.',
      detail: cause instanceof Error ? cause.message : typeof cause === 'string' ? cause : null,
    });
  }
}

function isAppError(value: unknown): value is AppError {
  return typeof value === 'object' && value !== null && 'code' in value && 'message' in value;
}
