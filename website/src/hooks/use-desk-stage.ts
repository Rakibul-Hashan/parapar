'use client'

import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react'

export type Side = 'left' | 'right' | 'top' | 'bottom'
export type Computer = 'desk' | 'laptop'

const CROSSING_INTERVAL_MS = 2600

const KEY_SIDES: Partial<Record<string, Side>> = {
  ArrowLeft: 'left',
  ArrowRight: 'right',
  ArrowUp: 'top',
  ArrowDown: 'bottom',
}

/** The side of the other screen that a drop at this distance is closest to. */
const nearestSide = (x: number, y: number, width: number, height: number): Side => {
  const across = x / width
  const down = y / height
  if (Math.abs(across) >= Math.abs(down)) return across < 0 ? 'left' : 'right'
  return down < 0 ? 'top' : 'bottom'
}

const middle = (area: DOMRect) => ({ x: area.left + area.width / 2, y: area.top + area.height / 2 })

export const useDeskStage = () => {
  const [side, setSide] = useState<Side>('right')
  const [active, setActive] = useState<Computer>('desk')
  const [isDragging, setIsDragging] = useState(false)
  const [isShownByItself, setIsShownByItself] = useState(true)
  const start = useRef({ x: 0, y: 0 })

  // Until someone takes over, a drawn pointer crosses back and forth.
  useEffect(() => {
    if (!isShownByItself || matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const timer = setInterval(
      () => setActive((current) => (current === 'desk' ? 'laptop' : 'desk')),
      CROSSING_INTERVAL_MS,
    )
    return () => clearInterval(timer)
  }, [isShownByItself])

  const enter = (computer: Computer) => {
    if (!isDragging) setActive(computer)
  }

  // The position goes straight to the element, so React does not render on every move.
  const moveTo = (element: HTMLElement, x: number, y: number) => {
    element.style.setProperty('--dx', `${x}px`)
    element.style.setProperty('--dy', `${y}px`)
  }

  const drop = (event: PointerEvent<HTMLButtonElement>) => {
    if (!isDragging) return
    const laptop = event.currentTarget
    const area = laptop.getBoundingClientRect()
    const desk = laptop.previousElementSibling?.getBoundingClientRect()
    if (desk) {
      const [from, to] = [middle(desk), middle(area)]
      setSide(nearestSide(to.x - from.x, to.y - from.y, area.width, area.height))
    }
    moveTo(laptop, 0, 0)
    setIsDragging(false)
  }

  return {
    side,
    active,
    isDragging,
    isShownByItself,
    enter,
    stageProps: {
      onPointerEnter: (event: PointerEvent) => {
        if (event.pointerType === 'mouse') setIsShownByItself(false)
      },
      onPointerLeave: () => setIsShownByItself(true),
    },
    laptopProps: {
      onPointerDown: (event: PointerEvent<HTMLButtonElement>) => {
        event.currentTarget.setPointerCapture(event.pointerId)
        start.current = { x: event.clientX, y: event.clientY }
        setActive('laptop')
        setIsDragging(true)
      },
      onPointerMove: (event: PointerEvent<HTMLButtonElement>) => {
        if (isDragging) moveTo(event.currentTarget, event.clientX - start.current.x, event.clientY - start.current.y)
      },
      onPointerUp: drop,
      onPointerCancel: drop,
      onKeyDown: (event: KeyboardEvent<HTMLButtonElement>) => {
        const next = KEY_SIDES[event.key]
        if (!next) return
        event.preventDefault()
        setSide(next)
      },
    },
  }
}
