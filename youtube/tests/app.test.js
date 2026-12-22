// node --test tests/*.test.js
const test = require('node:test')
const assert = require('node:assert')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { parseArgs, seedConfig } = require('../app/options.js')
const { Touches } = require('../app/touches.js')
const { Bar, barWidth, ROWS } = require('../app/bar.js')

test('command line', () => {
    assert.deepStrictEqual(parseArgs([]), { width: 2560, height: 720, fps: 60, ask: true, link: null })
    assert.deepStrictEqual(parseArgs(['--size=1280x800', '--fps=30', '--no-ask', 'https://youtu.be/x']), {
        width: 1280, height: 800, fps: 30, ask: false, link: 'https://youtu.be/x'
    })
    for (const bad of [['--size=1x1'], ['--fps=0'], ['--what'], ['a', 'b']]) assert.throws(() => parseArgs(bad))
})

test('the bar takes its fingers, a tap counts on the button it began on', () => {
    assert.strictEqual(barWidth(720), 112)
    assert.strictEqual(fs.readFileSync(path.join(__dirname, '../app/bar.html'), 'utf8').match(/^<div/gm).length, ROWS)
    const log = []
    const bar = new Bar({ bar: 100, picture: 1000 }, { press: (row, down) => log.push([row, down]), tap: (row) => log.push(row) })
    assert.ok(!bar.handle({ kind: 'down', id: 1, x: 0.5, y: 0.5 }))
    assert.ok(!bar.handle({ kind: 'move', id: 1, x: 0.05, y: 0.5 })) // the page's finger
    assert.ok(bar.handle({ kind: 'down', id: 2, x: 0.05, y: 0.99 }))
    assert.ok(bar.handle({ kind: 'up', id: 2 }))
    assert.deepStrictEqual(log.splice(0), [[7, true], [7, false], 7])
    bar.handle({ kind: 'down', id: 2, x: 0.05, y: 0 })
    bar.handle({ kind: 'move', id: 2, x: 0.05, y: 0.5 })
    assert.ok(bar.handle({ kind: 'up', id: 2 }))
    bar.handle({ kind: 'down', id: 2, x: 0.05, y: 0 })
    bar.handle({ kind: 'cancel', id: 2 })
    assert.deepStrictEqual(log, [[0, true], [0, false], [0, true], [0, false]])
})

test('fingers become touch lists of the page', () => {
    const sent = []
    const touches = new Touches({ left: 200, width: 800, height: 500, whole: 1000 }, (type, points) => sent.push([type, points.map((p) => [p.id, p.x, p.y])]))
    touches.handle({ kind: 'move', id: 9, x: 0.5, y: 0.5 }) // never came down
    assert.deepStrictEqual(sent, [])
    touches.handle({ kind: 'down', id: 1, x: 0.5, y: 0.5 })
    touches.handle({ kind: 'down', id: 2, x: 0.6, y: 0.5 })
    touches.handle({ kind: 'up', id: 1 })
    touches.handle({ kind: 'cancel', id: 2 })
    assert.deepStrictEqual(sent, [
        ['touchStart', [[1, 300, 250]]],
        ['touchStart', [[1, 300, 250], [2, 400, 250]]],
        ['touchEnd', [[2, 400, 250]]],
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
