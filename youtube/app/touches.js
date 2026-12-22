// Turns Touchveil's finger events into Chromium's touch events (Input.dispatchTouchEvent:
// each one lists every finger that is down).

class Touches {
    // `picture`: its width and height in pixels.
    constructor(picture, send) {
        this.picture = picture
        this.send = send
        this.fingers = new Map()
    }

    handle({ kind, id, x, y }) {
        if (kind === 'down' || kind === 'move') {
            const point = {
                id,
                x: x * this.picture.width,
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
