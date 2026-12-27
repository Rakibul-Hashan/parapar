'use client'

import { useEffect, useState } from 'react'
import { DOWNLOADS, LATEST_RELEASE_API, type DownloadId } from '@/config/site'

export type LatestRelease =
  /** Not asked yet, or GitHub did not answer. The download links work anyway. */
  | { status: 'unknown' }
  /** Nothing is published yet, so the links would lead nowhere. */
  | { status: 'none' }
  | { status: 'published'; version: string; sizes: Partial<Record<DownloadId, number>> }

type ApiRelease = { tag_name: string; assets: { name: string; size: number }[] }

const isApiRelease = (value: unknown): value is ApiRelease =>
  typeof value === 'object' &&
  value !== null &&
  'tag_name' in value &&
  typeof value.tag_name === 'string' &&
  'assets' in value &&
  Array.isArray(value.assets)

const toRelease = ({ tag_name, assets }: ApiRelease): LatestRelease => {
  const sizeOf = (id: DownloadId) => assets.find(({ name }) => name === DOWNLOADS[id].file)?.size
  return {
    status: 'published',
    version: tag_name.replace(/^v/, ''),
    sizes: { windows: sizeOf('windows'), android: sizeOf('android'), androidControl: sizeOf('androidControl') },
  }
}

const fetchLatestRelease = async (signal: AbortSignal): Promise<LatestRelease> => {
  const response = await fetch(LATEST_RELEASE_API, { signal, headers: { Accept: 'application/vnd.github+json' } })
  if (response.status === 404) return { status: 'none' }
  if (!response.ok) return { status: 'unknown' }
  const body: unknown = await response.json()
  return isApiRelease(body) ? toRelease(body) : { status: 'unknown' }
}

// Every component on the page shares one request. GitHub allows 60 an hour per address.
let pending: Promise<LatestRelease> | undefined

const loadLatestRelease = () => {
  pending ??= fetchLatestRelease(AbortSignal.timeout(8000)).catch(() => ({ status: 'unknown' }))
  return pending
}

export const useLatestRelease = (): LatestRelease => {
  const [release, setRelease] = useState<LatestRelease>({ status: 'unknown' })

  useEffect(() => {
    let isMounted = true
    void loadLatestRelease().then((latest) => {
      if (isMounted) setRelease(latest)
    })
    return () => {
      isMounted = false
    }
  }, [])

  return release
}
