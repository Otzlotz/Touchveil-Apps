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
    features_enabled: true,
    ultrawide_feature: true,
    auto_update: false // install.sh pins the version
}

function seedConfig(file) {
    if (!fs.existsSync(file)) fs.writeFileSync(file, JSON.stringify(FIRST_SETTINGS, null, 4))
}

// A bar with the buttons on the left, the page beside it. The page keeps the full
// height, so a 16:9 video on a wide screen loses nothing.
function layout(width, height, count) {
    const barWidth = Math.round(Math.min(width * 0.1, height * 0.3))
    const gap = Math.round(height * 0.02)
    const h = (height - gap * (count + 1)) / count
    return {
        bar: { x: 0, y: 0, width: barWidth, height },
        page: { x: barWidth, y: 0, width: width - barWidth, height },
        buttons: Array.from({ length: count }, (_, i) => [
            gap / width,
            (gap + i * (h + gap)) / height,
            (barWidth - 2 * gap) / width,
            h / height
        ])
    }
}

module.exports = { parseArgs, seedConfig, layout }
