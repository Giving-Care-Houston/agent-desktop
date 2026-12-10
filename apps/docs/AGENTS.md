# Geistdocs agent instructions

`@vercel/geistdocs` owns the docs runtime, page renderer, MDX components, search, Ask AI, Markdown routes,
and proxy helpers. This app owns local content, configuration, and thin adapters around public package
exports. Do not deep import from `@vercel/geistdocs/dist`, copy package internals into the app, or edit
`node_modules/@vercel/geistdocs`; change a local adapter or upgrade the package instead.

When package behavior is unclear, read the installed docs under `node_modules/@vercel/geistdocs/docs/`,
starting with `agents.md` and `sitemap.md`. Those pages cover Ask AI, retrieval, migration, and package
updates; this file only covers this app.

## Edit targets

| Task | Edit |
| --- | --- |
| Site title, navigation, logo, links, AI config, retrieval | `geistdocs.tsx` |
| Documentation pages | `content/docs/**/*.mdx` |
| Sidebar order and groups | `content/docs/meta.json` |
| MDX components | `components/geistdocs/mdx-components.tsx` |
| Provider, analytics, layout shell | `components/geistdocs/provider.tsx`, `components/geistdocs/docs-layout.tsx` |
| Source adapter and MDX collections | `lib/geistdocs/source.ts`, `source.config.ts` |
| Docs page renderer | `app/[lang]/desktop/[[...slug]]/page.tsx` |
| AI-readable routes | `app/[lang]/desktop/llms.txt/route.ts`, `app/[lang]/desktop/llms.mdx/[[...slug]]/route.ts`, `app/[lang]/desktop/sitemap.md/route.ts` |
| Chat and search APIs | `app/desktop/api/chat/route.ts`, `app/desktop/api/search/route.ts`, `app/desktop/api/search/export/route.ts` |
| Request handling and redirects | `proxy.ts`, `next.config.mjs` |
| Styles | `app/global.css`, `app/styles/geistdocs.css` |

Keep route files as thin adapters around `createDocsPage`, `createChatRoute`, `createLlmsRoute`, and
`createProxy`. Keep `createGeistdocs` in `next.config.mjs` and keep `cacheComponents: true` and
`partialPrefetching: true`; do not export `dynamic`, `revalidate`, or `fetchCache` from a route. Use
`/api(?:/|$)` in the proxy matcher so `/api-reference` is not excluded. `scripts/check_agent_docs.py`
enforces those invariants and the edit-target paths above.

## Content rules

Every page needs `title` and `description` frontmatter and an entry in its folder's `content/docs/meta.json`;
the checker enforces both. Keep slugs stable unless the change includes redirects. Use `CopyPrompt` only when
a reader should copy a prompt into an agent.

## Verification

Run `pnpm typecheck` and `pnpm build` after changing routes, configuration, source setup, MDX components, or
package versions. For layout, navigation, or MDX rendering, run `pnpm dev` and open the changed pages. Check
`/desktop/llms.txt` and a page-level `.md` URL when Markdown negotiation changes. Keep all secrets in
environment variables, never in `geistdocs.tsx` or a `NEXT_PUBLIC_` name.

<!-- BEGIN:nextjs-agent-rules -->

# This is NOT the Next.js you know

This version has breaking changes — APIs, conventions, and file structure may all differ from your training data. Read the relevant guide in `node_modules/next/dist/docs/` (resolved from this file's directory; in monorepos the `next` package may not be visible from the repo root) before writing any code. Heed deprecation notices.

This block is written and re-added by `next dev` — verify at `node_modules/next/dist/server/lib/generate-agent-files.js`. Removing it from a diff only re-creates the uncommitted change; committing it with your work keeps the tree clean.

<!-- END:nextjs-agent-rules -->
