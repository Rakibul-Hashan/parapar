package app.parapar;

import android.graphics.Point;
import app.parapar.link.ScreenSender;

/** A picture of the whole screen, which can be smaller than the screen. */
interface Picture extends ScreenSender.Source {
    Point size();
}
