// node --test tests/*.test.js
const test = require('node:test')
const assert = require('node:assert')
const { parseArgs, layout } = require('../app/options.js')
const { Touches } = require('../app/touches.js')

test('command line', () => {
    assert.deepStrictEqual(parseArgs([]), { width: 2560, height: 720, fps: 60, ask: true, link: null })
    assert.deepStrictEqual(parseArgs(['--size=1280x800', '--fps=30', '--no-ask', 'https://youtu.be/x']), {
        width: 1280, height: 800, fps: 30, ask: false, link: 'https://youtu.be/x'
    })
    for (const bad of [['--size=1x1'], ['--fps=0'], ['--what'], ['a', 'b']]) assert.throws(() => parseArgs(bad))
})

test('bar and page fill the picture, the buttons lie on the bar', () => {
    for (const [w, h] of [[2560, 720], [1280, 800], [640, 360]]) {
        const { bar, page, buttons } = layout(w, h, 4)
        assert.strictEqual(bar.width + page.width, w)
        assert.strictEqual(page.x, bar.width)
        for (const [x, y, bw, bh] of buttons) {
            assert.ok(x >= 0 && (x + bw) * w <= bar.width && y >= 0 && y + bh <= 1)
        }
    }
})

test('fingers become touch lists of the page', () => {
    const sent = []
    const page = { x: 200, y: 0 }
    const touches = new Touches(page, { width: 1000, height: 500 }, (type, points) => sent.push([type, points.map((p) => p.id)]))
    touches.handle({ kind: 'down', id: 9, x: 0.1, y: 0.5 }) // on the bar
    touches.handle({ kind: 'move', id: 9, x: 0.5, y: 0.5 })
    touches.handle({ kind: 'up', id: 9 })
    assert.deepStrictEqual(sent, [])
    touches.handle({ kind: 'down', id: 1, x: 0.5, y: 0.5 })
    touches.handle({ kind: 'down', id: 2, x: 0.6, y: 0.5 })
    touches.handle({ kind: 'up', id: 1 })
    touches.handle({ kind: 'cancel', id: 2 })
    assert.deepStrictEqual(sent, [['touchStart', [1]], ['touchStart', [1, 2]], ['touchEnd', [2]], ['touchCancel', []]])
})
