import type { FC } from 'react'
import { AppTour } from '@/components/app-tour'
import { DeskStage } from '@/components/desk-stage'
import { DownloadButtons } from '@/components/download-buttons'
import { Features } from '@/components/features'
import { Guides } from '@/components/guides'
import { IntroVideo } from '@/components/intro-video'
import { Questions } from '@/components/questions'
import { SiteFooter } from '@/components/site-footer'
import { SiteHeader } from '@/components/site-header'
import { WhatsNew } from '@/components/whats-new'

const HomePage: FC = () => {
  return (
    <>
      <SiteHeader />
      <main id="top" className="mx-auto grid max-w-7xl grid-cols-1 gap-28 px-4 pt-12 pb-28 sm:gap-36 sm:px-8 sm:pt-16">
        <section className="grid grid-cols-1 gap-12">
          <div className="grid items-end gap-8 lg:grid-cols-[1fr_34rem]">
            <h1 className="text-5xl leading-[1.02] tracking-tight sm:text-7xl xl:text-8xl">
              One mouse for every PC on your desk
            </h1>
            <div id="download">
              <p className="mb-7 text-xl leading-snug text-muted">
                Parapar shares your mouse, keyboard and clipboard between Windows PCs, and brings your Android phone to
                the same desk.
              </p>
              <DownloadButtons />
            </div>
          </div>
          <DeskStage />
        </section>
        <IntroVideo />
        <Features />
        <AppTour />
        <Guides />
        <WhatsNew />
        <Questions />
      </main>
      <SiteFooter />
    </>
  )
}

export default HomePage
