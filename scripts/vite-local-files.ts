import { execFile } from 'node:child_process';
import { createReadStream, type Stats } from 'node:fs';
import { stat } from 'node:fs/promises';
import { dirname, isAbsolute } from 'node:path';
import type { Plugin } from 'vite';
import { moved, moveOf, nearby, type Move } from './local-files/paths';
import { recentPaths } from './local-files/recent';

/** Where the demo asks for a file on this computer by its path. */
export const LOCAL_FILE_ROUTE = '/@uniview/local-file';

/** CAD files only; Creo also keeps versions as `bolt.prt.3`. */
const CAD_FILE =
  /\.(ipt|iam|ipn|sldprt|sldasm|prt|asm|xpr|xas|par|psm|catpart|catproduct|cgr|x_t|x_b|xmt_txt|xmt_bin|jt|step|stp|stpz|p21|iges|igs|3dm|f3d|f3z|sat|sab|smt|smb|fcstd|glb|gltf|bin|stl|obj|3mf|usd|usda|usdc|usdz)(\.\d+)?$/i;

const LOOPBACK = new Set(['127.0.0.1', '::1', '::ffff:127.0.0.1']);

/** Mapped network drives on Windows, as [`W:`, `\\server\share`]. */
let mapped: Promise<[string, string][]> | undefined;
function drives(): Promise<[string, string][]> {
  if (process.platform !== 'win32') return Promise.resolve([]);
  mapped ??= new Promise((done) => {
    execFile('net', ['use'], { windowsHide: true }, (error, out) => {
      if (error) return done([]);
      const pairs: [string, string][] = [];
      for (const line of out.split(/\r?\n/)) {
        const found = /\s([A-Z]:)\s+(\\\\\S+)/i.exec(line);
        if (found) pairs.push([found[1].toUpperCase(), found[2]]);
      }
      done(pairs);
    });
  });
  return mapped;
}

/**
 * The places a stored path may name: itself, and the same file through a
 * mapped drive (`W:\a.ipt` is `\\server\work\a.ipt`), as assemblies keep
 * whichever form the computer that saved them used.
 */
async function places(path: string): Promise<string[]> {
  const all = [path];
  const lower = path.toLowerCase();
  for (const [drive, share] of await drives()) {
    if (lower.startsWith(drive.toLowerCase() + '\\')) all.push(share + path.slice(2));
    else if (lower.startsWith(share.toLowerCase() + '\\'))
      all.push(drive + path.slice(share.length));
  }
  return all;
}

/** A file, or nothing; a network server that does not answer is given up on. */
const silent = new Set<string>();
async function fileAt(path: string): Promise<Stats | null> {
  const server = /^[\\/]{2}([^\\/]+)/.exec(path)?.[1].toLowerCase();
  if (server && silent.has(server)) return null;
  let late: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<'late'>((done) => (late = setTimeout(() => done('late'), 2000)));
  const found = await Promise.race([stat(path).catch(() => null), timeout]);
  clearTimeout(late);
  if (found === 'late') {
    if (server) silent.add(server);
    return null;
  }
  return found?.isFile() ? found : null;
}

/** The folder of the assembly the user picked, found by its name and size. */
const folders = new Map<string, { at: number; folder: Promise<string | null> }>();
function assemblyFolder(name: string, size: number): Promise<string | null> {
  const key = `${name}\0${size}`;
  const known = folders.get(key);
  if (known && Date.now() - known.at < 30_000) return known.folder;
  const folder = (async () => {
    for (const path of await recentPaths(name)) {
      const file = await fileAt(path);
      if (file && (!size || file.size === size)) return dirname(path);
    }
    return null;
  })();
  folders.set(key, { at: Date.now(), folder });
  return folder;
}

/** Roots projects were seen to move between, newest first. */
const moves: Move[] = [];

/**
 * A part by its stored path: there, through a mapped drive, under a root the
 * project moved from, or next to the assembly (see local-files/paths.ts).
 */
async function findFile(stored: string, folder: string | null): Promise<[string, Stats] | null> {
  if (isAbsolute(stored)) {
    for (const place of await places(stored)) {
      const file = await fileAt(place);
      if (file) return [place, file];
    }
  }
  const viaMoves = async (): Promise<[string, Stats] | null> => {
    for (const move of moves) {
      const place = moved(stored, move);
      const file = place && (await fileAt(place));
      if (file) return [place, file];
    }
    return null;
  };
  const found = await viaMoves();
  if (found || !folder) return found;
  // The parts of an assembly are asked for all at once: the first search
  // near its folder runs alone, so the move it learns spares the others.
  const first = searches.get(folder);
  if (!first) {
    const search = searchNear(stored, folder);
    searches.set(folder, search);
    return search;
  }
  await first;
  return (await viaMoves()) ?? searchNear(stored, folder);
}

/** The first search near each assembly folder, which others wait for. */
const searches = new Map<string, Promise<unknown>>();

async function searchNear(stored: string, folder: string): Promise<[string, Stats] | null> {
  for (const { place, base, kept } of nearby(stored, folder)) {
    const file = await fileAt(place);
    if (!file) continue;
    const move = moveOf(stored, base, kept);
    if (move && !moves.some((m) => m.from.toLowerCase() === move.from.toLowerCase())) {
      moves.unshift(move);
      moves.length = Math.min(moves.length, 8);
    }
    return [place, file];
  }
  return null;
}

/**
 * Lets the demo on the dev server read the parts of an assembly from the
 * paths the assembly stores, so they load without the user picking them.
 * Only for the dev server on this computer, only for the demo page itself
 * and only for CAD files: a web page on its own may not read files by path.
 */
export function localFiles(): Plugin {
  return {
    name: 'uniview-local-files',
    apply: 'serve',
    configureServer(server) {
      server.middlewares.use(LOCAL_FILE_ROUTE, (request, response) => {
        const answer = (status: number) => {
          response.statusCode = status;
          response.end();
        };
        // Only this computer, even when the server is shared with --host, and
        // only the page itself: browsers mark a request another site makes.
        const local = LOOPBACK.has(request.socket.remoteAddress ?? '');
        if (
          !local ||
          request.method !== 'GET' ||
          request.headers['sec-fetch-site'] !== 'same-origin'
        )
          return answer(403);
        const query = new URL(request.url ?? '', 'http://localhost').searchParams;
        const path = query.get('path') ?? '';
        const from = query.get('from') ?? '';
        if (!CAD_FILE.test(path)) return answer(404);
        void (from ? assemblyFolder(from, Number(query.get('size')) || 0) : Promise.resolve(null))
          .then((folder) => findFile(path, folder))
          .then((found) => {
            if (!found) return answer(404);
            const [place, file] = found;
            // The browser keeps a part and asks again only whether it changed,
            // so opening an assembly again reads nothing from a slow share.
            const version = `"${file.size}-${Math.trunc(file.mtimeMs)}"`;
            response.setHeader('Cache-Control', 'no-cache');
            response.setHeader('ETag', version);
            if (request.headers['if-none-match'] === version) return answer(304);
            response.setHeader('Content-Type', 'application/octet-stream');
            response.setHeader('Content-Length', file.size);
            createReadStream(place)
              .on('error', () => response.destroy())
              .pipe(response);
          });
      });
    },
  };
}
