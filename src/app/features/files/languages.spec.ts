import { languageLoader } from './languages';

describe('langage d’un fichier', () => {
  const same = (path: string, like: string) =>
    expect(languageLoader(path, ''), path).toBe(languageLoader(like, ''));

  it('se devine au chemin', () => {
    ['/root/.bashrc', '/etc/profile', '/srv/deploy.sh'].forEach((path) => same(path, 'a.sh'));
    ['/etc/nginx/sites-enabled/app', '/srv/nginx.conf'].forEach((p) => same(p, '/etc/nginx/x'));
    ['/etc/ssh/sshd_config', '/srv/.env.local', '/etc/hosts'].forEach((p) => same(p, 'a.ini'));
    expect(languageLoader('/srv/Dockerfile', '')).not.toBeNull();
    expect(languageLoader('/srv/notes', '')).toBeNull();
  });

  it('se devine au début du texte', () => {
    expect(languageLoader('/srv/site.conf', '# site\nserver {\n  listen 80;\n}')).toBe(
      languageLoader('/etc/nginx/x', ''),
    );
    expect(languageLoader('/srv/my.conf', '[mysqld]\nport=1')).toBe(languageLoader('a.ini', ''));
    expect(languageLoader('/srv/run', '#!/usr/bin/env bash')).toBe(languageLoader('a.sh', ''));
    expect(languageLoader('/srv/run', '#!/usr/bin/python3')).toBe(languageLoader('a.py', ''));
  });
});
