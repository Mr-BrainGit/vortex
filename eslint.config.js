// @ts-check
const eslint = require('@eslint/js');
const { defineConfig } = require('eslint/config');
const tseslint = require('typescript-eslint');
const angular = require('angular-eslint');

const FEATURES = [
  'connections',
  'dashboard',
  'exchange',
  'files',
  'folders',
  'history',
  'secrets',
  'settings',
  'ssh-keys',
  'terminal',
  'toolbox',
];

const forbid = (files, patterns) => ({
  files,
  rules: { 'no-restricted-imports': ['error', { patterns }] },
});
const noTauri = {
  group: ['@tauri-apps/*'],
  message: 'Seuls core/ipc et core/window parlent à Tauri.',
};

module.exports = defineConfig([
  // Généré depuis Rust par `cargo test`.
  { ignores: ['src/app/core/ipc/bindings/**', 'dist/**', 'src-tauri/**'] },
  {
    files: ['**/*.ts'],
    extends: [
      eslint.configs.recommended,
      tseslint.configs.recommended,
      tseslint.configs.stylistic,
      angular.configs.tsRecommended,
    ],
    processor: angular.processInlineTemplates,
    rules: {
      '@angular-eslint/directive-selector': [
        'error',
        {
          type: 'attribute',
          prefix: 'app',
          style: 'camelCase',
        },
      ],
      '@angular-eslint/component-selector': [
        'error',
        {
          type: 'element',
          prefix: 'app',
          style: 'kebab-case',
        },
      ],
    },
  },
  {
    files: ['**/*.html'],
    extends: [angular.configs.templateRecommended, angular.configs.templateAccessibility],
    rules: {},
  },
  // Sens unique des dépendances : shell → features → shared → core.
  forbid(['src/app/*.ts', 'src/app/shell/**/*.ts'], [noTauri]),
  forbid(
    ['src/app/shared/**/*.ts'],
    [
      noTauri,
      { group: ['**/features/**', '**/shell/**'], message: 'shared ne dépend que de core.' },
    ],
  ),
  forbid(
    ['src/app/core/!(ipc|window)/**/*.ts'],
    [
      noTauri,
      {
        group: ['**/features/**', '**/shell/**', '**/shared/**'],
        message: 'core ne dépend de rien.',
      },
    ],
  ),
  // Une fonctionnalité n'en importe jamais une autre.
  ...FEATURES.map((feature) =>
    forbid(
      [`src/app/features/${feature}/**/*.ts`],
      [
        noTauri,
        {
          group: ['**/shell/**', ...FEATURES.filter((f) => f !== feature).map((f) => `**/${f}/**`)],
          message: 'Une fonctionnalité ne dépend ni du cadre ni d’une autre fonctionnalité.',
        },
      ],
    ),
  ),
]);
