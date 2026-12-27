package app.parapar.link;

import java.io.Closeable;
import java.io.IOException;
import java.net.InetSocketAddress;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;

/** Joins the group of a PC with the PIN that the PC shows. */
public final class Pairing implements Closeable {
    private static final int VERSION = 2;

    private final Connection connection;
    private final byte[] ownId;
    private final byte[] theirId;
    /** The name of the PC. */
    public final String name;

    /** Makes the PC show a PIN. */
    public static Pairing start(InetSocketAddress address, long id, String name) throws IOException {
        Connection connection = Connection.open(address, "PAIR");
        try {
            return new Pairing(connection, id, name);
        } catch (IOException error) {
            connection.close();
            throw error;
        }
    }

    private Pairing(Connection connection, long id, String ownName) throws IOException {
        this.connection = connection;
        // No companions, so the phone always joins the group of the PC.
        connection.writeFrame(new Wire.Writer().number(VERSION).number(id).text(ownName).number(0).done());
        Wire.Reader them = new Wire.Reader(connection.readFrame());
        if (them.number() != VERSION) {
            throw new IOException("The PC has a different version of Parapar.");
        }
        ownId = littleEndian(id);
        theirId = littleEndian(them.number());
        name = them.text();
    }

    /** Returns the key of the group. The PC accepts one attempt per PIN. */
    public byte[] finish(String pin) throws IOException {
        try {
            Spake2 exchange = new Spake2(pin);
            connection.writeFrame(exchange.message());
            byte[] shared = exchange.finish(connection.readFrame(), ownId, theirId);
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            digest.update(Connection.ascii("parapar pin"));
            connection.secure(digest.digest(shared));
            Message grant = Message.read(connection.receive());
            if (grant.type != Message.GRANT) {
                throw new IOException("unexpected answer");
            }
            connection.send(Message.pong(0));
            return grant.data;
        } catch (GeneralSecurityException error) {
            throw new IOException("encryption is not available", error);
        } finally {
            connection.close();
        }
    }

    @Override
    public void close() {
        connection.close();
    }

    static byte[] littleEndian(long value) {
        byte[] data = new byte[8];
        for (int i = 0; i < 8; i++) {
            data[i] = (byte) (value >>> 8 * i);
        }
        return data;
    }
}
