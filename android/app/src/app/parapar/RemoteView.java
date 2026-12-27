package app.parapar;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.os.Build;
import android.text.InputType;
import android.view.HapticFeedbackConstants;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import app.parapar.link.Connection;
import app.parapar.link.Message;
import app.parapar.link.ScreenReceiver;
import java.io.IOException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.RejectedExecutionException;

/**
 * The picture of a PC, and the touches and typing that control it.
 *
 * Tap: click. Hold: right click. Drag: drag. Two fingers: scroll, or zoom when
 * they move apart.
 */
final class RemoteView extends View implements ScreenReceiver.Display {
    /** Scan code, whether it is an extended key, and the Windows code. */
    static final int[] ESCAPE = {0x01, 0, 0x1B};
    static final int[] WINDOWS = {0x5B, 1, 0x5B};
    static final int[] BACKSPACE = {0x0E, 0, 0x08};
    private static final int[] TAB = {0x0F, 0, 0x09};
    private static final int[] ENTER = {0x1C, 0, 0x0D};
    private static final int[] DELETE = {0x53, 1, 0x2E};
    private static final int[] HOME = {0x47, 1, 0x24};
    private static final int[] END = {0x4F, 1, 0x23};
    private static final int[] LEFT = {0x4B, 1, 0x25};
    private static final int[] UP = {0x48, 1, 0x26};
    private static final int[] RIGHT = {0x4D, 1, 0x27};
    private static final int[] DOWN = {0x50, 1, 0x28};

    private static final float MAX_ZOOM = 5;
    /** Movement in dp for one step of the wheel. */
    private static final float WHEEL_DISTANCE = 36;
    private static final int WHEEL_STEP = 120;

    private enum Mode {
        IDLE,
        /** One finger that has not moved: a tap or a hold. */
        WAITING,
        DRAGGING,
        /** Two fingers that have not moved yet. */
        PAIR,
        SCROLLING,
        ZOOMING,
        /** Everything until the last finger leaves belongs to a finished gesture. */
        DONE
    }

    private final ExecutorService sender = Executors.newSingleThreadExecutor();
    private final Paint paint = new Paint(Paint.FILTER_BITMAP_FLAG);
    private final float density;
    private final int slop;
    private final Runnable hold = new Runnable() {
        @Override
        public void run() {
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS);
            mode = Mode.DONE;
            sendMove(startX, startY);
            click(Message.RIGHT);
        }
    };

    private volatile Connection connection;
    private Runnable started;

    // Written by the thread that receives, and read while drawing.
    private final Object lock = new Object();
    private Bitmap picture;
    private Canvas canvas;
    private Bitmap pointer;
    private boolean isPointerVisible;
    private int pointerX;
    private int pointerY;

    private final Matrix matrix = new Matrix();
    private float zoom = 1;
    /** Offset from the centre, in pixels of this view. */
    private float panX;
    private float panY;
    private int keyboardHeight;

    private Mode mode = Mode.IDLE;
    private float startX;
    private float startY;
    private float lastX;
    private float lastY;
    private float lastDistance;
    private float wheelX;
    private float wheelY;
    private long lastTap;
    private float lastTapX;
    private float lastTapY;

    RemoteView(Context context) {
        super(context);
        density = getResources().getDisplayMetrics().density;
        slop = ViewConfiguration.get(context).getScaledTouchSlop();
        setFocusable(true);
        setFocusableInTouchMode(true);
        setDefaultFocusHighlightEnabled(false);
    }

    /** `started` runs on the main thread with the first picture. */
    void attach(Connection connection, Runnable started) {
        this.started = started;
        this.connection = connection;
    }

    void detach() {
        connection = null;
        removeCallbacks(hold);
        sender.shutdown();
    }

    boolean hasPicture() {
        synchronized (lock) {
            return picture != null;
        }
    }

    // ----- The picture -----

    @Override
    public void resize(int width, int height) {
        synchronized (lock) {
            if (picture == null) {
                post(started);
            }
            picture = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
            picture.setHasAlpha(false);
            canvas = new Canvas(picture);
        }
        postInvalidate();
    }

    @Override
    public void draw(int x, int y, int width, int height, byte[] jpeg) throws IOException {
        Bitmap part = BitmapFactory.decodeByteArray(jpeg, 0, jpeg.length);
        if (part == null || part.getWidth() != width || part.getHeight() != height) {
            throw new IOException("damaged picture");
        }
        synchronized (lock) {
            canvas.drawBitmap(part, x, y, null);
        }
        part.recycle();
    }

    @Override
    public void finish() {
        postInvalidate();
    }

    @Override
    public void movePointer(boolean isVisible, int x, int y) {
        synchronized (lock) {
            isPointerVisible = isVisible;
            pointerX = x;
            pointerY = y;
        }
        postInvalidate();
    }

    @Override
    public void changePointer(int width, int height, int[] pixels) {
        Bitmap shape = null;
        if (width > 0 && height > 0) {
            shape = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
            // The colours are multiplied already, so they go in as they are.
            int[] raw = new int[pixels.length];
            for (int i = 0; i < pixels.length; i++) {
                int color = pixels[i];
                raw[i] = color & 0xFF00FF00 | (color & 0xFF) << 16 | color >> 16 & 0xFF;
            }
            shape.copyPixelsFromBuffer(java.nio.IntBuffer.wrap(raw));
        }
        synchronized (lock) {
            pointer = shape;
        }
        postInvalidate();
    }

    @Override
    protected void onDraw(Canvas target) {
        synchronized (lock) {
            if (picture == null) {
                return;
            }
            place();
            target.drawBitmap(picture, matrix, paint);
            if (isPointerVisible && pointer != null) {
                target.save();
                target.concat(matrix);
                target.drawBitmap(pointer, pointerX, pointerY, paint);
                target.restore();
            }
        }
    }

    /**
     * Fits the picture into the screen, with zoom on top. It keeps its size when
     * the keyboard covers the lower part, and moves instead.
     */
    private void place() {
        int height = getHeight() - keyboardHeight;
        float scale = zoom * Math.min((float) getWidth() / picture.getWidth(), (float) getHeight() / picture.getHeight());
        float roomX = Math.max(0, picture.getWidth() * scale - getWidth()) / 2;
        float roomY = Math.max(0, picture.getHeight() * scale - height) / 2;
        panX = Math.max(-roomX, Math.min(roomX, panX));
        panY = Math.max(-roomY, Math.min(roomY, panY));
        matrix.setScale(scale, scale);
        matrix.postTranslate((getWidth() - picture.getWidth() * scale) / 2 + panX,
                (height - picture.getHeight() * scale) / 2 + panY);
    }

    @Override
    public WindowInsets onApplyWindowInsets(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= 30) {
            setKeyboardHeight(insets.getInsets(WindowInsets.Type.ime()).bottom);
        }
        return super.onApplyWindowInsets(insets);
    }

    private void setKeyboardHeight(int height) {
        if (height == keyboardHeight) {
            return;
        }
        synchronized (lock) {
            if (height > keyboardHeight && picture != null) {
                // The last touch is most likely where the text goes.
                float[] middle = {0, picture.getHeight() / 2f};
                matrix.mapPoints(middle);
                panY = middle[1] - startY;
            }
        }
        keyboardHeight = height;
        invalidate();
    }

    // ----- Touches -----

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        switch (event.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                mode = Mode.WAITING;
                startX = event.getX();
                startY = event.getY();
                postDelayed(hold, ViewConfiguration.getLongPressTimeout());
                break;
            case MotionEvent.ACTION_POINTER_DOWN:
                if (mode == Mode.WAITING && event.getPointerCount() == 2) {
                    removeCallbacks(hold);
                    mode = Mode.PAIR;
                    rememberPair(event);
                    startX = lastX;
                    startY = lastY;
                }
                break;
            case MotionEvent.ACTION_MOVE:
                if (event.getPointerCount() >= 2) {
                    movePair(event);
                } else {
                    moveFinger(event);
                }
                break;
            case MotionEvent.ACTION_POINTER_UP:
                if (mode != Mode.DRAGGING) {
                    mode = Mode.DONE;
                }
                break;
            case MotionEvent.ACTION_UP:
                if (mode == Mode.WAITING) {
                    tap(event);
                }
                endTouch();
                break;
            case MotionEvent.ACTION_CANCEL:
                endTouch();
                break;
            default:
                break;
        }
        return true;
    }

    private void endTouch() {
        removeCallbacks(hold);
        if (mode == Mode.DRAGGING) {
            send(Message.button(Message.LEFT, false));
        }
        mode = Mode.IDLE;
    }

    private void tap(MotionEvent event) {
        boolean isSecond = event.getEventTime() - lastTap < ViewConfiguration.getDoubleTapTimeout() + 100
                && Math.hypot(startX - lastTapX, startY - lastTapY) < 24 * density;
        // Windows sees a double click only if both are at the same place.
        if (!isSecond) {
            sendMove(startX, startY);
        }
        click(Message.LEFT);
        lastTap = isSecond ? 0 : event.getEventTime();
        lastTapX = startX;
        lastTapY = startY;
    }

    private void moveFinger(MotionEvent event) {
        float x = event.getX();
        float y = event.getY();
        if (mode == Mode.WAITING && Math.hypot(x - startX, y - startY) > slop) {
            removeCallbacks(hold);
            mode = Mode.DRAGGING;
            sendMove(startX, startY);
            send(Message.button(Message.LEFT, true));
        }
        if (mode == Mode.DRAGGING) {
            sendMove(x, y);
        }
    }

    private void rememberPair(MotionEvent event) {
        lastX = (event.getX(0) + event.getX(1)) / 2;
        lastY = (event.getY(0) + event.getY(1)) / 2;
        lastDistance = distance(event);
    }

    private static float distance(MotionEvent event) {
        return (float) Math.hypot(event.getX(0) - event.getX(1), event.getY(0) - event.getY(1));
    }

    private void movePair(MotionEvent event) {
        float x = (event.getX(0) + event.getX(1)) / 2;
        float y = (event.getY(0) + event.getY(1)) / 2;
        if (mode == Mode.PAIR) {
            if (Math.abs(distance(event) - lastDistance) > 2 * slop) {
                mode = Mode.ZOOMING;
                rememberPair(event);
            } else if (Math.hypot(x - lastX, y - lastY) > slop) {
                mode = Mode.SCROLLING;
                rememberPair(event);
                wheelX = 0;
                wheelY = 0;
                sendMove(startX, startY);
            }
            return;
        }
        if (mode == Mode.ZOOMING) {
            float before = zoom;
            zoom = Math.max(1, Math.min(MAX_ZOOM, zoom * distance(event) / Math.max(1, lastDistance)));
            // What is between the fingers stays there.
            float centerX = getWidth() / 2f;
            float centerY = (getHeight() - keyboardHeight) / 2f;
            panX = x - centerX - (lastX - centerX - panX) * zoom / before;
            panY = y - centerY - (lastY - centerY - panY) * zoom / before;
            rememberPair(event);
            invalidate();
        } else if (mode == Mode.SCROLLING) {
            float step = WHEEL_STEP / (WHEEL_DISTANCE * density);
            wheelX -= (x - lastX) * step;
            wheelY += (y - lastY) * step;
            rememberPair(event);
            int dx = (int) wheelX;
            int dy = (int) wheelY;
            if (dx != 0 || dy != 0) {
                wheelX -= dx;
                wheelY -= dy;
                send(Message.wheel(dx, dy));
            }
        }
    }

    private void click(int button) {
        send(Message.button(button, true));
        send(Message.button(button, false));
    }

    private void sendMove(float x, float y) {
        float[] point = {x, y};
        synchronized (lock) {
            Matrix inverse = new Matrix();
            if (picture == null || !matrix.invert(inverse)) {
                return;
            }
            inverse.mapPoints(point);
            point[0] = Math.max(0, Math.min(picture.getWidth() - 1, point[0]));
            point[1] = Math.max(0, Math.min(picture.getHeight() - 1, point[1]));
        }
        send(Message.move((int) point[0], (int) point[1]));
    }

    /** In order, and never on the main thread. */
    private void send(final byte[] message) {
        final Connection target = connection;
        if (target == null) {
            return;
        }
        try {
            sender.execute(new Runnable() {
                @Override
                public void run() {
                    try {
                        target.send(message);
                    } catch (IOException error) {
                        // The thread that receives notices as well, and reports it.
                        target.close();
                    }
                }
            });
        } catch (RejectedExecutionException error) {
            // The activity is closing.
        }
    }

    // ----- Typing -----

    void press(int[] key) {
        send(Message.key(key[0], key[1] != 0, key[2], true));
        send(Message.key(key[0], key[1] != 0, key[2], false));
    }

    void type(String text) {
        if (!text.isEmpty()) {
            send(Message.text(text));
        }
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return true;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
        info.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN
                | EditorInfo.IME_ACTION_NONE;
        return new Typing(this);
    }

    @Override
    public boolean onKeyDown(int code, KeyEvent event) {
        int[] key = keyFor(code);
        if (key != null) {
            press(key);
            return true;
        }
        int character = event.getUnicodeChar();
        if (character != 0 && !event.isCtrlPressed() && !event.isAltPressed()) {
            type(new String(Character.toChars(character)));
            return true;
        }
        return super.onKeyDown(code, event);
    }

    private static int[] keyFor(int code) {
        switch (code) {
            case KeyEvent.KEYCODE_DEL: return BACKSPACE;
            case KeyEvent.KEYCODE_FORWARD_DEL: return DELETE;
            case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER: return ENTER;
            case KeyEvent.KEYCODE_TAB: return TAB;
            case KeyEvent.KEYCODE_ESCAPE: return ESCAPE;
            case KeyEvent.KEYCODE_MOVE_HOME: return HOME;
            case KeyEvent.KEYCODE_MOVE_END: return END;
            case KeyEvent.KEYCODE_DPAD_LEFT: return LEFT;
            case KeyEvent.KEYCODE_DPAD_RIGHT: return RIGHT;
            case KeyEvent.KEYCODE_DPAD_UP: return UP;
            case KeyEvent.KEYCODE_DPAD_DOWN: return DOWN;
            default: return null;
        }
    }
}
