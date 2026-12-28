package app.parapar.link;

import java.io.IOException;

/** What travels on a connection. The numbers are the order of the messages in `protocol.rs`. */
public final class Message {
    public static final int VERSION = 1;

    public static final int PING = 2;
    public static final int PONG = 3;
    public static final int MOVE = 5;
    public static final int BUTTON = 6;
    public static final int WHEEL = 7;
    public static final int KEY = 8;
    static final int GRANT = 14;
    public static final int ACCEPT = 16;
    public static final int REFUSE = 17;
    public static final int SIZE = 18;
    public static final int PART = 19;
    public static final int SHOWN = 20;
    public static final int POINTER = 21;
    public static final int POINTER_SHAPE = 22;
    private static final int SHOWS = 23;
    private static final int CONTROLS = 24;
    public static final int TEXT = 25;
    public static final int PHONE_BUTTON = 26;
    private static final int WAITS = 27;

    public static final int LEFT = 0;
    public static final int RIGHT = 1;
    public static final int MIDDLE = 2;

    public static final int BACK = 0;
    public static final int HOME = 1;
    public static final int RECENTS = 2;

    public final int type;
    /**
     * What it means depends on the type: a position, a size, a wheel movement, a button
     * or the Windows code of a key.
     */
    public int x;
    public int y;
    /** A button or key that goes down, the last part of an update, or a visible pointer. */
    public boolean flag;
    public long number;
    public String text;
    public byte[] data;

    private Message(int type) {
        this.type = type;
    }

    public static Message read(byte[] bytes) throws IOException {
        Wire.Reader in = new Wire.Reader(bytes);
        Message message = new Message(in.number(1000));
        switch (message.type) {
            case PING:
            case PONG:
            case SHOWN:
                message.number = in.number();
                break;
            case MOVE:
                message.x = in.signed();
                message.y = in.signed();
                break;
            case BUTTON:
                message.x = in.number(4);
                message.flag = in.flag();
                break;
            case WHEEL:
                message.x = in.signed();
                message.y = in.signed();
                break;
            case KEY:
                in.number(65535);
                in.flag();
                message.x = in.number(65535);
                message.flag = in.flag();
                break;
            case GRANT:
                // The arrangement of the screens follows; a phone has no place in it.
                message.data = in.raw(32);
                break;
            case ACCEPT:
                break;
            case REFUSE:
            case TEXT:
                message.text = in.text();
                break;
            case SIZE:
                message.x = in.number(1 << 16);
                message.y = in.number(1 << 16);
                break;
            case PART:
                message.data = in.bytes();
                message.flag = in.flag();
                break;
            case POINTER:
                message.flag = in.flag();
                if (message.flag) {
                    message.x = in.signed();
                    message.y = in.signed();
                }
                break;
            case POINTER_SHAPE:
                message.x = in.number(256);
                message.y = in.number(256);
                message.data = in.bytes();
                break;
            case PHONE_BUTTON:
                message.x = in.number(2);
                break;
            default:
                throw new IOException("unexpected message");
        }
        return message;
    }

    private static Wire.Writer start(int type) {
        return new Wire.Writer().number(type);
    }

    public static byte[] pong(long number) {
        return start(PONG).number(number).done();
    }

    public static byte[] ping() {
        return start(PING).number(0).done();
    }

    public static byte[] shows(long id, String name) {
        return start(SHOWS).number(VERSION).number(id).text(name).done();
    }

    public static byte[] controls(long id, String name) {
        return start(CONTROLS).number(VERSION).number(id).text(name).done();
    }

    /** `port` is where this phone waits for the PCs, or zero if it does not any more. */
    public static byte[] waits(long id, String name, int port) {
        return start(WAITS).number(VERSION).number(id).text(name).number(port).done();
    }

    public static byte[] size(int width, int height) {
        return start(SIZE).number(width).number(height).done();
    }

    public static byte[] part(byte[] data, int from, int length, boolean isLast) {
        return start(PART).bytes(data, from, length).flag(isLast).done();
    }

    public static byte[] shown(long number) {
        return start(SHOWN).number(number).done();
    }

    public static byte[] move(int x, int y) {
        return start(MOVE).signed(x).signed(y).done();
    }

    public static byte[] button(int button, boolean isDown) {
        return start(BUTTON).number(button).flag(isDown).done();
    }

    public static byte[] wheel(int x, int y) {
        return start(WHEEL).signed(x).signed(y).done();
    }

    /** `scan` and `extended` name a key of a PC keyboard, `virtual` is its Windows code. */
    public static byte[] key(int scan, boolean extended, int virtual, boolean isDown) {
        return start(KEY).number(scan).flag(extended).number(virtual).flag(isDown).done();
    }

    public static byte[] text(String text) {
        return start(TEXT).text(text).done();
    }
}
