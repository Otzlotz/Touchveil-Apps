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

test('the buttons lie in columns clear of the edges, the left one only beside the video', () => {
    for (const [w, h, columns] of [[2560, 720, 2], [1280, 800, 1], [1920, 1080, 1], [640, 360, 1]]) {
        const buttons = layout(w, h)
        assert.strictEqual(buttons.length, columns * 4)
        buttons.forEach(([x, y, bw, bh], i) => {
            const above = i % 4 ? buttons[i - 1][1] + buttons[i - 1][3] : 0
            assert.ok(x >= 0.049 && x + bw <= 0.951 && y > above && y + bh <= 1)
        })
    }
    const wide = layout(2560, 720)
    assert.ok(wide[0][0] * 2560 >= 1920 && (wide[4][0] + wide[4][2]) * 2560 <= 640)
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
