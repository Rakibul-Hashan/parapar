package app.parapar;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.view.View;
import java.util.Random;

/** A soft gradient with grain and thin lines, like the cards of the PC app. */
final class GradientView extends View {
    /** Positions in a unit square and their colours, see `src/ui/shapes.rs`. */
    static final float[][] VIOLET = {
        {0, 0, 0x86B7F7}, {1, 0, 0xCDB2F7}, {.55f, .42f, 0x8A8FEC}, {0, 1, 0x3F57BE}, {1, 1, 0x8447A8}
    };
    static final float[][] TEAL = {
        {0, 0, 0x83DCCB}, {1, 0, 0xB2E08D}, {.55f, .42f, 0x4DB3A0}, {0, 1, 0x17706F}, {1, 1, 0x2B7A4C}
    };
    static final float[][] AMBER = {
        {0, 0, 0xE3B23F}, {1, 0, 0xF3CB52}, {.55f, .42f, 0xD98A35}, {0, 1, 0xA94A22}, {1, 1, 0xB4591F}
    };
    static final float[][] PINK = {
        {0, 0, 0xF7B7C0}, {1, 0, 0xF08BB0}, {.55f, .42f, 0xE2648F}, {0, 1, 0xB02E66}, {1, 1, 0xB93F55}
    };
    private static final int STEPS = 32;
    private static final int GRAIN = 128;
    private static final int CIRCLES = 5;

    private final Paint picture = new Paint(Paint.FILTER_BITMAP_FLAG | Paint.ANTI_ALIAS_FLAG);
    private final Paint grain = new Paint();
    private final Paint line = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Path shape = new Path();
    private final float radius;
    private final boolean hasLines;
    private Bitmap gradient;

    GradientView(Context context, float[][] colors, float radius, boolean hasLines) {
        super(context);
        this.radius = radius;
        this.hasLines = hasLines;
        setColors(colors);
        int[] noise = new int[GRAIN * GRAIN];
        Random random = new Random(7);
        for (int i = 0; i < noise.length; i++) {
            int value = random.nextBoolean() ? 0xFFFFFF : 0;
            noise[i] = random.nextInt(26) << 24 | value;
        }
        Bitmap tile = Bitmap.createBitmap(noise, GRAIN, GRAIN, Bitmap.Config.ARGB_8888);
        grain.setShader(new BitmapShader(tile, Shader.TileMode.REPEAT, Shader.TileMode.REPEAT));
        line.setStyle(Paint.Style.STROKE);
        line.setStrokeWidth(getResources().getDisplayMetrics().density);
        line.setColor(0x80FFFFFF);
    }

    void setColors(float[][] colors) {
        int[] pixels = new int[STEPS * STEPS];
        for (int i = 0; i < pixels.length; i++) {
            float x = (i % STEPS) / (STEPS - 1f);
            float y = (i / STEPS) / (STEPS - 1f);
            float total = 0;
            float[] sum = new float[3];
            for (float[] color : colors) {
                float distance = (x - color[0]) * (x - color[0]) + (y - color[1]) * (y - color[1]);
                float weight = (float) Math.pow(distance + .06f, -1.5);
                total += weight;
                for (int channel = 0; channel < 3; channel++) {
                    sum[channel] += weight * ((int) color[2] >> 16 - 8 * channel & 0xFF);
                }
            }
            pixels[i] = 0xFF000000 | Math.round(sum[0] / total) << 16 | Math.round(sum[1] / total) << 8
                    | Math.round(sum[2] / total);
        }
        gradient = Bitmap.createBitmap(pixels, STEPS, STEPS, Bitmap.Config.ARGB_8888);
        invalidate();
    }

    @Override
    protected void onSizeChanged(int width, int height, int oldWidth, int oldHeight) {
        shape.reset();
        shape.addRoundRect(new RectF(0, 0, width, height), radius, radius, Path.Direction.CW);
    }

    @Override
    protected void onDraw(Canvas canvas) {
        canvas.save();
        canvas.clipPath(shape);
        canvas.drawBitmap(gradient, null, new Rect(0, 0, getWidth(), getHeight()), picture);
        canvas.drawPaint(grain);
        if (hasLines) {
            float size = getHeight() * .3f;
            float centerX = getWidth() - size * 2.1f;
            float centerY = getHeight() * .36f;
            for (int i = 0; i < CIRCLES; i++) {
                canvas.drawCircle(centerX + (i - CIRCLES / 2) * size * .42f, centerY, size * .8f, line);
            }
        }
        canvas.restore();
    }
}
