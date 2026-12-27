import type { FC } from 'react'
import { REPOSITORY_URL } from '@/config/site'
import { DownloadButtons } from './download-buttons'
import { Grainy } from './grainy'
import { LineArt } from './line-art'

export const SiteFooter: FC = () => {
  return (
    <footer className="mx-auto max-w-7xl px-4 pb-10 sm:px-8">
      <div className="squircle-panel relative overflow-hidden bg-white/45 p-8 sm:p-14 lg:pr-[45%]">
        <h2 className="text-4xl sm:text-6xl">Try it on your desk</h2>
        <p className="mt-4 mb-8 text-lg text-muted sm:text-xl">Free and open source, for Windows and Android.</p>
        <DownloadButtons />
        <Grainy hue="violet" className="absolute inset-y-0 right-0 hidden w-2/5 place-items-center lg:grid">
          <LineArt art="fans" className="w-3/4" />
        </Grainy>
      </div>
      <p className="mt-8 flex flex-wrap justify-between gap-3 text-muted">
        <span>Parapar (পারাপার) means crossing over.</span>
        <a href={REPOSITORY_URL} className="text-ink underline underline-offset-4">
          Source code on GitHub
        </a>
      </p>
    </footer>
  )
}
