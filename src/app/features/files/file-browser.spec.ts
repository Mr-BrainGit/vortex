import type { Machine } from '../../core/files/transfers';
import type { FolderListing } from '../../core/ipc/bindings/FolderListing';
import type { CoreApi } from '../../core/ipc/core-api';
import { FileBrowser } from './file-browser';

const folder = (path: string, ...names: string[]): FolderListing => ({
  path,
  crumbs: [],
  separator: '/',
  entries: names.map((name) => ({
    name,
    kind: 'file',
    link: false,
    hidden: false,
    size: 0,
    modified: null,
    mode: null,
  })),
});

describe('FileBrowser', () => {
  function browser() {
    const answers: {
      resolve: (listing: FolderListing) => void;
      reject: (cause: unknown) => void;
    }[] = [];
    const api = {
      listRemote: () => new Promise((resolve, reject) => answers.push({ resolve, reject })),
    } as unknown as CoreApi;
    const reported: unknown[] = [];
    const machine = { session: { handle: 'h' } } as unknown as Machine;
    const files = new FileBrowser(api, (cause) => reported.push(cause), machine);
    const names = () => files.rows().map(({ name }) => name);
    return { files, answers, reported, names };
  }

  it('montre tout de suite un dossier déjà vu, puis ce que le serveur en dit', async () => {
    const { files, answers, names } = browser();
    let opening = files.open('/a');
    answers[0].resolve(folder('/a', 'un'));
    await opening;
    opening = files.open('/b');
    expect(names()).toEqual(['un']);
    answers[1].resolve(folder('/b', 'deux'));
    await opening;

    opening = files.open('/a');
    expect([files.listing()?.path, names(), files.loading()]).toEqual(['/a', ['un'], true]);
    files.selection.only('un');
    answers[2].resolve(folder('/a', 'un', 'trois'));
    await opening;
    expect(names()).toEqual(['trois', 'un']);
    expect([...files.selection.ids()]).toEqual(['un']);
  });

  it('revient où l’on était si le dossier déjà vu n’est plus lisible', async () => {
    const { files, answers, reported } = browser();
    for (const [at, path] of ['/a', '/b'].entries()) {
      const opening = files.open(path);
      answers[at].resolve(folder(path));
      await opening;
    }
    const opening = files.open('/a');
    answers[2].reject(new Error('refusé'));
    await opening;
    expect([files.listing()?.path, reported.length]).toEqual(['/b', 1]);
  });
});
