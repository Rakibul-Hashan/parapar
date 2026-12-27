import type { FC, ReactNode } from 'react'
import { PlusIcon } from './icons'

type DisclosureProps = { title: ReactNode; isOpen?: boolean; children: ReactNode }

export const Disclosure: FC<DisclosureProps> = ({ title, isOpen = false, children }) => {
  return (
    <details open={isOpen} className="group squircle-card bg-surface">
      <summary className="flex min-h-16 items-center justify-between gap-4 px-6 py-4 text-xl font-medium">
        {title}
        <PlusIcon className="size-6 shrink-0 transition-[rotate] duration-200 group-open:rotate-45" />
      </summary>
      <div className="max-w-3xl px-6 pb-6 text-lg leading-snug text-muted">{children}</div>
    </details>
  )
}
