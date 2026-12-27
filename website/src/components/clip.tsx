'use client'

import { useEffect, useRef, useState, type FC } from 'react'
import { asset } from '@/lib/asset'
import { cn } from '@/lib/cn'
import { PauseIcon, PlayIcon } from './icons'

type ClipProps = {
  /** File name in public/media, without the ending. A poster of the same name belongs to it. */
  name: string
  description: string
  width: number
  height: number
  className?: string
}

/** A silent loop that plays only while it is on screen. */
export const Clip: FC<ClipProps> = ({ name, description, width, height, className }) => {
  const video = useRef<HTMLVideoElement>(null)
  const isStopped = useRef(false)
  const [isPlaying, setIsPlaying] = useState(false)

  useEffect(() => {
    const element = video.current
    if (!element) return
    isStopped.current = matchMedia('(prefers-reduced-motion: reduce)').matches
    const observer = new IntersectionObserver(
      ([entry]) => {
        // A browser may refuse to start a video, for example to save power. The button still works.
        if (entry?.isIntersecting && !isStopped.current) element.play().catch(() => {})
        else element.pause()
      },
      { threshold: 0.35 },
    )
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  const toggle = () => {
    const element = video.current
    if (!element) return
    isStopped.current = !element.paused
    if (element.paused) element.play().catch(() => {})
    else element.pause()
  }

  return (
    <div className={cn('relative', className)}>
      <video
        ref={video}
        src={asset(`/media/${name}.mp4`)}
        poster={asset(`/media/${name}.webp`)}
        width={width}
        height={height}
        aria-label={description}
        className="h-auto w-full"
        muted
        loop
        playsInline
        preload="none"
        onPlay={() => setIsPlaying(true)}
        onPause={() => setIsPlaying(false)}
      />
      <button
        type="button"
        onClick={toggle}
        aria-label={isPlaying ? 'Pause the recording' : 'Play the recording'}
        className="absolute right-3 bottom-3 grid size-11 place-items-center rounded-full bg-surface/85 backdrop-blur-md transition-[scale] duration-150 active:scale-95"
      >
        {isPlaying ? <PauseIcon className="size-5" /> : <PlayIcon className="ml-0.5 size-5" />}
      </button>
    </div>
  )
}
