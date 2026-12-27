package app.parapar.link;

import java.io.IOException;
import java.math.BigInteger;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.Arrays;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * Turns a PIN into a strong key without giving a listener anything to guess
 * the PIN with (SPAKE2 on the curve Ed25519, the side that asks for the PIN).
 *
 * The arithmetic is not constant-time. That is acceptable here because both
 * secrets, the PIN and the random number, are used for one attempt only.
 */
final class Spake2 {
    private static final BigInteger TWO = BigInteger.valueOf(2);
    /** The field of the curve. */
    private static final BigInteger P = TWO.pow(255).subtract(BigInteger.valueOf(19));
    /** The number of points that the base point generates. */
    private static final BigInteger ORDER =
            TWO.pow(252).add(new BigInteger("27742317777372353535851937790883648493"));
    private static final BigInteger D =
            BigInteger.valueOf(-121665).multiply(BigInteger.valueOf(121666).modInverse(P)).mod(P);
    private static final BigInteger ROOT_OF_MINUS_ONE = TWO.modPow(P.subtract(BigInteger.ONE).shiftRight(2), P);
    private static final Point BASE =
            decode("5866666666666666666666666666666666666666666666666666666666666666");
    private static final Point M = decode("15cfd18e385952982b6a8f8c7854963b58e34388c8e6dae891db756481a02312");
    private static final Point N = decode("f04f2e7eb734b2a8f8b472eaf9c3c632576ac64aea650b496a8a20ff00e583c3");

    private final byte[] pin;
    private final BigInteger blinding;
    private final BigInteger secret;
    private final byte[] sent;

    Spake2(String pin) throws GeneralSecurityException {
        this.pin = Connection.ascii(pin);
        blinding = scalar(this.pin);
        byte[] random = new byte[64];
        new SecureRandom().nextBytes(random);
        secret = new BigInteger(1, random).mod(ORDER);
        sent = BASE.times(secret).plus(M.times(blinding)).encode();
    }

    /** What the other side needs. */
    byte[] message() {
        byte[] message = new byte[33];
        message[0] = 'A';
        System.arraycopy(sent, 0, message, 1, 32);
        return message;
    }

    /** The key, which is the same on both sides only if the PIN was. */
    byte[] finish(byte[] answer, byte[] ownId, byte[] theirId) throws IOException, GeneralSecurityException {
        if (answer.length != 33 || answer[0] != 'B') {
            throw new IOException("unexpected answer");
        }
        byte[] received = Arrays.copyOfRange(answer, 1, 33);
        Point point = decode(received);
        if (point == null) {
            throw new IOException("unexpected answer");
        }
        Point shared = point.plus(N.times(ORDER.subtract(blinding))).times(secret);
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        byte[][] transcript = {
            digest.digest(pin), digest.digest(ownId), digest.digest(theirId), sent, received, shared.encode()
        };
        for (byte[] part : transcript) {
            digest.update(part);
        }
        return digest.digest();
    }

    private static BigInteger scalar(byte[] pin) throws GeneralSecurityException {
        byte[] key = mac(new byte[32], pin);
        byte[] info = Connection.ascii("SPAKE2 pw");
        byte[] first = mac(key, info, new byte[] {1});
        byte[] second = mac(key, first, info, new byte[] {2});
        byte[] all = Arrays.copyOf(first, 48);
        System.arraycopy(second, 0, all, 32, 16);
        return new BigInteger(1, all).mod(ORDER);
    }

    private static byte[] mac(byte[] key, byte[]... parts) throws GeneralSecurityException {
        Mac mac = Mac.getInstance("HmacSHA256");
        mac.init(new SecretKeySpec(key, "HmacSHA256"));
        for (byte[] part : parts) {
            mac.update(part);
        }
        return mac.doFinal();
    }

    private static Point decode(String hex) {
        byte[] data = new byte[32];
        for (int i = 0; i < 32; i++) {
            data[i] = (byte) Integer.parseInt(hex.substring(2 * i, 2 * i + 2), 16);
        }
        return decode(data);
    }

    /** Null if it is not a point of the curve. */
    private static Point decode(byte[] data) {
        byte[] reversed = reverse(data);
        boolean isOdd = (reversed[0] & 0x80) != 0;
        reversed[0] &= 0x7F;
        BigInteger y = new BigInteger(1, reversed).mod(P);
        BigInteger square = y.multiply(y).mod(P);
        BigInteger wanted = square.subtract(BigInteger.ONE)
                .multiply(D.multiply(square).add(BigInteger.ONE).modInverse(P)).mod(P);
        BigInteger x = wanted.modPow(P.add(BigInteger.valueOf(3)).shiftRight(3), P);
        if (!x.multiply(x).mod(P).equals(wanted)) {
            x = x.multiply(ROOT_OF_MINUS_ONE).mod(P);
        }
        if (!x.multiply(x).mod(P).equals(wanted)) {
            return null;
        }
        if (x.testBit(0) != isOdd) {
            x = P.subtract(x).mod(P);
        }
        return new Point(x, y, BigInteger.ONE, x.multiply(y).mod(P));
    }

    private static byte[] reverse(byte[] data) {
        byte[] reversed = new byte[data.length];
        for (int i = 0; i < data.length; i++) {
            reversed[i] = data[data.length - 1 - i];
        }
        return reversed;
    }

    /** Extended coordinates: x = X/Z, y = Y/Z, xy = T/Z. */
    private static final class Point {
        final BigInteger x;
        final BigInteger y;
        final BigInteger z;
        final BigInteger t;

        Point(BigInteger x, BigInteger y, BigInteger z, BigInteger t) {
            this.x = x;
            this.y = y;
            this.z = z;
            this.t = t;
        }

        /** Works for equal points as well (RFC 8032, section 5.1.4). */
        Point plus(Point other) {
            BigInteger a = y.subtract(x).multiply(other.y.subtract(other.x)).mod(P);
            BigInteger b = y.add(x).multiply(other.y.add(other.x)).mod(P);
            BigInteger c = t.multiply(TWO).multiply(D).multiply(other.t).mod(P);
            BigInteger d = z.multiply(TWO).multiply(other.z).mod(P);
            BigInteger e = b.subtract(a);
            BigInteger f = d.subtract(c);
            BigInteger g = d.add(c);
            BigInteger h = b.add(a);
            return new Point(e.multiply(f).mod(P), g.multiply(h).mod(P), f.multiply(g).mod(P), e.multiply(h).mod(P));
        }

        Point times(BigInteger factor) {
            Point result = new Point(BigInteger.ZERO, BigInteger.ONE, BigInteger.ONE, BigInteger.ZERO);
            for (int bit = factor.bitLength() - 1; bit >= 0; bit--) {
                result = result.plus(result);
                if (factor.testBit(bit)) {
                    result = result.plus(this);
                }
            }
            return result;
        }

        byte[] encode() {
            BigInteger inverse = z.modInverse(P);
            BigInteger ownX = x.multiply(inverse).mod(P);
            byte[] number = y.multiply(inverse).mod(P).toByteArray();
            byte[] data = new byte[32];
            // The number can be shorter, or have an extra zero in front.
            for (int i = 0; i < Math.min(32, number.length); i++) {
                data[i] = number[number.length - 1 - i];
            }
            if (ownX.testBit(0)) {
                data[31] |= (byte) 0x80;
            }
            return data;
        }
    }
}
