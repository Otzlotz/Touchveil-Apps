// node --test tests/*.test.js
const test = require('node:test')
const assert = require('node:assert')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { parseArgs, seedConfig, layout } = require('../app/options.js')
const { Touches } = require('../app/touches.js')

test('command line', () => {
    assert.deepStrictEqual(parseArgs([]), { width: 2560, height: 720, fps: 60, ask: true, link: null })
    assert.deepStrictEqual(parseArgs(['--size=1280x800', '--fps=30', '--no-ask', 'https://youtu.be/x']), {
        width: 1280, height: 800, fps: 30, ask: false, link: 'https://youtu.be/x'
    })
    for (const bad of [['--size=1x1'], ['--fps=0'], ['--what'], ['a', 'b']]) assert.throws(() => parseArgs(bad))
})

test('the buttons lie on the picture, one below the other, clear of the right edge', () => {
    for (const [w, h] of [[2560, 720], [1280, 800], [640, 360]]) {
        const buttons = layout(w, h, 4)
        let bottom = 0
        for (const [x, y, bw, bh] of buttons) {
            assert.ok(x >= 0 && x + bw <= 0.951 && y > bottom && y + bh <= 1)
            bottom = y + bh
        }
    }
    // Beside a centered 16:9 video.
    assert.ok(layout(2560, 720, 4)[0][0] * 2560 >= 1920)
})

test('fingers become touch lists of the page', () => {
    const sent = []
    const touches = new Touches({ width: 1000, height: 500 }, (type, points) => sent.push([type, points.map((p) => [p.id, p.x, p.y])]))
    touches.handle({ kind: 'move', id: 9, x: 0.5, y: 0.5 }) // never came down
    assert.deepStrictEqual(sent, [])
    touches.handle({ kind: 'down', id: 1, x: 0.5, y: 0.5 })
    touches.handle({ kind: 'down', id: 2, x: 0.6, y: 0.5 })
    touches.handle({ kind: 'up', id: 1 })
    touches.handle({ kind: 'cancel', id: 2 })
    assert.deepStrictEqual(sent, [
        ['touchStart', [[1, 500, 250]]],
        ['touchStart', [[1, 500, 250], [2, 600, 250]]],
        ['touchEnd', [[2, 600, 250]]],
        ['touchCancel', []]
    ])
})

test('VacuumTube settings: own ones stay, the fixed ones do not', () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'touchveil-'))
    const file = path.join(dir, 'config.json')
    const read = () => JSON.parse(fs.readFileSync(file, 'utf8'))
    seedConfig(file)
    assert.strictEqual(read().touch_overlay, false)
    fs.writeFileSync(file, JSON.stringify({ touch_overlay: true, ultrawide_feature: true }))
    seedConfig(file)
    assert.strictEqual(read().touch_overlay, true)
    assert.strictEqual(read().ultrawide_feature, false)
    fs.writeFileSync(file, '{broken')
    seedConfig(file)
    assert.strictEqual(fs.readFileSync(file, 'utf8'), '{broken')
    fs.rmSync(dir, { recursive: true })
})
