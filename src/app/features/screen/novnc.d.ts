/** noVNC ne fournit pas ses types. Seul ce que Vortex utilise est décrit ici. */
declare module '@novnc/novnc' {
  interface RfbEvents {
    connect: CustomEvent;
    disconnect: CustomEvent<{ clean: boolean }>;
    clipboard: CustomEvent<{ text: string }>;
  }
  export default class RFB {
    constructor(target: HTMLElement, channel: object, options?: { shared?: boolean });
    /** Propre à noVNC : à vérifier à chaque changement de version. */
    readonly _decoders: Record<number, object>;
    viewOnly: boolean;
    scaleViewport: boolean;
    background: string;
    addEventListener<K extends keyof RfbEvents>(
      type: K,
      listener: (event: RfbEvents[K]) => void,
    ): void;
    clipboardPasteFrom(text: string): void;
    disconnect(): void;
    focus(options?: FocusOptions): void;
    sendCtrlAltDel(): void;
    sendKey(keysym: number, code: string, down: boolean): void;
  }
}
