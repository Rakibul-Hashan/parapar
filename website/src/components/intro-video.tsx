'use client'

import { useRef, useState, type FC } from 'react'
import { asset } from '@/lib/asset'
import { PlayIcon } from './icons'

export const IntroVideo: FC = () => {
  const video = useRef<HTMLVideoElement>(null)
  const [isStarted, setIsStarted] = useState(false)

  return (
    <section aria-labelledby="intro-title" className="grid grid-cols-1 items-center gap-8 lg:grid-cols-[17rem_minmax(0,1fr)] lg:gap-12">
      <div>
        <h2 id="intro-title" className="text-4xl sm:text-5xl">
          See it work
        </h2>
        <p className="mt-4 text-lg text-muted">
          From the first PIN to your phone on the desktop. No sound needed: what happens is written on the picture.
        </p>
      </div>
      <div className="squircle-panel relative overflow-hidden bg-page">
        <video
          ref={video}
          src={asset('/media/intro.mp4')}
          poster={asset('/media/intro.webp')}
          width={1920}
          height={1080}
          controls={isStarted}
          playsInline
          preload="none"
          aria-label="Introduction to Parapar"
          className="h-auto w-full"
          onPlay={() => setIsStarted(true)}
        />
        {!isStarted && (
          <button
            type="button"
            aria-label="Play the introduction"
            onClick={() => void video.current?.play()}
            className="absolute inset-0 grid place-items-center"
          >
            <span className="grid size-22 place-items-center rounded-full bg-surface/85 backdrop-blur-md">
              <PlayIcon className="ml-1 size-9" />
            </span>
          </button>
        )}
      </div>
    </section>
  )
}
