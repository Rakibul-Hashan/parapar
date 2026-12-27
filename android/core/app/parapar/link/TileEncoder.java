package app.parapar.link;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Finds what changed on the screen and packs it as JPEG images.
 *
 * It works like `Encoder` in `video.rs`: reduced quality while something moves,
 * and nearly free of loss as soon as it stands still.
 */
public final class TileEncoder {
    private static final int TILE = 64;
    private static final int MAX_RUN = 8;
    private static final long SETTLE = 250;
    private static final int MAX_SETTLED = 64;
    private static final int FINE = 95;
    private static final int BEST = 80;
    private static final int WORST = 40;
    private static final long SLOW = 90;
    private static final long FAST = 40;

    private static final long UNKNOWN = -1;
    private static final long DONE = -2;

    /** Turns pixels (0xAARRGGBB) into a JPEG image. */
    public interface Compressor {
        byte[] compress(int[] pixels, int width, int height, int quality);
    }

    private final int width;
    private final int height;
    private final int columns;
    private final Compressor compressor;
    /** What the PC shows, apart from losses. */
    private final int[] sent;
    /** When each tile changed, as long as it is not sent in high quality. */
    private final long[] changed;
    private int quality = BEST;

    public TileEncoder(int width, int height, Compressor compressor) {
        this.width = width;
        this.height = height;
        this.compressor = compressor;
        columns = (width + TILE - 1) / TILE;
        sent = new int[width * height];
        changed = new long[columns * ((height + TILE - 1) / TILE)];
        Arrays.fill(changed, UNKNOWN);
    }

    /** Adapts the quality to how many milliseconds an update took to arrive. */
    public void deliveredIn(long time) {
        if (time > SLOW) {
            quality = Math.max(WORST, quality - 8);
        } else if (time < FAST) {
            quality = Math.min(BEST, quality + 1);
        }
    }

    public boolean isSettling() {
        for (long time : changed) {
            if (time >= 0) {
                return true;
            }
        }
        return false;
    }

    /**
     * Returns null if there is nothing to send. Pass null for `image` if it has
     * not changed. Its pixels are 0xAABBGGRR, as the screen is captured.
     */
    public byte[] encode(int[] image, long now) {
        int[] qualities = new int[changed.length];
        if (image != null) {
            for (int tile = 0; tile < changed.length; tile++) {
                if (update(image, tile) || changed[tile] == UNKNOWN) {
                    changed[tile] = now;
                    qualities[tile] = quality;
                }
            }
        }
        int settled = 0;
        for (int tile = 0; tile < changed.length && settled < MAX_SETTLED; tile++) {
            if (changed[tile] >= 0 && now - changed[tile] >= SETTLE) {
                changed[tile] = DONE;
                qualities[tile] = FINE;
                settled++;
            }
        }
        List<byte[]> blocks = new ArrayList<>();
        for (int first = 0; first < qualities.length; ) {
            int next = first + 1;
            // A run ends at the edge of the picture.
            while (next % columns != 0 && next < first + MAX_RUN && qualities[next] == qualities[first]) {
                next++;
            }
            if (qualities[first] != 0) {
                blocks.add(compress(first, next - first, qualities[first]));
            }
            first = next;
        }
        if (blocks.isEmpty()) {
            return null;
        }
        Wire.Writer out = new Wire.Writer().number(blocks.size());
        for (byte[] block : blocks) {
            out.raw(block);
        }
        return out.done();
    }

    /** Takes over a tile, and returns true if it was different. */
    private boolean update(int[] image, int tile) {
        int left = tile % columns * TILE;
        int top = tile / columns * TILE;
        int length = Math.min(TILE, width - left);
        int bottom = Math.min(top + TILE, height);
        boolean isDifferent = false;
        for (int y = top; y < bottom; y++) {
            int start = y * width + left;
            for (int i = start; i < start + length; i++) {
                if (image[i] != sent[i]) {
                    isDifferent = true;
                    System.arraycopy(image, i, sent, i, start + length - i);
                    break;
                }
            }
        }
        return isDifferent;
    }

    private byte[] compress(int tile, int count, int quality) {
        int left = tile % columns * TILE;
        int top = tile / columns * TILE;
        int blockWidth = Math.min(count * TILE, width - left);
        int blockHeight = Math.min(TILE, height - top);
        int[] pixels = new int[blockWidth * blockHeight];
        for (int y = 0; y < blockHeight; y++) {
            for (int x = 0; x < blockWidth; x++) {
                int color = sent[(top + y) * width + left + x];
                pixels[y * blockWidth + x] =
                        0xFF000000 | (color & 0xFF) << 16 | color & 0xFF00 | color >> 16 & 0xFF;
            }
        }
        byte[] jpeg = compressor.compress(pixels, blockWidth, blockHeight, quality);
        return new Wire.Writer().number(left).number(top).number(blockWidth).number(blockHeight)
                .bytes(jpeg, 0, jpeg.length).done();
    }
}
