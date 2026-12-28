package app.parapar.link;

import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.Arrays;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * A PC asks this phone to open its usual connection. Both sides prove that they
 * know the key of the group; nothing else travels here. See `knock.rs`.
 */
public final class Knock {
    /** The port on which a phone waits. */
    public static final int PORT = 47811;

    public static final int OPENING = 0;
    public static final int OTHER_PHONE = 1;
    public static final int BUSY = 2;

    private static final int TIMEOUT = 5000;
    private static final int RANDOM = 32;
    private static final int PROOF = 32;
    /** Random bytes, the id of the phone and the port of the PC. Its name follows. */
    private static final int FIXED = RANDOM + 8 + 2;
    private static final int MAX_NAME = 240;

    public interface Door {
        /** Called for a PC that has proved itself. Returns OPENING or BUSY. */
        int open(String name, String host, int port);
    }

    private Knock() {}

    /** Answers one PC. Whoever does not know `key` gets no answer. */
    public static void answer(Socket socket, byte[] key, long id, Door door) throws IOException {
        socket.setSoTimeout(TIMEOUT);
        socket.setTcpNoDelay(true);
        byte[] challenge = new byte[RANDOM];
        new SecureRandom().nextBytes(challenge);
        write(socket, challenge);

        DataInputStream in = new DataInputStream(socket.getInputStream());
        int length = in.readUnsignedShort();
        if (length < PROOF + FIXED || length > PROOF + FIXED + MAX_NAME) {
            throw new IOException("unexpected request");
        }
        byte[] proof = new byte[PROOF];
        in.readFully(proof);
        byte[] body = new byte[length - PROOF];
        in.readFully(body);
        if (!MessageDigest.isEqual(proof, prove(key, "parapar knock", challenge, body))) {
            throw new IOException("the keys do not match");
        }
        byte[] wanted = Arrays.copyOfRange(body, RANDOM, RANDOM + 8);
        int status = OTHER_PHONE;
        if (Arrays.equals(wanted, Pairing.littleEndian(id))) {
            int port = body[FIXED - 2] & 0xFF | (body[FIXED - 1] & 0xFF) << 8;
            String name = new String(body, FIXED, body.length - FIXED, StandardCharsets.UTF_8)
                    .replaceAll("\\p{Cntrl}", "");
            status = door.open(name, socket.getInetAddress().getHostAddress(), port);
        }
        byte[] answer = {(byte) status};
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(answer);
        out.write(prove(key, "parapar knock answer", Arrays.copyOf(body, RANDOM), answer));
        write(socket, out.toByteArray());
    }

    private static void write(Socket socket, byte[] data) throws IOException {
        byte[] packet = new byte[data.length + 2];
        packet[0] = (byte) (data.length >> 8);
        packet[1] = (byte) data.length;
        System.arraycopy(data, 0, packet, 2, data.length);
        socket.getOutputStream().write(packet);
    }

    private static byte[] prove(byte[] key, String purpose, byte[] random, byte[] content) throws IOException {
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(key, "HmacSHA256"));
            mac.update(Connection.ascii(purpose));
            mac.update(random);
            return mac.doFinal(content);
        } catch (GeneralSecurityException error) {
            throw new IOException(error);
        }
    }
}
