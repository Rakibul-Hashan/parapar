package app.parapar.link;

import java.io.IOException;
import java.util.ArrayDeque;
import java.util.concurrent.atomic.AtomicLong;

/** Shows the screen of this phone on a PC and passes on what is done there. */
public final class ScreenSender {
    private static final int PART = 60000;
    private static final int MAX_WAITING = 2;
    private static final long WAIT = 8;
    /** The PC gives up after a few seconds of silence. */
    private static final long PING_INTERVAL = 1000;

    public static final class Frame {
        public final int width;
        public final int height;
        /** 0xAABBGGRR. The next frame may use the same array. */
        public final int[] pixels;

        public Frame(int width, int height, int[] pixels) {
            this.width = width;
            this.height = height;
            this.pixels = pixels;
        }
    }

    public interface Source {
        /** Waits up to `wait` milliseconds for a new picture; null if there is none. */
        Frame next(long wait) throws InterruptedException;
    }

    public interface Input {
        void handle(Message message);
    }

    private final Connection connection;
    private final Source source;
    private final TileEncoder.Compressor compressor;
    private final Input input;
    private final AtomicLong shown = new AtomicLong();
    private volatile IOException failure;

    public ScreenSender(Connection connection, Source source, TileEncoder.Compressor compressor, Input input) {
        this.connection = connection;
        this.source = source;
        this.compressor = compressor;
        this.input = input;
    }

    /** Runs until the connection ends, which it reports as an exception. Close the connection to stop. */
    public void run(long id, String name) throws IOException {
        connection.send(Message.shows(id, name));
        Refusal.expectAcceptance(connection);
        Thread reader = new Thread(this::read, "parapar-input");
        reader.start();
        try {
            send();
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
        } catch (IOException error) {
            // What the PC said last explains more than the connection being gone.
            joinQuietly(reader);
            throw failure instanceof Refusal ? failure : error;
        } finally {
            connection.close();
            joinQuietly(reader);
        }
        if (failure != null) {
            throw failure;
        }
    }

    private static void joinQuietly(Thread thread) {
        try {
            thread.join(1000);
        } catch (InterruptedException error) {
            Thread.currentThread().interrupt();
        }
    }

    private void read() {
        try {
            while (true) {
                Message message = Message.read(connection.receive());
                switch (message.type) {
                    case Message.SHOWN:
                        shown.set(message.number);
                        break;
                    case Message.PING:
                        connection.send(Message.pong(message.number));
                        break;
                    case Message.PONG:
                        break;
                    case Message.REFUSE:
                        throw new Refusal(message.text);
                    default:
                        input.handle(message);
                }
            }
        } catch (IOException error) {
            failure = error;
            connection.close();
        }
    }

    private void send() throws IOException, InterruptedException {
        Frame frame = null;
        boolean isChanged = false;
        TileEncoder encoder = null;
        int width = 0;
        int height = 0;
        long sent = 0;
        long pinged = now();
        ArrayDeque<long[]> waiting = new ArrayDeque<>();
        while (failure == null) {
            Frame next = source.next(WAIT);
            if (next != null) {
                frame = next;
                isChanged = true;
            }
            if (now() - pinged >= PING_INTERVAL) {
                pinged = now();
                connection.send(Message.ping());
            }
            while (!waiting.isEmpty() && waiting.peek()[0] <= shown.get()) {
                encoder.deliveredIn(now() - waiting.poll()[1]);
            }
            if (frame == null || waiting.size() >= MAX_WAITING || !(isChanged || encoder.isSettling())) {
                continue;
            }
            if (encoder == null || frame.width != width || frame.height != height) {
                width = frame.width;
                height = frame.height;
                encoder = new TileEncoder(width, height, compressor);
                connection.send(Message.size(width, height));
            }
            long start = now();
            byte[] update = encoder.encode(isChanged ? frame.pixels : null, start);
            isChanged = false;
            if (update == null) {
                continue;
            }
            for (int from = 0; from < update.length; from += PART) {
                int length = Math.min(PART, update.length - from);
                connection.send(Message.part(update, from, length, from + length == update.length));
            }
            sent++;
            waiting.add(new long[] {sent, start});
        }
    }

    private static long now() {
        return System.nanoTime() / 1_000_000;
    }
}
