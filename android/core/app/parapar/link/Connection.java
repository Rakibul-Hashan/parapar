package app.parapar.link;

import java.io.BufferedInputStream;
import java.io.Closeable;
import java.io.DataInputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.SecureRandom;
import java.util.Arrays;
import javax.crypto.Cipher;
import javax.crypto.spec.IvParameterSpec;
import javax.crypto.spec.SecretKeySpec;
import org.bouncycastle.crypto.digests.Blake2sDigest;
import org.bouncycastle.math.ec.rfc7748.X25519;

/**
 * An encrypted connection to a PC: the Noise protocol with a shared key,
 * Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s. This side always opens it.
 */
public final class Connection implements Closeable {
    private static final byte[] PROTOCOL = ascii("Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s");
    private static final byte[] PROLOGUE = ascii("parapar/2");
    private static final int CONNECT_TIMEOUT = 4000;
    /** The PC pings every second. */
    private static final int TIMEOUT = 6000;
    private static final long PING_INTERVAL = 1000;
    private static final int TAG = 16;
    private static final int HASH = 32;
    /** Largest content of one message. */
    public static final int MAX_MESSAGE = 65535 - TAG;

    private final Socket socket;
    private final DataInputStream in;
    private final OutputStream out;
    private Transport sender;
    private Transport receiver;

    /** Opens a connection whose purpose is told by `tag`, still without encryption. */
    public static Connection open(InetSocketAddress address, String tag) throws IOException {
        Socket socket = new Socket();
        try {
            socket.connect(address, CONNECT_TIMEOUT);
            Connection connection = new Connection(socket);
            connection.writeFrame(ascii(tag));
            return connection;
        } catch (IOException error) {
            socket.close();
            throw error;
        }
    }

    private Connection(Socket socket) throws IOException {
        this.socket = socket;
        socket.setTcpNoDelay(true);
        socket.setSoTimeout(TIMEOUT);
        in = new DataInputStream(new BufferedInputStream(socket.getInputStream(), 1 << 16));
        out = socket.getOutputStream();
    }

    static byte[] ascii(String text) {
        return text.getBytes(StandardCharsets.US_ASCII);
    }

    /** One write per frame, so that each one leaves in a single packet. */
    void writeFrame(byte[] data) throws IOException {
        byte[] packet = new byte[data.length + 2];
        packet[0] = (byte) (data.length >> 8);
        packet[1] = (byte) data.length;
        System.arraycopy(data, 0, packet, 2, data.length);
        out.write(packet);
    }

    byte[] readFrame() throws IOException {
        byte[] data = new byte[in.readUnsignedShort()];
        in.readFully(data);
        return data;
    }

    /** Proves that both sides know `key` and agrees on fresh keys for this connection. */
    public void secure(byte[] key) throws IOException {
        try {
            Handshake handshake = new Handshake(key);
            byte[] secret = new byte[32];
            new SecureRandom().nextBytes(secret);
            byte[] own = new byte[32];
            X25519.generatePublicKey(secret, 0, own, 0);
            handshake.addKey(own);
            byte[] sealed = handshake.seal();
            byte[] first = Arrays.copyOf(own, own.length + sealed.length);
            System.arraycopy(sealed, 0, first, own.length, sealed.length);
            writeFrame(first);

            byte[] answer = readFrame();
            if (answer.length != 32 + TAG) {
                throw new IOException("unexpected answer");
            }
            byte[] theirs = Arrays.copyOf(answer, 32);
            handshake.addKey(theirs);
            byte[] shared = new byte[32];
            if (!X25519.calculateAgreement(secret, 0, theirs, 0, shared, 0)) {
                throw new IOException("invalid key");
            }
            handshake.mixKey(shared);
            handshake.open(Arrays.copyOfRange(answer, 32, answer.length));
            byte[][] keys = handshake.split();
            sender = new Transport(keys[0]);
            receiver = new Transport(keys[1]);
        } catch (GeneralSecurityException error) {
            throw new IOException("the keys do not match", error);
        }
    }

    /** Can be called from any thread. */
    public void send(byte[] message) throws IOException {
        synchronized (out) {
            try {
                writeFrame(sender.seal(message));
            } catch (GeneralSecurityException error) {
                throw new IOException("encryption failed", error);
            }
        }
    }

    /**
     * Tells the PC every second that this side is there, until the connection
     * is closed. It has a thread of its own, because a slow phone can need
     * seconds for a large picture, and the PC gives up after a few.
     */
    public void keepAlive() {
        Thread thread = new Thread("parapar-ping") {
            @Override
            public void run() {
                try {
                    while (true) {
                        send(Message.ping());
                        Thread.sleep(PING_INTERVAL);
                    }
                } catch (IOException | InterruptedException error) {
                    // The connection has ended, which the thread that receives reports.
                }
            }
        };
        thread.setDaemon(true);
        thread.start();
    }

    /** Only from one thread at a time. */
    public byte[] receive() throws IOException {
        try {
            return receiver.open(readFrame());
        } catch (GeneralSecurityException error) {
            throw new IOException("damaged message", error);
        }
    }

    @Override
    public void close() {
        try {
            socket.close();
        } catch (IOException ignored) {
            // It is gone either way.
        }
    }

    /** Encrypts with a counter, which must never repeat for the same key. */
    private static final class Transport {
        private final SecretKeySpec key;
        private final Cipher cipher;
        private long count;

        Transport(byte[] key) throws GeneralSecurityException {
            this.key = new SecretKeySpec(key, "ChaCha20");
            this.cipher = Cipher.getInstance("ChaCha20-Poly1305");
        }

        private byte[] run(int mode, byte[] data, byte[] associated) throws GeneralSecurityException {
            byte[] nonce = new byte[12];
            for (int i = 0; i < 8; i++) {
                nonce[4 + i] = (byte) (count >>> 8 * i);
            }
            count++;
            cipher.init(mode, key, new IvParameterSpec(nonce));
            cipher.updateAAD(associated);
            return cipher.doFinal(data);
        }

        byte[] seal(byte[] data) throws GeneralSecurityException {
            return run(Cipher.ENCRYPT_MODE, data, new byte[0]);
        }

        byte[] open(byte[] data) throws GeneralSecurityException {
            return run(Cipher.DECRYPT_MODE, data, new byte[0]);
        }
    }

    /** The "symmetric state" of the Noise specification. */
    private static final class Handshake {
        private byte[] hash;
        private byte[] chain;
        private Transport transport;

        Handshake(byte[] key) throws GeneralSecurityException {
            hash = blake(PROTOCOL);
            chain = hash;
            mixHash(PROLOGUE);
            byte[][] parts = derive(chain, key, 3);
            chain = parts[0];
            mixHash(parts[1]);
            transport = new Transport(parts[2]);
        }

        void addKey(byte[] key) throws GeneralSecurityException {
            mixHash(key);
            mixKey(key);
        }

        void mixKey(byte[] input) throws GeneralSecurityException {
            byte[][] parts = derive(chain, input, 2);
            chain = parts[0];
            transport = new Transport(parts[1]);
        }

        private void mixHash(byte[] data) {
            hash = blake(hash, data);
        }

        /** Seals nothing, which proves the key to the other side. */
        byte[] seal() throws GeneralSecurityException {
            byte[] sealed = transport.run(Cipher.ENCRYPT_MODE, new byte[0], hash);
            mixHash(sealed);
            return sealed;
        }

        void open(byte[] sealed) throws GeneralSecurityException {
            transport.run(Cipher.DECRYPT_MODE, sealed, hash);
            mixHash(sealed);
        }

        byte[][] split() {
            return derive(chain, new byte[0], 2);
        }
    }

    private static byte[] blake(byte[]... parts) {
        Blake2sDigest digest = new Blake2sDigest(HASH * 8);
        for (byte[] part : parts) {
            digest.update(part, 0, part.length);
        }
        byte[] result = new byte[HASH];
        digest.doFinal(result, 0);
        return result;
    }

    private static byte[] authenticate(byte[] key, byte[]... parts) {
        byte[] inner = new byte[64];
        byte[] outer = new byte[64];
        for (int i = 0; i < 64; i++) {
            byte value = i < key.length ? key[i] : 0;
            inner[i] = (byte) (value ^ 0x36);
            outer[i] = (byte) (value ^ 0x5C);
        }
        byte[][] all = new byte[parts.length + 1][];
        all[0] = inner;
        System.arraycopy(parts, 0, all, 1, parts.length);
        return blake(outer, blake(all));
    }

    /** HKDF as the Noise specification defines it. */
    private static byte[][] derive(byte[] chain, byte[] input, int count) {
        byte[] secret = authenticate(chain, input);
        byte[][] keys = new byte[count][];
        byte[] previous = new byte[0];
        for (int i = 0; i < count; i++) {
            previous = authenticate(secret, previous, new byte[] {(byte) (i + 1)});
            keys[i] = previous;
        }
        return keys;
    }
}
