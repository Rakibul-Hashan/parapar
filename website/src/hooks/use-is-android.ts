'use client'

import { useSyncExternalStore } from 'react'

const subscribe = () => () => {}
const isAndroid = () => /android/i.test(navigator.userAgent)

/** False while the page is rendered on the server, so the first paint always matches. */
export const useIsAndroid = () => useSyncExternalStore(subscribe, isAndroid, () => false)
