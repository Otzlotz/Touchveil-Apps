// Turns Touchveil's finger events into Chromium's touch events (Input.dispatchTouchEvent:
// each one lists every finger that is down).

class Touches {
    // `picture`: the page's `left` edge, `width` and `height` in pixels, in a picture
    // `whole` pixels wide.
    constructor(picture, send) {
        this.picture = picture
        this.send = send
        this.fingers = new Map()
    }

    handle({ kind, id, x, y }) {
        if (kind === 'down' || kind === 'move') {
            const point = {
                id,
                x: Math.min(this.picture.width - 1, Math.max(0, x * this.picture.whole - this.picture.left)),
                y: y * this.picture.height
            }
            if (kind === 'move' && !this.fingers.has(id)) return
            this.fingers.set(id, point)
            this.send(kind === 'down' ? 'touchStart' : 'touchMove', [...this.fingers.values()])
        } else if (kind === 'up' && this.fingers.delete(id)) {
            this.send('touchEnd', [...this.fingers.values()])
        } else if (kind === 'cancel' && this.fingers.has(id)) {
            // Chromium only cancels all of them at once.
            this.fingers.clear()
            this.send('touchCancel', [])
        }
    }
}

module.exports = { Touches }
