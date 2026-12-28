package app.parapar.link;

import java.io.IOException;

/** The PC ended the connection and said why. */
public final class Refusal extends IOException {
    private static final long serialVersionUID = 1;

    Refusal(String reason) {
        super(reason);
    }

    public static void expectAcceptance(Connection connection) throws IOException {
        Message answer = Message.read(connection.receive());
        if (answer.type == Message.REFUSE) {
            throw new Refusal(answer.text);
        }
        if (answer.type != Message.ACCEPT) {
            throw new IOException("unexpected answer");
        }
    }
}
