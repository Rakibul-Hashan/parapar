package app.parapar;

import android.content.Context;
import android.graphics.Point;
import android.hardware.display.DisplayManager;
import android.util.DisplayMetrics;

/** The screen of this phone. */
final class Display {
    private Display() {}

    /** The size in the current orientation, with the parts that the system uses. */
    @SuppressWarnings("deprecation")
    static Point size(Context context) {
        DisplayMetrics metrics = new DisplayMetrics();
        DisplayManager manager = context.getSystemService(DisplayManager.class);
        manager.getDisplay(android.view.Display.DEFAULT_DISPLAY).getRealMetrics(metrics);
        return new Point(metrics.widthPixels, metrics.heightPixels);
    }
}
