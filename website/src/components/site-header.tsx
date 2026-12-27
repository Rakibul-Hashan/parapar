import type { FC } from 'react'
import { asset } from '@/lib/asset'
import { button } from './button.styles'

const LINKS = [
  { href: '#features', label: 'Features' },
  { href: '#tour', label: 'Tour' },
  { href: '#set-up', label: 'Set up' },
  { href: '#new', label: 'What’s new' },
] as const

export const SiteHeader: FC = () => {
  return (
    <header className="sticky top-0 z-20 px-4 pt-4 sm:px-8">
      <div className="mx-auto flex max-w-7xl items-center justify-between gap-4 rounded-full bg-white/60 py-1.5 pr-1.5 pl-3 backdrop-blur-xl">
        <a href="#top" className="flex min-h-11 items-center gap-3 text-xl font-semibold">
          <img src={asset('/media/icon.png')} alt="" width={36} height={36} />
          Parapar
        </a>
        <nav aria-label="Page" className="hidden gap-1.5 md:flex">
          {LINKS.map(({ href, label }) => (
            <a key={href} href={href} className={button({ intent: 'quiet' })}>
              {label}
            </a>
          ))}
        </nav>
        <a href="#download" className={button()}>
          Download
        </a>
      </div>
    </header>
  )
}
