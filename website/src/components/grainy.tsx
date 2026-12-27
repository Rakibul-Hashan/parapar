import type { ComponentPropsWithoutRef, FC } from 'react'
import { asset } from '@/lib/asset'
import { cn } from '@/lib/cn'

export type Hue = 'amber' | 'violet' | 'pink' | 'teal' | 'coral'

type GrainyProps = ComponentPropsWithoutRef<'div'> & { hue: Hue }

/** A colour field with film grain. The image is a few pixels wide and stretched, so it costs next to nothing. */
export const Grainy: FC<GrainyProps> = ({ hue, className, style, children, ...props }) => {
  return (
    <div
      className={cn('relative overflow-hidden text-on-ink ring-1 ring-white/40 ring-inset', className)}
      style={{
        backgroundImage: `url(${asset('/media/grain.png')}), url(${asset(`/media/${hue}.png`)})`,
        backgroundSize: '128px 128px, 100% 100%',
        ...style,
      }}
      {...props}
    >
      {children}
    </div>
  )
}
