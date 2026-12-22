// The bar on the left: which finger is on which of its buttons. bar.html draws it.

const ROWS = 8

// Its width in pixels. In steps of 16: with 104 beside 2456 pixels of page, Chromium drew
// a video at 45 instead of 60 frames a second without a GPU.
const barWidth = (height) => Math.round(Math.min(height * 0.155, 128) / 16) * 16

class Bar {
    // `size`: width of the bar and of the whole picture. `press(row, down)` is for the
    // look, `tap(row)` for a finger that went up on the button it came down on.
    constructor({ bar, picture }, { press, tap }) {
        this.edge = bar / picture
        this.press = press
        this.tap = tap
        this.fingers = new Map()
    }

    // Whether the event was the bar's. A finger stays with the bar until it goes up.
    handle({ kind, id, x, y }) {
        const row = Math.min(ROWS - 1, Math.max(0, Math.floor(y * ROWS)))
        if (kind === 'down') {
            if (x >= this.edge) return false
            this.fingers.set(id, row)
            this.press(row, true)
            return true
        }
        if (!this.fingers.has(id)) return false
        const pressed = this.fingers.get(id)
        if (kind === 'move') {
            if (pressed !== null && (x >= this.edge || row !== pressed)) {
                this.fingers.set(id, null)
                this.press(pressed, false)
            }
        } else if (kind === 'up' || kind === 'cancel') {
            this.fingers.delete(id)
            if (pressed !== null) {
                this.press(pressed, false)
                if (kind === 'up') this.tap(pressed)
            }
        }
        return true
    }
}

module.exports = { Bar, barWidth, ROWS }
