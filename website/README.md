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

`.github/workflows/website.yml` puts the site on GitHub Pages after each push that changes this folder or the changelog.
It does nothing until Pages is on: **Settings > Pages > Source > GitHub Actions**.

On another host, set the root folder to `website`, the command to `npm run build` and the output to `out`. The build
reads the changelog one folder up, so that host has to check out the whole repository. Two settings, both optional:

| Variable | For |
| --- | --- |
| `NEXT_PUBLIC_BASE_PATH` | A site below a path, such as `/parapar` |
| `NEXT_PUBLIC_SITE_URL` | The full address, for link previews |

## Recordings

`public/media/` holds real recordings of Parapar 0.5.1: two Windows desktops in Wine and an Android 14 emulator.
Two things were done to them. The pointer was drawn in afterwards at the position that Windows reported, because
Wine does not show it on the controlled PC, and waiting times were cut. `app-*.webp` show version 0.6.0.
Extend is shown only as a settings page, because it has not run on real Windows yet.

`media/gifs/` has the same clips as GIFs, for a README or a post. The site does not use them.
