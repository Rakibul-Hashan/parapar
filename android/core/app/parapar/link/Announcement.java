package app.parapar.link;

import java.io.IOException;
import java.net.DatagramPacket;
import java.net.InetSocketAddress;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.util.Arrays;

/** What every PC with Parapar tells its network every two seconds. */
public final class Announcement {
    public static final int PORT = 47810;
    private static final byte[] PREFIX = Connection.ascii("PARAPAR2");

    public final long id;
    public final String name;
    public final InetSocketAddress address;
    private final byte[] group;

    private Announcement(long id, String name, InetSocketAddress address, byte[] group) {
        this.id = id;
        this.name = name;
        this.address = address;
        this.group = group;
    }

    /** Null if the packet is something else. */
    public static Announcement read(DatagramPacket packet) {
        byte[] data = Arrays.copyOf(packet.getData(), packet.getLength());
        if (data.length < PREFIX.length || !Arrays.equals(Arrays.copyOf(data, PREFIX.length), PREFIX)) {
            return null;
        }
        try {
            Wire.Reader in = new Wire.Reader(data, PREFIX.length);
            long id = in.number();
            String name = in.text().replaceAll("\\p{Cntrl}", "");
            int port = in.number(65535);
            return new Announcement(id, name, new InetSocketAddress(packet.getAddress(), port), in.raw(8));
        } catch (IOException error) {
            return null;
        }
    }

    /** Only a hint. The connection is what proves it. */
    public boolean isInGroup(byte[] key) {
        if (key == null) {
            return false;
        }
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            digest.update(Connection.ascii("parapar group tag"));
            digest.update(key);
            byte[] tag = Arrays.copyOf(digest.digest(Pairing.littleEndian(id)), 8);
            return Arrays.equals(tag, group);
        } catch (GeneralSecurityException error) {
            return false;
        }
    }
}
