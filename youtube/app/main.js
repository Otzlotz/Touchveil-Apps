// Runs VacuumTube (YouTube's TV interface) as a Touchveil touch app: its window is drawn
// offscreen, the picture goes to the touchscreen, the fingers come back as touches.
//
// VacuumTube itself is not changed. It lies next to this folder as vacuumtube.asar and
// gets our window class in place of Electron's (see `hookElectron`).
//
//   touchveil-youtube [LINK] [--size=2560x720] [--fps=60] [--no-ask]

const Module = require('node:module')
const fs = require('node:fs')
const path = require('node:path')
const electron = require('electron')
const { Surface } = require('./touchveil.node')
const { parseArgs, seedConfig, layout } = require('./options.js')
const { Touches } = require('./touches.js')

const VACUUMTUBE = process.env.TOUCHVEIL_YOUTUBE_VACUUMTUBE || path.join(__dirname, '../vacuumtube.asar')
// Shown instead of YouTube, for tests.
const TEST_PAGE = process.env.TOUCHVEIL_YOUTUBE_TEST_PAGE

const WIDE_CSS = fs.readFileSync(path.join(__dirname, 'wide.css'), 'utf8')
const HIDDEN_FPS = 2 // enough for the preview in Touchveil's list
const BACK_KEY = 32769 // gamepad B, "back" in YouTube's TV interface

// Run in the page. Playback goes through the video element, so it also works while
// YouTube's own controls are hidden.
const pressKey = (code) => `for (const type of ['keydown', 'keyup']) {
    const e = new Event(type); e.keyCode = ${code}; document.dispatchEvent(e)
}`
const withVideo = (action) => `{ const v = document.querySelector('video'); if (v) { ${action} } }`
// Leaving the view pauses, coming back plays on, but only what leaving had paused.
const PAUSE_ON_LEAVE = withVideo('if (!v.paused) { v.pause(); window.touchveilPaused = v }')
const PLAY_ON_RETURN = withVideo('if (window.touchveilPaused === v) v.play(); window.touchveilPaused = null')
// YouTube's own way to open a page, found as VacuumTube does (resolveCommandModifiers.js).
const open = (command) => `Object.values(window._yttv || {}).find((v) => v?.instance?.resolveCommand)
    ?.instance.resolveCommand(${JSON.stringify(command)})`
const openTab = (browseId) => open({ browseEndpoint: { browseId } })
// On the right, then on the left, each from top to bottom; `video`: only there while a
// video is open. The left ones replace YouTube's menu, which is missing then.
const BUTTONS = [
    { label: '+ 10 s', video: true, script: withVideo('v.currentTime = Math.min(v.duration || 0, v.currentTime + 10)') },
    { label: '- 10 s', video: true, script: withVideo('v.currentTime = Math.max(0, v.currentTime - 10)') },
    { label: 'Play / Pause', video: true, script: withVideo('if (v.paused) v.play(); else v.pause()') },
    { label: 'Back', script: pressKey(BACK_KEY) },
    { label: 'Home', video: true, script: openTab('FEtopics') },
    { label: 'Search', video: true, script: open({ searchEndpoint: { query: '' } }) },
    { label: 'Subscriptions', video: true, script: openTab('FEsubscriptions') },
    { label: 'Library', video: true, script: openTab('FElibrary') }
]

let options
try {
    options = parseArgs(process.argv.slice(1))
} catch (err) {
    console.error(`touchveil-youtube: ${err.message}`)
    process.exit(2)
}
const place = layout(options.width, options.height)

const dataDir = path.join(electron.app.getPath('appData'), 'touchveil-youtube')
fs.mkdirSync(dataDir, { recursive: true })
seedConfig(path.join(dataDir, 'config.json'))

hookElectron()
electron.app.whenReady().then(lowerCaseHeaders) // before VacuumTube's own whenReady
// VacuumTube reads these. The data folder of its own keeps it apart from a VacuumTube
// that is installed as a normal program.
process.argv = [process.argv[0], `--portable=${dataDir}`, ...(options.link ? ['--deeplink', options.link] : [])]
require(path.join(VACUUMTUBE, 'src/index.js'))

// VacuumTube asks for `electron.BrowserWindow`; it gets `TouchWindow`.
function hookElectron() {
    const patched = new Proxy(electron, {
        get: (target, name) => (name === 'BrowserWindow' ? TouchWindow : target[name])
    })
    const load = Module._load
    Module._load = function (request, ...rest) {
        return request === 'electron' ? patched : load.call(this, request, ...rest)
    }
}

// VacuumTube edits YouTube's `content-security-policy` header, looked up in lower case.
// Behind some proxies it arrives as `Content-Security-Policy`; without the edit
// VacuumTube's preload script fails (no ad blocker, no wide layout).
function lowerCaseHeaders() {
    const { webRequest } = electron.session.defaultSession
    const onHeadersReceived = webRequest.onHeadersReceived.bind(webRequest)
    webRequest.onHeadersReceived = (listener) => onHeadersReceived((details, callback) => {
        const headers = {}
        for (const [name, values] of Object.entries(details.responseHeaders || {})) {
            const key = name.toLowerCase()
            headers[key] = [...(headers[key] || []), ...values]
        }
        listener({ ...details, responseHeaders: headers }, callback)
    })
}

class TouchWindow extends electron.BrowserWindow {
    constructor(opts) {
        super({
            ...opts,
            width: options.width,
            height: options.height,
            show: false,
            fullscreen: false,
            frame: false,
            webPreferences: { ...opts.webPreferences, offscreen: true, backgroundThrottling: false }
        })
        connect(this)
    }

    // The window lives on the touchscreen only, never on the desktop.
    show() {}
    setFullScreen() {}
    setAlwaysOnTop() {}
    setAspectRatio() {}

    loadURL(url, opts) {
        return super.loadURL(TEST_PAGE && url.startsWith('https://www.youtube.com/') ? TEST_PAGE : url, opts)
    }
}

function connect(win) {
    let surface
    try {
        surface = new Surface('YouTube', options.width, options.height, options.ask)
    } catch (err) {
        console.error(`touchveil-youtube: ${err.message}`)
        electron.app.exit(1)
        return
    }
    const contents = win.webContents
    let videoButtons = null
    const showButtons = (videoOpen) => {
        if (videoOpen === videoButtons) return
        BUTTONS.forEach(({ label, video }, i) => {
            if (!place[i]) return
            if (!video || videoOpen) surface.setButton(i + 1, label, ...place[i])
            else if (videoButtons) surface.removeButton(i + 1)
        })
        videoButtons = videoOpen
    }
    showButtons(false)
    contents.on('dom-ready', () => contents.insertCSS(WIDE_CSS).catch(() => {}))
    // YouTube's TV interface is one page; an open video is .../tv#/watch?v=...
    const navigated = () => showButtons(new URL(contents.getURL()).hash.startsWith('#/watch'))
    contents.on('did-navigate', navigated)
    contents.on('did-navigate-in-page', navigated)

    contents.setFrameRate(HIDDEN_FPS)
    let frames = 0
    contents.on('paint', (event, dirty, image) => {
        const { width, height } = image.getSize()
        surface.drawBgra(image.toBitmap(), width, height, 0, 0, dirty)
        surface.submit()
        frames++
    })
    if (process.env.TOUCHVEIL_YOUTUBE_STATS) {
        setInterval(() => { console.log(`frames ${frames}`); frames = 0 }, 1000)
    }

    const touches = new Touches(options, (type, touchPoints) => {
        const dbg = contents.debugger
        if (!dbg.isAttached()) dbg.attach('1.3') // VacuumTube attaches it too
        dbg.sendCommand('Input.dispatchTouchEvent', { type, touchPoints }).catch((err) => {
            console.error(`touchveil-youtube: touch: ${err.message}`)
        })
    })
    const run = (script) => contents.executeJavaScript(script, true).catch(() => {})
    const timer = setInterval(() => {
        for (const ev of surface.pollEvents()) {
            if (ev.kind === 'shown') {
                contents.setFrameRate(options.fps)
                contents.invalidate()
                run(PLAY_ON_RETURN)
            } else if (ev.kind === 'hidden') {
                contents.setFrameRate(HIDDEN_FPS)
                run(PAUSE_ON_LEAVE)
            } else if (ev.kind === 'button-up') {
                run(BUTTONS[ev.id - 1].script)
            } else {
                touches.handle(ev)
            }
        }
    }, 8)
    win.on('closed', () => clearInterval(timer))
}
