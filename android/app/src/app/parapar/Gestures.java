package app.parapar;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.GestureDescription;
import android.graphics.Path;
import android.graphics.Point;
import java.util.ArrayDeque;

/**
 * Turns the movements of a mouse into touches.
 *
 * Android accepts one gesture at a time, and a new one cancels the last. A touch
 * is therefore a chain of short strokes: each continues the one before, with
 * everything that arrived in the meantime. Main thread only.
 */
final class Gestures extends AccessibilityService.GestureResultCallback {
    private static final int MOVE = 0;
    private static final int DOWN = 1;
    private static final int UP = 2;
    private static final int SCROLL = 3;

    /** Milliseconds. Short, because movement waits for the previous stroke. */
    private static final long STROKE = 16;
    private static final long SWIPE = 120;
    /** Windows counts one step of the wheel as 120. */
    private static final float WHEEL_STEP = 120;
    /** Part of the screen's height that one step scrolls. */
    private static final float SCROLL_SHARE = 0.12f;
    private static final float MAX_SCROLL_SHARE = 0.6f;

    private static final class Event {
        final int type;
        float x;
        float y;
        float dx;
        float dy;

        Event(int type, float x, float y) {
            this.type = type;
            this.x = x;
            this.y = y;
        }
    }

    private final AccessibilityService service;
    private final ArrayDeque<Event> events = new ArrayDeque<>();
    private float pointerX;
    private float pointerY;
    private boolean isPressed;

    /** The touch that is going on, as far as Android knows it. */
    private GestureDescription.StrokeDescription stroke;
    private float strokeX;
    private float strokeY;
    private boolean isBusy;

    Gestures(AccessibilityService service) {
        this.service = service;
    }

    void move(int x, int y) {
        pointerX = x;
        pointerY = y;
        if (isPressed) {
            events.add(new Event(MOVE, x, y));
            next();
        }
    }

    void press(boolean isDown) {
        if (isDown == isPressed) {
            return;
        }
        isPressed = isDown;
        events.add(new Event(isDown ? DOWN : UP, pointerX, pointerY));
        next();
    }

    void scroll(int dx, int dy) {
        if (isPressed) {
            return;
        }
        Event last = events.peekLast();
        if (last == null || last.type != SCROLL) {
            last = new Event(SCROLL, pointerX, pointerY);
            events.add(last);
        }
        last.dx += dx;
        last.dy += dy;
        next();
    }

    @Override
    public void onCompleted(GestureDescription gesture) {
        isBusy = false;
        next();
    }

    @Override
    public void onCancelled(GestureDescription gesture) {
        // A finger on the screen goes first. What is left of this touch is dropped.
        isBusy = false;
        stroke = null;
        next();
    }

    private void next() {
        while (!isBusy && !events.isEmpty()) {
            if (stroke != null) {
                extend();
                continue;
            }
            Event event = events.poll();
            if (event.type == DOWN) {
                Path path = new Path();
                path.moveTo(event.x, event.y);
                run(new GestureDescription.StrokeDescription(path, 0, STROKE, true), event.x, event.y);
            } else if (event.type == SCROLL) {
                swipe(event);
            }
        }
    }

    /** Continues the touch with all movements up to now, or ends it. */
    private void extend() {
        Path path = new Path();
        path.moveTo(strokeX, strokeY);
        float x = strokeX;
        float y = strokeY;
        boolean isLast = false;
        while (!isLast && !events.isEmpty()) {
            Event event = events.poll();
            isLast = event.type == UP;
            if (event.x != x || event.y != y) {
                x = event.x;
                y = event.y;
                path.lineTo(x, y);
            }
        }
        run(stroke.continueStroke(path, 0, STROKE, !isLast), x, y);
    }

    private void swipe(Event event) {
        Point size = Display.size(service);
        float step = size.y * SCROLL_SHARE / WHEEL_STEP;
        float limit = size.y * MAX_SCROLL_SHARE;
        float toX = clamp(event.x - clamp(event.dx * step, -limit, limit), 1, size.x - 2);
        float toY = clamp(event.y + clamp(event.dy * step, -limit, limit), 1, size.y - 2);
        Path path = new Path();
        path.moveTo(event.x, event.y);
        path.lineTo(toX, toY);
        run(new GestureDescription.StrokeDescription(path, 0, SWIPE), toX, toY);
    }

    private static float clamp(float value, float least, float most) {
        return Math.max(least, Math.min(most, value));
    }

    private void run(GestureDescription.StrokeDescription next, float x, float y) {
        GestureDescription gesture = new GestureDescription.Builder().addStroke(next).build();
        isBusy = service.dispatchGesture(gesture, this, null);
        stroke = isBusy && next.willContinue() ? next : null;
        strokeX = x;
        strokeY = y;
    }
}
