package app.parapar;

import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;
import app.parapar.link.Composition;

/**
 * Sends what the on-screen keyboard writes to the PC.
 *
 * Keyboards may change the word that is being written until it is finished, for
 * example in Bengali. The PC gets each change at once, as Backspace and new text.
 */
final class Typing extends BaseInputConnection {
    private final RemoteView view;
    private final Composition composition = new Composition();

    Typing(RemoteView view) {
        super(view, false);
        this.view = view;
    }

    private void change(CharSequence text) {
        int deleted = composition.replace(text.toString());
        for (int i = 0; i < deleted; i++) {
            view.press(RemoteView.BACKSPACE);
        }
        view.type(composition.added());
    }

    @Override
    public boolean setComposingText(CharSequence text, int cursor) {
        change(text);
        return true;
    }

    @Override
    public boolean commitText(CharSequence text, int cursor) {
        change(text);
        composition.finish();
        return true;
    }

    @Override
    public boolean finishComposingText() {
        composition.finish();
        return true;
    }

    @Override
    public boolean deleteSurroundingText(int before, int after) {
        composition.finish();
        for (int i = 0; i < before; i++) {
            view.press(RemoteView.BACKSPACE);
        }
        return true;
    }

    @Override
    public boolean deleteSurroundingTextInCodePoints(int before, int after) {
        return deleteSurroundingText(before, after);
    }

    @Override
    public boolean sendKeyEvent(KeyEvent event) {
        composition.finish();
        if (event.getAction() == KeyEvent.ACTION_DOWN) {
            view.onKeyDown(event.getKeyCode(), event);
        }
        return true;
    }
}
