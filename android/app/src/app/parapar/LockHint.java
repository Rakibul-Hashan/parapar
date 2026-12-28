package app.parapar;

import android.accessibilityservice.AccessibilityService;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Point;
import android.graphics.Rect;
import android.text.Layout;
import android.text.StaticLayout;
import android.text.TextPaint;
import android.view.accessibility.AccessibilityNodeInfo;
import java.util.List;

/**
 * Newer versions of Android leave the page for the PIN out of every picture. The user at
 * the PC would see black, so this tells them what to do, and where the dots of a pattern are.
 * It shows nothing of what is typed.
 */
final class LockHint {
    private static final String PATTERN = "com.android.systemui:id/lockPatternView";
    private static final int SAMPLES = 24;

    private LockHint() {}

    /** Whether nothing at all can be seen. Checks a grid of points below the status bar. */
    static boolean isNeeded(Bitmap picture) {
        for (int row = 2; row < SAMPLES; row++) {
            for (int column = 0; column < SAMPLES; column++) {
                int x = picture.getWidth() * column / SAMPLES;
                int y = picture.getHeight() * row / SAMPLES;
                if ((picture.getPixel(x, y) & 0xFFFFFF) != 0) {
                    return false;
                }
            }
        }
        return true;
    }

    static void draw(Bitmap picture, AccessibilityService service) {
        Rect pattern = findPattern(service);
        Canvas canvas = new Canvas(picture);
        TextPaint paint = new TextPaint(Paint.ANTI_ALIAS_FLAG);
        paint.setColor(Color.WHITE);
        paint.setTextSize(picture.getWidth() / 20f);
        String text = service.getString(pattern == null ? R.string.lock_hint : R.string.lock_hint_pattern);
        int width = picture.getWidth() * 4 / 5;
        StaticLayout layout = StaticLayout.Builder.obtain(text, 0, text.length(), paint, width)
                .setAlignment(Layout.Alignment.ALIGN_CENTER).build();
        canvas.save();
        canvas.translate((picture.getWidth() - width) / 2f, picture.getHeight() / 8f);
        layout.draw(canvas);
        canvas.restore();
        if (pattern == null) {
            return;
        }
        Point full = Display.size(service);
        float scale = (float) picture.getWidth() / full.x;
        for (int dot = 0; dot < 9; dot++) {
            float x = pattern.left + pattern.width() * (dot % 3 * 2 + 1) / 6f;
            float y = pattern.top + pattern.height() * (dot / 3 * 2 + 1) / 6f;
            canvas.drawCircle(x * scale, y * scale, picture.getWidth() / 45f, paint);
        }
    }

    /** Null if the phone asks for something else, or if its maker uses another name. */
    private static Rect findPattern(AccessibilityService service) {
        AccessibilityNodeInfo root = service.getRootInActiveWindow();
        List<AccessibilityNodeInfo> found = root == null ? null : root.findAccessibilityNodeInfosByViewId(PATTERN);
        if (found == null || found.isEmpty()) {
            return null;
        }
        Rect area = new Rect();
        found.get(0).getBoundsInScreen(area);
        return area;
    }
}
