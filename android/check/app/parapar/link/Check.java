package app.parapar.link;

import java.awt.image.BufferedImage;
import java.io.BufferedReader;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.UncheckedIOException;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import javax.imageio.IIOImage;
import javax.imageio.ImageIO;
import javax.imageio.ImageWriteParam;
import javax.imageio.ImageWriter;

/**
 * Plays the phone for the test `the_android_code_works_with_this_engine` in
 * `tests/link.rs`. It runs on a normal Java, without Android.
 *
 * Arguments: the port of the PC. Commands come from the standard input.
 */
public final class Check {
    private static final long ID = 0xFEDCBA9876543210L;
    private static final int WIDTH = 300;
    private static final int HEIGHT = 500;

    private static byte[] key;
    private static Connection connection;

    private Check() {}

    public static void main(String[] arguments) throws Exception {
        checkComposition();
        InetSocketAddress address = new InetSocketAddress("127.0.0.1", Integer.parseInt(arguments[0]));
        BufferedReader commands = new BufferedReader(new InputStreamReader(System.in));
        Pairing pairing = null;
        for (String line = commands.readLine(); line != null; line = commands.readLine()) {
            String[] words = line.split(" ");
            switch (words[0]) {
                case "pair":
                    pairing = Pairing.start(address, ID, "Pixel");
                    say("name " + pairing.name);
                    break;
                case "pin":
                    try {
                        key = pairing.finish(words[1]);
                        say("paired");
                    } catch (IOException error) {
                        say("refused");
                    }
                    break;
                case "show":
                    start(address, () -> new ScreenSender(connection, new Colors(), Check::jpeg, Check::input)
                            .run(ID, "Pixel"));
                    break;
                case "wait":
                    waitForPc(address, words[1].equals("busy"));
                    break;
                case "control":
                    start(address, () -> ScreenReceiver.run(connection, ID, "Pixel", new Screen()));
                    break;
                case "input":
                    connection.send(Message.move(12, 34));
                    connection.send(Message.button(Message.LEFT, true));
                    connection.send(Message.text("বাংলা ok"));
                    connection.send(Message.key(30, false, 0x41, true));
                    break;
                default:
                    connection.close();
            }
        }
    }

    /** Replays changes of a word the way a PC would apply them. */
    private static void checkComposition() {
        Composition composition = new Composition();
        StringBuilder typed = new StringBuilder();
        for (String word : new String[] {"k", "ক", "কি", "কী", "", "a😀", "a😃", "a😃b"}) {
            for (int deleted = composition.replace(word); deleted > 0; deleted--) {
                typed.setLength(typed.offsetByCodePoints(typed.length(), -1));
            }
            typed.append(composition.added());
            if (!typed.toString().equals(word)) {
                throw new AssertionError(word + " became " + typed);
            }
        }
        composition.finish();
        if (composition.replace("next") != 0) {
            throw new AssertionError("a finished word was changed");
        }
    }

    private static synchronized void say(String text) {
        byte[] line = (text + "\n").getBytes(StandardCharsets.UTF_8);
        System.out.write(line, 0, line.length);
        System.out.flush();
    }

    private interface Session {
        void run() throws IOException;
    }

    private static void start(InetSocketAddress address, Session session) throws IOException {
        connection = Connection.open(address, "PHONE");
        connection.secure(key);
        new Thread(() -> {
            try {
                session.run();
            } catch (IOException error) {
                say("ended " + (error instanceof Refusal ? error.getMessage() : "without a reason"));
            }
        }).start();
    }

    /** Waits for the PC and tells it where. */
    private static void waitForPc(InetSocketAddress address, boolean isBusy) throws IOException {
        ServerSocket server = new ServerSocket(0);
        try (Connection tell = Connection.open(address, "PHONE")) {
            tell.secure(key);
            tell.send(Message.waits(ID, "Pixel", server.getLocalPort()));
            Refusal.expectAcceptance(tell);
        }
        say("waiting " + server.getLocalPort());
        new Thread(() -> {
            while (true) {
                try (Socket caller = server.accept()) {
                    Knock.answer(caller, key, ID, (name, host, port) -> {
                        say("opened by " + name + " " + host + " " + (port == address.getPort()));
                        return isBusy ? Knock.BUSY : Knock.OPENING;
                    });
                } catch (IOException error) {
                    say("refused " + error.getMessage());
                }
            }
        }).start();
    }

    private static void input(Message message) {
        say("input " + message.type + " " + message.x + " " + message.y + " " + message.flag + " " + message.text);
    }

    /** A red picture first, and a blue lower half soon after. */
    private static final class Colors implements ScreenSender.Source {
        private int count;

        @Override
        public ScreenSender.Frame next(long wait) throws InterruptedException {
            Thread.sleep(wait);
            count++;
            if (count != 1 && count != 20) {
                return null;
            }
            int[] pixels = new int[WIDTH * HEIGHT];
            Arrays.fill(pixels, 0xFF0000FF);
            if (count == 20) {
                Arrays.fill(pixels, WIDTH * HEIGHT / 2, pixels.length, 0xFFFF0000);
            }
            return new ScreenSender.Frame(WIDTH, HEIGHT, pixels);
        }
    }

    private static byte[] jpeg(int[] pixels, int width, int height, int quality) {
        try {
            BufferedImage image = new BufferedImage(width, height, BufferedImage.TYPE_INT_RGB);
            image.setRGB(0, 0, width, height, pixels, 0, width);
            ImageWriter writer = ImageIO.getImageWritersByFormatName("jpeg").next();
            ImageWriteParam options = writer.getDefaultWriteParam();
            options.setCompressionMode(ImageWriteParam.MODE_EXPLICIT);
            options.setCompressionQuality(quality / 100f);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            writer.setOutput(ImageIO.createImageOutputStream(out));
            writer.write(null, new IIOImage(image, null, null), options);
            ((javax.imageio.stream.ImageOutputStream) writer.getOutput()).flush();
            writer.dispose();
            return out.toByteArray();
        } catch (IOException error) {
            throw new UncheckedIOException(error);
        }
    }

    private static final class Screen implements ScreenReceiver.Display {
        private int[] size;
        private boolean isPictureSeen;
        private boolean isPointerSeen;

        @Override
        public void resize(int width, int height) {
            size = new int[] {width, height};
        }

        @Override
        public void draw(int x, int y, int width, int height, byte[] jpeg) throws IOException {
            BufferedImage image = ImageIO.read(new ByteArrayInputStream(jpeg));
            if (image.getWidth() != width || image.getHeight() != height) {
                throw new IOException("wrong size");
            }
            // The test picture gets brighter from black.
            if (!isPictureSeen && (image.getRGB(9, 9) & 0xFF) > 9) {
                isPictureSeen = true;
                say("picture " + size[0] + "x" + size[1]);
            }
        }

        @Override
        public void finish() {}

        @Override
        public void movePointer(boolean isVisible, int x, int y) {}

        @Override
        public void changePointer(int width, int height, int[] pixels) {
            if (isPointerSeen) {
                return;
            }
            isPointerSeen = true;
            say("pointer " + width + "x" + height + " " + Integer.toHexString(pixels[1]));
        }
    }
}
