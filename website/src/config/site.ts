// Vercel gives the project's own domain, without the protocol. A custom domain replaces the vercel.app one by itself.
const vercelHost = process.env.VERCEL_PROJECT_PRODUCTION_URL

/** The full address of the site, without a slash at the end. Known only while the site is built. */
export const SITE_URL = (
  process.env.NEXT_PUBLIC_SITE_URL ?? (vercelHost ? `https://${vercelHost}` : 'http://localhost:3000')
).replace(/\/+$/, '')

/**
 * The only place that knows where releases live.
 * If the repository moves or a file is renamed, change it here.
 */
const REPOSITORY = 'Rakibul-Hashan/parapar'

export const REPOSITORY_URL = `https://github.com/${REPOSITORY}`
export const RELEASES_URL = `${REPOSITORY_URL}/releases`
export const LATEST_RELEASE_API = `https://api.github.com/repos/${REPOSITORY}/releases/latest`

/** GitHub redirects these to the newest release, so the links never need an update. */
const latestFile = (name: string) => `${RELEASES_URL}/latest/download/${name}`

export const DOWNLOADS = {
  windows: { file: 'Parapar-Windows.zip', url: latestFile('Parapar-Windows.zip') },
  android: { file: 'Parapar-Android.apk', url: latestFile('Parapar-Android.apk') },
  androidControl: { file: 'Parapar-Android-Control.apk', url: latestFile('Parapar-Android-Control.apk') },
} as const

export type DownloadId = keyof typeof DOWNLOADS
