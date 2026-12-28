# Parapar website

The download page of Parapar: Next.js, Tailwind CSS and TypeScript, exported as plain files. It needs no server.

```sh
cd website
npm ci
npm run dev        # http://localhost:3000
npm run build      # writes the finished site to website/out
npm run typecheck
```

## What updates by itself

- **Downloads.** The buttons point to `releases/latest/download/<file>`, which GitHub redirects to the newest release.
  Version and size come from GitHub's API when someone opens the page. Until the first release exists, the page says so.
- **What's new.** Read from `../CHANGELOG.md` when the site is built.

If the repository moves or a release file gets another name, change `src/config/site.ts`. Nothing else knows the address.

## Publishing

Vercel builds and publishes the site after every push to `main`. `vercel.json` in this folder holds the build settings.
In a new Vercel project, set **Root Directory** to `website`, leave everything else as it is and deploy.

On another host, set the root folder to `website`, the command to `npm run build` and the output to `out`. The build
reads the changelog one folder up, so that host has to check out the whole repository. Two settings, both optional:

| Variable | For |
| --- | --- |
| `NEXT_PUBLIC_BASE_PATH` | A site below a path, such as `/parapar` |
| `NEXT_PUBLIC_SITE_URL` | The full address, for link previews, the canonical link and the sitemap. Vercel's production domain is used without it |

### Own domain

Add the domain in Vercel under **Settings > Domains**, then redirect the `vercel.app` domain to it there. Deploy once
more afterwards: the address is written into the page when it is built. No code has to change.

## Recordings

`public/media/` holds real recordings of Parapar 0.5.1: two Windows desktops in Wine and an Android 14 emulator.
Two things were done to them. The pointer was drawn in afterwards at the position that Windows reported, because
Wine does not show it on the controlled PC, and waiting times were cut. `app-*.webp` show version 0.6.0.
Extend is shown only as a settings page, because it has not run on real Windows yet.

`media/gifs/` has the same clips as GIFs, for a README or a post. The site does not use them.
