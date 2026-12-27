import { tv } from 'tailwind-variants'

export const button = tv({
  base: 'inline-flex min-h-11 items-center justify-center gap-2.5 rounded-full font-medium whitespace-nowrap transition-[scale,background-color] duration-150 active:scale-[0.97]',
  variants: {
    intent: {
      ink: 'bg-ink text-on-ink hover:bg-ink/85',
      soft: 'bg-surface text-ink hover:bg-white',
      quiet: 'bg-white/45 text-ink hover:bg-white/80',
    },
    size: {
      sm: 'px-4.5 text-base',
      lg: 'min-h-14 px-6.5 text-lg',
    },
  },
  defaultVariants: { intent: 'ink', size: 'sm' },
})
