import type { MetadataRoute } from 'next'
import { SITE_URL } from '@/config/site'

// A static export writes this file once, at build time.
export const dynamic = 'force-static'

const sitemap = (): MetadataRoute.Sitemap => [{ url: `${SITE_URL}/` }]

export default sitemap
