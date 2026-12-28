package app.parapar.link;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import org.bouncycastle.math.ec.rfc8032.Ed25519;

/** The list of the files of a release. Its first line is the signature of everything after it. */
public final class SignedList {
    private SignedList() {}

    /** Returns the text of the list, if it was signed with the secret half of `publicKey`. */
    public static String open(byte[] list, byte[] publicKey) throws IOException {
        int end = 0;
        while (end < list.length && list[end] != '\n') {
            end++;
        }
        if (end == list.length || publicKey.length != Ed25519.PUBLIC_KEY_SIZE) {
            throw new IOException("damaged list");
        }
        byte[] signature = bytes(new String(list, 0, end, StandardCharsets.US_ASCII));
        byte[] content = Arrays.copyOfRange(list, end + 1, list.length);
        if (signature.length != Ed25519.SIGNATURE_SIZE
                || !Ed25519.verify(signature, 0, publicKey, 0, content, 0, content.length)) {
            throw new IOException("wrong signature");
        }
        return new String(content, StandardCharsets.UTF_8);
    }

    /** Reads hexadecimal digits. */
    public static byte[] bytes(String text) throws IOException {
        if (text.length() % 2 != 0) {
            throw new IOException("incomplete number");
        }
        byte[] bytes = new byte[text.length() / 2];
        for (int i = 0; i < bytes.length; i++) {
            int high = Character.digit(text.charAt(i * 2), 16);
            int low = Character.digit(text.charAt(i * 2 + 1), 16);
            if (high < 0 || low < 0) {
                throw new IOException("not a number");
            }
            bytes[i] = (byte) (high << 4 | low);
        }
        return bytes;
    }
}
