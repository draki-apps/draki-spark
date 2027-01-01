/**
 * Prefixes a site-relative path with Astro's configured `BASE_URL`
 * so links and public assets work seamlessly both at `/` and on
 * GitHub Pages subpaths like `/spark/`.
 */
export function withBase(path: string): string {
  const base = (import.meta.env.BASE_URL || '/').replace(/\/+$/, '');
  if (!path || path === '/') {
    return `${base}/`;
  }
  const normalized = path.startsWith('/') ? path : `/${path}`;
  return `${base}${normalized}`;
}

export function withRuntimeBase(baseUrl: string, path: string): string {
  const base = (baseUrl || '/').replace(/\/+$/, '');
  if (!path || path === '/') {
    return `${base}/`;
  }
  const normalized = path.startsWith('/') ? path : `/${path}`;
  return `${base}${normalized}`;
}
