/**
 * Gèle `Object.prototype` avant tout le reste : une donnée piégée ne peut pas changer le
 * comportement de l'interface en y ajoutant des propriétés.
 *
 * L'option `freezePrototype` de Tauri ferait de même, mais elle empêche xterm.js de se charger :
 * il donne son propre `toString` à certains de ses objets, ce qu'un prototype gelé interdit.
 * Un accesseur l'autorise sur l'objet concerné, sans jamais toucher au prototype.
 */
const original = Object.prototype.toString;

Object.defineProperty(Object.prototype, 'toString', {
  get: () => original,
  set(this: object, value: unknown) {
    if (this === Object.prototype) throw new TypeError('Object.prototype est gelé.');
    Object.defineProperty(this, 'toString', {
      value,
      writable: true,
      enumerable: true,
      configurable: true,
    });
  },
});
Object.freeze(Object.prototype);

export {};
