// The place in the interface is kept in the address, so that going back and bookmarks work.

export interface Route {
  /** Parts of the path: `['study', 'my solve']`. */
  path: string[];
  query: URLSearchParams;
}

export function parseRoute(hash: string): Route {
  const [path, query] = hash.replace(/^#\/?/, '').split('?');
  const parts = path.split('/').filter((p) => p !== '');
  const decode = (p: string) => {
    try {
      return decodeURIComponent(p);
    } catch {
      return p;
    }
  };
  return { path: parts.map(decode), query: new URLSearchParams(query ?? '') };
}

export function href(path: string[], query: Record<string, string | number | undefined> = {}): string {
  const used = Object.entries(query).filter(([, v]) => v !== undefined && v !== '');
  const search = new URLSearchParams(used.map(([k, v]) => [k, String(v)])).toString();
  return `#/${path.map(encodeURIComponent).join('/')}${search ? `?${search}` : ''}`;
}

class Router {
  route = $state.raw<Route>(parseRoute(location.hash));

  constructor() {
    window.addEventListener('hashchange', () => (this.route = parseRoute(location.hash)));
  }
}

export const router = new Router();

export function go(to: string, replace = false): void {
  if (replace) location.replace(to);
  else location.hash = to;
}
