package app.parapar;

import android.accessibilityservice.AccessibilityService;
import android.annotation.TargetApi;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Point;
import android.graphics.Rect;
import android.view.Display;
import app.parapar.link.ScreenSender;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.Executor;
import java.util.concurrent.TimeUnit;

/**
 * Shows the screen about three times a second through the accessibility service.
 * It is only for the time before the owner has answered Android's question about
 * the screen: the lock screen, and the question itself.
 */
@TargetApi(30)
final class Screenshots implements Picture, AccessibilityService.TakeScreenshotCallback {
    /** Android refuses faster ones. */
    private static final long INTERVAL = 350;
    private static final long INTERVAL_AFTER_FAILURE = 1000;

    private static final Executor AT_ONCE = new Executor() {
        @Override
        public void execute(Runnable work) {
            work.run();
        }
    };

    private final ControlService service;
    /** Holds a picture, or null in an array of its own after a failure. */
    private final BlockingQueue<Bitmap[]> taken = new ArrayBlockingQueue<>(1);
    private boolean isAsked;
    private long nextTime;

    Screenshots(ControlService service) {
        this.service = service;
    }

    @Override
    public Point size() {
        return ScreenService.pictureSize(service);
    }

    @Override
    public ScreenSender.Frame next(long wait) throws InterruptedException {
        long now = System.nanoTime() / 1_000_000;
        if (!isAsked && now >= nextTime) {
            isAsked = true;
            nextTime = now + INTERVAL;
            service.takeScreenshot(Display.DEFAULT_DISPLAY, AT_ONCE, this);
        }
        Bitmap[] result = taken.poll(wait, TimeUnit.MILLISECONDS);
        if (result == null) {
            return null;
        }
        isAsked = false;
        if (result[0] == null) {
            nextTime = now + INTERVAL_AFTER_FAILURE;
            return null;
        }
        return frame(result[0]);
    }

    private ScreenSender.Frame frame(Bitmap full) {
        Point size = size();
        Bitmap picture = Bitmap.createBitmap(size.x, size.y, Bitmap.Config.ARGB_8888);
        new Canvas(picture).drawBitmap(full, null, new Rect(0, 0, size.x, size.y), new Paint(Paint.FILTER_BITMAP_FLAG));
        if (service.isOnLockScreen() && LockHint.isNeeded(picture)) {
            LockHint.draw(picture, service);
        }
        ByteBuffer bytes = ByteBuffer.allocate(size.x * size.y * 4).order(ByteOrder.LITTLE_ENDIAN);
        picture.copyPixelsToBuffer(bytes);
        bytes.rewind();
        int[] pixels = new int[size.x * size.y];
        bytes.asIntBuffer().get(pixels);
        picture.recycle();
        full.recycle();
        return new ScreenSender.Frame(size.x, size.y, pixels);
    }

    @Override
    public void onSuccess(AccessibilityService.ScreenshotResult result) {
        Bitmap shared = Bitmap.wrapHardwareBuffer(result.getHardwareBuffer(), result.getColorSpace());
        Bitmap own = shared == null ? null : shared.copy(Bitmap.Config.ARGB_8888, false);
        result.getHardwareBuffer().close();
        taken.offer(new Bitmap[] {own});
    }

    @Override
    public void onFailure(int reason) {
        taken.offer(new Bitmap[] {null});
    }
}
