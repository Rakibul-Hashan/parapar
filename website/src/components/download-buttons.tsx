'use client'

import type { FC } from 'react'
import { DOWNLOADS, REPOSITORY_URL } from '@/config/site'
import { useIsAndroid } from '@/hooks/use-is-android'
import { useLatestRelease, type LatestRelease } from '@/hooks/use-latest-release'
import { cn } from '@/lib/cn'
import { button } from './button.styles'
import { PhoneIcon, WindowsIcon } from './icons'

const megabytes = (bytes: number) => `${(bytes / 1_000_000).toFixed(1)} MB`

const describe = (release: LatestRelease) => {
  switch (release.status) {
    case 'none':
      return null
    case 'unknown':
      return 'Always the newest version, for Windows PCs and phones with Android 10 or newer.'
    case 'published': {
      const { windows, android } = release.sizes
      const sizes = windows && android ? ` Windows ${megabytes(windows)}, Android ${megabytes(android)}.` : ''
      return `Version ${release.version}, the newest.${sizes}`
    }
  }
}

type DownloadButtonsProps = { className?: string }

export const DownloadButtons: FC<DownloadButtonsProps> = ({ className }) => {
  const release = useLatestRelease()
  const isAndroid = useIsAndroid()

  if (release.status === 'none') {
    return (
      <div className={className}>
        <a className={button({ size: 'lg' })} href={REPOSITORY_URL}>
          Follow Parapar on GitHub
        </a>
        <p className="mt-4 text-muted">The first download is not published yet. It will appear here by itself.</p>
      </div>
    )
  }

  const hasControlApp = release.status === 'unknown' || release.sizes.androidControl !== undefined

  return (
    <div className={className}>
      <div className="flex flex-wrap gap-3">
        <a
          className={button({ size: 'lg', intent: isAndroid ? 'soft' : 'ink' })}
          href={DOWNLOADS.windows.url}
        >
          <WindowsIcon className="size-5" />
          Download for Windows
        </a>
        <a
          className={cn(button({ size: 'lg', intent: isAndroid ? 'ink' : 'soft' }), isAndroid && 'order-first')}
          href={DOWNLOADS.android.url}
        >
          <PhoneIcon className="size-5" />
          Download for Android
        </a>
      </div>
      <p className="mt-4 text-muted tabular-nums">{describe(release)}</p>
      {hasControlApp && (
        <p className="mt-1 text-muted">
          To also click and type on the phone from your PC, there is an{' '}
          <a className="text-ink underline underline-offset-4" href={DOWNLOADS.androidControl.url}>
            Android app with control
          </a>
          . Your phone may refuse to install it.
        </p>
      )}
    </div>
  )
}
