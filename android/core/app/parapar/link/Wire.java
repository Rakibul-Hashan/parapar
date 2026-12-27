package app.parapar.link;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

/** The compact binary format of all messages (the "postcard" format of the PC side). */
public final class Wire {
    private Wire() {}

    public static final class Writer {
        private final ByteArrayOutputStream out = new ByteArrayOutputStream();

        /** Seven bits per byte, lowest first; the top bit says that more follow. */
        public Writer number(long value) {
            while ((value & ~0x7FL) != 0) {
                out.write((int) (value & 0x7F | 0x80));
                value >>>= 7;
            }
            out.write((int) value);
            return this;
        }

        /** Numbers that can be negative alternate: 0, -1, 1, -2, 2... */
        public Writer signed(int value) {
            return number(((long) value << 1 ^ (long) value >> 63));
        }

        public Writer flag(boolean value) {
            out.write(value ? 1 : 0);
            return this;
        }

        public Writer raw(byte[] data) {
            out.write(data, 0, data.length);
            return this;
        }

        public Writer bytes(byte[] data, int from, int length) {
            number(length);
            out.write(data, from, length);
            return this;
        }

        public Writer text(String text) {
            byte[] data = text.getBytes(StandardCharsets.UTF_8);
            return bytes(data, 0, data.length);
        }

        public byte[] done() {
            return out.toByteArray();
        }
    }

    public static final class Reader {
        private final byte[] data;
        private int at;

        public Reader(byte[] data) {
            this(data, 0);
        }

        public Reader(byte[] data, int start) {
            this.data = data;
            this.at = start;
        }

        private int next() throws IOException {
            if (at >= data.length) {
                throw new IOException("damaged message");
            }
            return data[at++] & 0xFF;
        }

        public long number() throws IOException {
            long value = 0;
            for (int shift = 0; shift < 64; shift += 7) {
                int part = next();
                value |= (long) (part & 0x7F) << shift;
                if ((part & 0x80) == 0) {
                    return value;
                }
            }
            throw new IOException("damaged message");
        }

        /** A number that has to be between 0 and `limit`. */
        public int number(int limit) throws IOException {
            long value = number();
            if (value < 0 || value > limit) {
                throw new IOException("damaged message");
            }
            return (int) value;
        }

        public int signed() throws IOException {
            long value = number();
            return (int) (value >>> 1 ^ -(value & 1));
        }

        public boolean flag() throws IOException {
            return next() != 0;
        }

        public byte[] raw(int length) throws IOException {
            if (length > data.length - at) {
                throw new IOException("damaged message");
            }
            byte[] part = new byte[length];
            System.arraycopy(data, at, part, 0, length);
            at += length;
            return part;
        }

        public byte[] bytes() throws IOException {
            return raw(number(data.length - at));
        }

        public String text() throws IOException {
            return new String(bytes(), StandardCharsets.UTF_8);
        }

        public boolean isAtEnd() {
            return at == data.length;
        }
    }
}
