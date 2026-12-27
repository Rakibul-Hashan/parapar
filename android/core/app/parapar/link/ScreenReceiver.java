package app.parapar.link;

import java.io.ByteArrayOutputStream;
import java.io.IOException;

/** Receives the screen of a PC. */
public final class ScreenReceiver {
    private static final int MAX_SIDE = 8192;
    private static final int MAX_UPDATE = 64 * 1024 * 1024;

    /** Called on the thread that receives. */
    public interface Display {
        void resize(int width, int height) throws IOException;

        void draw(int x, int y, int width, int height, byte[] jpeg) throws IOException;

        /** All parts of an update are drawn. */
        void finish();

        /** Top left corner of the pointer. */
        void movePointer(boolean isVisible, int x, int y);

        /** Pixels are 0xAARRGGBB, with colours that are multiplied by the opacity. */
        void changePointer(int width, int height, int[] pixels);
    }

    private ScreenReceiver() {}

    /** Runs until the connection ends, which it reports as an exception. Close the connection to stop. */
    public static void run(Connection connection, long id, String name, Display display) throws IOException {
        connection.send(Message.controls(id, name));
        Refusal.expectAcceptance(connection);
        connection.keepAlive();
        ByteArrayOutputStream update = new ByteArrayOutputStream();
        int width = 0;
        int height = 0;
        long shown = 0;
        while (true) {
            Message message = Message.read(connection.receive());
            switch (message.type) {
                case Message.SIZE:
                    width = message.x;
                    height = message.y;
                    if (width < 1 || height < 1 || width > MAX_SIDE || height > MAX_SIDE) {
                        throw new IOException("damaged picture");
                    }
                    update.reset();
                    display.resize(width, height);
                    break;
                case Message.PART:
                    if (update.size() + message.data.length > MAX_UPDATE) {
                        throw new IOException("damaged picture");
                    }
                    update.write(message.data);
                    if (message.flag) {
                        draw(new Wire.Reader(update.toByteArray()), width, height, display);
                        update.reset();
                        connection.send(Message.shown(++shown));
                    }
                    break;
                case Message.POINTER:
                    display.movePointer(message.flag, message.x, message.y);
                    break;
                case Message.POINTER_SHAPE:
                    display.changePointer(message.x, message.y, unpack(message.data, message.x * message.y));
                    break;
                case Message.PING:
                    connection.send(Message.pong(message.number));
                    break;
                case Message.PONG:
                    break;
                case Message.REFUSE:
                    throw new Refusal(message.text);
                default:
                    throw new IOException("unexpected message");
            }
        }
    }

    private static void draw(Wire.Reader in, int width, int height, Display display) throws IOException {
        for (int left = in.number(1 << 16); left > 0; left--) {
            int x = in.number(width);
            int y = in.number(height);
            int blockWidth = in.number(width - x);
            int blockHeight = in.number(height - y);
            display.draw(x, y, blockWidth, blockHeight, in.bytes());
        }
        display.finish();
    }

    /** Unpacks an LZ4 block of blue, green, red, opacity bytes. */
    static int[] unpack(byte[] packed, int count) throws IOException {
        byte[] data = new byte[count * 4];
        int to = 0;
        try {
            for (int from = 0; from < packed.length; ) {
                int token = packed[from++] & 0xFF;
                int literals = token >> 4;
                if (literals == 15) {
                    int more;
                    do {
                        more = packed[from++] & 0xFF;
                        literals += more;
                    } while (more == 255);
                }
                System.arraycopy(packed, from, data, to, literals);
                from += literals;
                to += literals;
                if (from == packed.length) {
                    break;
                }
                int distance = packed[from] & 0xFF | (packed[from + 1] & 0xFF) << 8;
                from += 2;
                int length = token & 15;
                if (length == 15) {
                    int more;
                    do {
                        more = packed[from++] & 0xFF;
                        length += more;
                    } while (more == 255);
                }
                if (distance == 0) {
                    throw new IOException("damaged pointer");
                }
                for (length += 4; length > 0; length--, to++) {
                    data[to] = data[to - distance];
                }
            }
        } catch (IndexOutOfBoundsException error) {
            throw new IOException("damaged pointer", error);
        }
        if (to != data.length) {
            throw new IOException("damaged pointer");
        }
        int[] pixels = new int[count];
        for (int i = 0; i < count; i++) {
            int at = 4 * i;
            pixels[i] = (data[at + 3] & 0xFF) << 24 | (data[at + 2] & 0xFF) << 16
                    | (data[at + 1] & 0xFF) << 8 | data[at] & 0xFF;
        }
        return pixels;
    }
}
