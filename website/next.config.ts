import type { NextConfig } from 'next'

// GitHub Pages serves a project site below /<repository>. The workflow passes that path in.
const basePath = process.env.NEXT_PUBLIC_BASE_PATH ?? ''

const nextConfig: NextConfig = {
  output: 'export',
  basePath,
  trailingSlash: true,
  images: { unoptimized: true },
  // This folder is a project of its own inside the Parapar repository.
  turbopack: { root: import.meta.dirname },
}

export default nextConfig
