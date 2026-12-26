#!/usr/bin/env node
/**
 * Portable Subsite Release-Time Master Data & QR Asset Syncer (Zero External Dependencies, Node >= 18)
 *
 * Designed to run automatically during every subsite's release / deploy / build pipeline:
 * 1. Fetches latest live SSOT from Master (https://scale-os.hongmaple.top):
 *    - JSON: /api/sponsors?surface=subsite, /api/works, /api/friends
 *    - Binary QRs: /api/assets/wechat-group-qr, /api/assets/knowledge-planet-qr, /api/assets/wechat-public-qr
 * 2. Offline / timeout fallback: reads sibling local `scale-os` directory (if available on build host)
 *    for pre-built `maple-portal-fallback.js` and `public/images/*` assets.
 * 3. Total-outage resilience: preserves existing bundled fallback files and exits 0 with warning,
 *    so master downtime NEVER blocks any subsite release.
 * 4. Single-copy overwrite: always overwrites the fixed latest filenames (zero versioned duplicates).
 *
 * Usage:
 *   node sync-master-bundle.mjs --data-dir=./docs/assets --qr-dir=./docs/assets [--master=https://scale-os.hongmaple.top] [--local-master=../scale-os] [--strict]
 */
import fs from 'node:fs'
import path from 'node:path'

const DEFAULT_MASTER = 'https://scale-os.hongmaple.top'
const DEFAULT_TIMEOUT_MS = 10000

function parseArgs(argv) {
  const opts = {
    master: DEFAULT_MASTER,
    dataDir: '',
    qrDir: '',
    localMaster: '',
    timeoutMs: DEFAULT_TIMEOUT_MS,
    strict: false,
  }
  for (const arg of argv) {
    if (arg === '--strict') opts.strict = true
    else if (arg.startsWith('--master=')) opts.master = arg.slice(9).replace(/\/+$/, '')
    else if (arg.startsWith('--data-dir=')) opts.dataDir = arg.slice(11)
    else if (arg.startsWith('--qr-dir=')) opts.qrDir = arg.slice(9)
    else if (arg.startsWith('--local-master=')) opts.localMaster = arg.slice(15)
    else if (arg.startsWith('--timeout=')) {
      const n = Number(arg.slice(10))
      if (Number.isFinite(n) && n >= 500) opts.timeoutMs = Math.floor(n)
    }
  }
  return opts
}

async function fetchWithTimeout(url, accept, timeoutMs = DEFAULT_TIMEOUT_MS) {
  const ctrl = new AbortController()
  const timer = setTimeout(() => ctrl.abort(), timeoutMs)
  try {
    const res = await fetch(url, {
      signal: ctrl.signal,
      headers: accept ? { Accept: accept } : undefined,
    })
    if (!res.ok) throw new Error(`HTTP ${res.status}`)
    return res
  } finally {
    clearTimeout(timer)
  }
}

async function fetchJson(url, timeoutMs) {
  const res = await fetchWithTimeout(url, 'application/json', timeoutMs)
  return res.json()
}

async function fetchBuffer(url, timeoutMs) {
  const res = await fetchWithTimeout(url, 'image/*,*/*;q=0.8', timeoutMs)
  const ab = await res.arrayBuffer()
  const buf = Buffer.from(ab)
  if (buf.length < 512) throw new Error(`image too small (${buf.length}B)`)
  return buf
}

function validateSponsors(v) {
  return Boolean(v && typeof v === 'object' && Array.isArray(v.sponsors))
}

function validateWorks(v) {
  return Boolean(v && typeof v === 'object' && Array.isArray(v.works) && v.works.length > 0)
}

function validateFriends(v) {
  return Boolean(v && typeof v === 'object' && Array.isArray(v.friends) && v.friends.length > 0)
}

function detectLocalMaster(explicit) {
  const candidates = [
    explicit,
    path.resolve(process.cwd(), '../scale-os'),
    path.resolve(process.cwd(), '../../scale-os'),
  ].filter(Boolean)
  for (const c of candidates) {
    if (fs.existsSync(path.join(c, 'scripts/federation/maple-portal-fallback.js'))) return c
  }
  return null
}

async function main() {
  const opts = parseArgs(process.argv.slice(2))
  if (!opts.dataDir) {
    console.error('[sync-master-bundle] Missing required --data-dir=<path>')
    process.exit(1)
  }
  const dataDir = path.resolve(process.cwd(), opts.dataDir)
  const qrDir = path.resolve(process.cwd(), opts.qrDir || opts.dataDir)
  const localMaster = detectLocalMaster(opts.localMaster)

  fs.mkdirSync(dataDir, { recursive: true })
  fs.mkdirSync(qrDir, { recursive: true })

  const summary = {
    master: opts.master,
    data: 'preserved',
    dataClient: 'preserved',
    qrs: {},
    warnings: [],
  }

  // 1. Sync JSON fallback snapshot (sponsors + works + friends; announcements are strictly subsite-local)
  try {
    const [sponsors, works, friends] = await Promise.all([
      fetchJson(`${opts.master}/api/sponsors?surface=subsite`, opts.timeoutMs),
      fetchJson(`${opts.master}/api/works?group=all`, opts.timeoutMs),
      fetchJson(`${opts.master}/api/friends?category=all`, opts.timeoutMs),
    ])
    if (!validateSponsors(sponsors) || !validateWorks(works) || !validateFriends(friends)) {
      throw new Error('schema validation failed on live master payload')
    }
    const payload = {
      generatedAt: new Date().toISOString(),
      schemaVersion: 2,
      sponsors,
      works,
      friends,
    }
    const js = `/* Auto-synced single-copy offline fallback from ${opts.master} (${payload.generatedAt}) */\n/* Data only: sponsors + works + friends (announcements are strictly subsite-local) */\nwindow.__MAPLE_PORTAL_FALLBACK__ = ${JSON.stringify(payload, null, 2)};\n`
    fs.writeFileSync(path.join(dataDir, 'maple-portal-fallback.js'), js, 'utf8')
    summary.data = `live (works=${works.works.length}, sponsors=${sponsors.sponsors.length}, friends=${friends.friends.length})`
  } catch (err) {
    summary.warnings.push(`live JSON sync failed: ${err.message}`)
    const localFallback = localMaster && path.join(localMaster, 'scripts/federation/maple-portal-fallback.js')
    if (localFallback && fs.existsSync(localFallback)) {
      fs.copyFileSync(localFallback, path.join(dataDir, 'maple-portal-fallback.js'))
      summary.data = 'local-master-copy'
    } else if (opts.strict) {
      throw err
    }
  }

  // 2. Sync latest pure data client if local master exists
  const localClient = localMaster && path.join(localMaster, 'scripts/federation/maple-data-client.js')
  if (localClient && fs.existsSync(localClient)) {
    fs.copyFileSync(localClient, path.join(dataDir, 'maple-data-client.js'))
    summary.dataClient = 'local-master-copy'
  }

  // 3. Sync all 3 QR images (single latest copy overwritten in place)
  const QR_JOBS = [
    {
      key: 'wechat-group-qr',
      destName: 'wechat-group-qr.webp',
      liveUrls: [
        `${opts.master}/api/assets/wechat-group-qr`,
        `${opts.master}/images/wechat-group-qr.webp`,
      ],
      localRel: 'public/images/wechat-group-qr.webp',
    },
    {
      key: 'knowledge-planet-qr',
      destName: 'knowledge-planet-poster.webp',
      liveUrls: [
        `${opts.master}/api/assets/knowledge-planet-qr`,
        `${opts.master}/images/knowledge-planet-poster.webp`,
      ],
      localRel: 'public/images/knowledge-planet-poster.webp',
    },
    {
      key: 'wechat-public-qr',
      destName: 'wechat-public-qr.jpg',
      liveUrls: [
        `${opts.master}/api/assets/wechat-public-qr`,
        `${opts.master}/images/wechat-qr.jpg`,
      ],
      localRel: 'public/images/wechat-qr.jpg',
    },
  ]

  for (const job of QR_JOBS) {
    const dest = path.join(qrDir, job.destName)
    let ok = false
    for (const url of job.liveUrls) {
      try {
        const buf = await fetchBuffer(url, opts.timeoutMs)
        fs.writeFileSync(dest, buf)
        summary.qrs[job.key] = `live (${buf.length}B)`
        ok = true
        break
      } catch (err) {
        summary.warnings.push(`${job.key} (${url}): ${err.message}`)
      }
    }
    if (!ok) {
      const localImg = localMaster && path.join(localMaster, job.localRel)
      if (localImg && fs.existsSync(localImg)) {
        fs.copyFileSync(localImg, dest)
        summary.qrs[job.key] = 'local-master-copy'
      } else {
        summary.qrs[job.key] = fs.existsSync(dest) ? 'preserved-existing' : 'missing'
        if (opts.strict && !fs.existsSync(dest)) {
          throw new Error(`QR asset missing and unreachable: ${job.key}`)
        }
      }
    }
  }

  console.log('[sync-master-bundle]', JSON.stringify(summary, null, 2))
}

main().catch((err) => {
  console.error('[sync-master-bundle] FAILED:', err.message)
  process.exit(1)
})
