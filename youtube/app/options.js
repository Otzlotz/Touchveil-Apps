// Command line, VacuumTube's settings and the layout: everything without Electron.

const fs = require('node:fs')

const USAGE = 'usage: touchveil-youtube [LINK] [--size=2560x720] [--fps=60] [--no-ask]'

function parseArgs(args) {
    const options = { width: 2560, height: 720, fps: 60, ask: true, link: null }
    for (const arg of args) {
        const size = /^--size=(\d+)x(\d+)$/.exec(arg)
        const fps = /^--fps=(\d+)$/.exec(arg)
        if (size) {
            options.width = Number(size[1])
            options.height = Number(size[2])
        } else if (fps) {
            options.fps = Number(fps[1])
        } else if (arg === '--no-ask') {
            options.ask = false
        } else if (arg.startsWith('--ozone-platform') || arg === '--no-sandbox' || arg === '--disable-gpu') {
            // Chromium takes these itself.
        } else if (arg.startsWith('-') || options.link) {
            throw new Error(`${arg}?\n${USAGE}`)
        } else {
            options.link = arg
        }
    }
    const inRange = (v, min, max) => v >= min && v <= max
    if (!inRange(options.width, 640, 8192) || !inRange(options.height, 360, 8192)) {
        throw new Error('--size: 640x360 to 8192x8192')
    }
    if (!inRange(options.fps, 1, 240)) throw new Error('--fps: 1 to 240')
    return options
}

// VacuumTube's settings on the first start; later its own settings page decides.
const FIRST_SETTINGS = {
    touch_overlay: false, // its on-screen arrows would cover most of a wide, low screen
}
// On every start.
const FIXED_SETTINGS = {
    ultrawide_feature: false, // stretches every page, also those that cannot fill it; see wide.css
    auto_update: false // install.sh pins the version
}

function seedConfig(file) {
    let settings = FIRST_SETTINGS
    try {
        settings = JSON.parse(fs.readFileSync(file, 'utf8'))
    } catch (err) {
        // A broken file is VacuumTube's to back up and replace.
        if (err.code !== 'ENOENT') return
    }
    fs.writeFileSync(file, JSON.stringify({ ...settings, ...FIXED_SETTINGS }, null, 4))
}

// Where the buttons lie over the picture (x, y, width, height from 0 to 1): a column on
// the right, beside a centered 16:9 video on a wide screen. It keeps clear of the edge,
// where Touchveil's panel gesture starts.
function layout(width, height, count) {
    const gap = height * 0.02
    const w = Math.min(width * 0.1, height * 0.25)
    const h = Math.min((height - gap * (count + 1)) / count, w)
    const x = width * 0.95 - w
    return Array.from({ length: count }, (_, i) => [
        x / width,
        (height - (count - i) * (h + gap)) / height,
        w / width,
        h / height
    ])
}

module.exports = { parseArgs, seedConfig, layout }
