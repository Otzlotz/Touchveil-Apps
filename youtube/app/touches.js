// Turns Touchveil's finger events into Chromium's touch events (Input.dispatchTouchEvent:
// each one lists every finger that is down).

class Touches {
    // `page`: where the page lies in the picture, in pixels; `picture`: its size.
    constructor(page, picture, send) {
        this.page = page
        this.picture = picture
        this.send = send
        this.fingers = new Map()
    }

    handle({ kind, id, x, y }) {
        if (kind === 'down' || kind === 'move') {
            const point = {
                id,
                x: x * this.picture.width - this.page.x,
                y: y * this.picture.height - this.page.y
            }
            // A finger that came down on the bar never reaches the page.
            if (kind === 'down' ? point.x < 0 : !this.fingers.has(id)) return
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
