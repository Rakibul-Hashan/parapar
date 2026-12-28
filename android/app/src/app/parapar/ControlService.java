package app.parapar;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.InputMethod;
import android.annotation.TargetApi;
import android.app.KeyguardManager;
import android.os.Build;
import android.os.Bundle;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.inputmethod.EditorInfo;
import app.parapar.link.Knock;
import app.parapar.link.Message;

/** Does on this phone what the user does in the window on the PC. */
public final class ControlService extends AccessibilityService {
    private static final int VK_BACK = 0x08;
    private static final int VK_RETURN = 0x0D;
    /** Windows codes of the keys that the PC sends, and what they are on Android. */
    private static final int[][] KEYS = {
        {VK_BACK, KeyEvent.KEYCODE_DEL},
        {0x09, KeyEvent.KEYCODE_TAB},
        {VK_RETURN, KeyEvent.KEYCODE_ENTER},
        {0x23, KeyEvent.KEYCODE_MOVE_END},
        {0x24, KeyEvent.KEYCODE_MOVE_HOME},
        {0x25, KeyEvent.KEYCODE_DPAD_LEFT},
        {0x26, KeyEvent.KEYCODE_DPAD_UP},
        {0x27, KeyEvent.KEYCODE_DPAD_RIGHT},
        {0x28, KeyEvent.KEYCODE_DPAD_DOWN},
        {0x2E, KeyEvent.KEYCODE_FORWARD_DEL},
    };

    private static ControlService current;

    private Gestures gestures;
    /** Null before Android 11, which cannot show the lock screen to a PC. */
    private Waiting waiting;

    /** Null while the user has not turned the service on. Main thread only. */
    static ControlService current() {
        return current;
    }

    @Override
    protected void onServiceConnected() {
        gestures = new Gestures(this);
        current = this;
        if (Build.VERSION.SDK_INT >= 30) {
            waiting = new Waiting(this);
            waiting.update();
        }
    }

    @Override
    public void onDestroy() {
        if (waiting != null) {
            waiting.stop();
        }
        if (RemoteSession.current() != null) {
            RemoteSession.current().end(null);
        }
        current = null;
        super.onDestroy();
    }

    @Override
    public void onAccessibilityEvent(AccessibilityEvent event) {
        // Only input goes through this service. It does not look at what happens.
    }

    @Override
    public void onInterrupt() {
        // There is no feedback to interrupt.
    }

    /** Lets the PCs open this phone from now on, or not any more. Tells them, too. */
    void setOpensFromPcs(boolean opens) {
        new Store(this).setOpensFromPcs(opens);
        waiting.update();
        Waiting.tellPcs(this, opens ? Knock.PORT : 0);
    }

    /** After the group of PCs has changed. */
    void updateWaiting() {
        if (waiting != null) {
            waiting.update();
        }
    }

    /** Again, because notifications were not allowed before. */
    void showWaiting() {
        if (waiting != null) {
            waiting.showNotification();
        }
    }

    /** Positions are in pixels of this screen. */
    void handle(Message message) {
        switch (message.type) {
            case Message.MOVE:
                gestures.move(message.x, message.y);
                break;
            case Message.BUTTON:
                if (message.x == Message.LEFT) {
                    gestures.press(message.flag);
                }
                break;
            case Message.WHEEL:
                gestures.scroll(message.x, message.y);
                break;
            case Message.TEXT:
                type(message.text);
                break;
            case Message.KEY:
                if (message.flag) {
                    pressKey(message.x);
                }
                break;
            case Message.PHONE_BUTTON:
                performGlobalAction(message.x == Message.BACK ? GLOBAL_ACTION_BACK
                        : message.x == Message.HOME ? GLOBAL_ACTION_HOME : GLOBAL_ACTION_RECENTS);
                break;
            default:
                break;
        }
    }

    /** Lifts the finger if the connection ended in the middle of a touch. */
    void release() {
        gestures.press(false);
    }


    // ----- Typing -----

    private void type(String text) {
        if (isOnLockScreen() && typeOnKeypad(text)) {
            return;
        }
        if (Build.VERSION.SDK_INT >= 33 && typeAsKeyboard(text)) {
            return;
        }
        replaceSelection(text, 0);
    }

    boolean isOnLockScreen() {
        return getSystemService(KeyguardManager.class).isKeyguardLocked();
    }

    /**
     * Presses the digits of the lock screen, which Android can hide from the
     * picture. False if there is no keypad, for example because it asks for a password.
     */
    private boolean typeOnKeypad(String digits) {
        AccessibilityNodeInfo root = getRootInActiveWindow();
        if (root == null || !digits.matches("[0-9]+")) {
            return false;
        }
        for (char digit : digits.toCharArray()) {
            AccessibilityNodeInfo key = findKey(root, String.valueOf(digit));
            if (key == null) {
                return false;
            }
            key.performAction(AccessibilityNodeInfo.ACTION_CLICK);
        }
        return true;
    }

    /** The two other keys. Their names are those of Android itself; some makers use others. */
    private boolean pressOnKeypad(int windowsCode) {
        String name = windowsCode == VK_RETURN ? "key_enter" : windowsCode == VK_BACK ? "delete_button" : null;
        AccessibilityNodeInfo root = name == null ? null : getRootInActiveWindow();
        if (root == null) {
            return false;
        }
        for (AccessibilityNodeInfo key : root.findAccessibilityNodeInfosByViewId("com.android.systemui:id/" + name)) {
            if (key.performAction(AccessibilityNodeInfo.ACTION_CLICK)) {
                return true;
            }
        }
        return false;
    }

    private static AccessibilityNodeInfo findKey(AccessibilityNodeInfo node, String digit) {
        if (node.isClickable() && (isLabel(node.getText(), digit) || isLabel(node.getContentDescription(), digit))) {
            return node;
        }
        for (int i = 0; i < node.getChildCount(); i++) {
            AccessibilityNodeInfo child = node.getChild(i);
            AccessibilityNodeInfo found = child == null ? null : findKey(child, digit);
            if (found != null) {
                return found;
            }
        }
        return null;
    }

    private static boolean isLabel(CharSequence label, String digit) {
        return label != null && label.toString().equals(digit);
    }

    private void pressKey(int windowsCode) {
        if (isOnLockScreen() && pressOnKeypad(windowsCode)) {
            return;
        }
        for (int[] key : KEYS) {
            if (key[0] != windowsCode) {
                continue;
            }
            if (Build.VERSION.SDK_INT >= 33 && pressAsKeyboard(key[1])) {
                return;
            }
            if (key[1] == KeyEvent.KEYCODE_DEL) {
                replaceSelection("", 1);
            } else if (key[1] == KeyEvent.KEYCODE_ENTER) {
                pressEnter();
            }
            return;
        }
    }

    /** Android 13 lets a service type like a second keyboard. False if no text field is in use. */
    @TargetApi(33)
    private boolean typeAsKeyboard(String text) {
        InputMethod method = getInputMethod();
        InputMethod.AccessibilityInputConnection field = method == null ? null : method.getCurrentInputConnection();
        if (field == null) {
            return false;
        }
        field.commitText(text, 1, null);
        return true;
    }

    @TargetApi(33)
    private boolean pressAsKeyboard(int code) {
        InputMethod method = getInputMethod();
        InputMethod.AccessibilityInputConnection field = method == null ? null : method.getCurrentInputConnection();
        if (field == null) {
            return false;
        }
        EditorInfo editor = method.getCurrentInputEditorInfo();
        if (code == KeyEvent.KEYCODE_ENTER && editor != null) {
            int action = editor.imeOptions & EditorInfo.IME_MASK_ACTION;
            boolean isLine = (editor.imeOptions & EditorInfo.IME_FLAG_NO_ENTER_ACTION) != 0;
            if (!isLine && action != EditorInfo.IME_ACTION_NONE && action != EditorInfo.IME_ACTION_UNSPECIFIED) {
                field.performEditorAction(action);
                return true;
            }
        }
        field.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, code));
        field.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, code));
        return true;
    }

    /** Before Android 13: changes the text of the field that has the focus. */
    private void replaceSelection(String text, int deleteBefore) {
        AccessibilityNodeInfo field = findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        // The text of a password field reads as dots, so it cannot be changed.
        if (field == null || !field.isEditable() || field.isPassword()) {
            return;
        }
        CharSequence content = field.isShowingHintText() ? "" : field.getText();
        String before = content == null ? "" : content.toString();
        int start = field.getTextSelectionStart();
        int end = field.getTextSelectionEnd();
        if (start < 0 || end < 0 || start > before.length() || end > before.length()) {
            start = before.length();
            end = start;
        }
        int from = Math.min(start, end);
        int to = Math.max(start, end);
        if (from == to && deleteBefore > 0 && from > 0) {
            from = before.offsetByCodePoints(from, -1);
        }
        if (from == to && text.isEmpty()) {
            return;
        }
        Bundle change = new Bundle();
        change.putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,
                before.substring(0, from) + text + before.substring(to));
        field.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, change);
        Bundle cursor = new Bundle();
        cursor.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, from + text.length());
        cursor.putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, from + text.length());
        field.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, cursor);
    }

    private void pressEnter() {
        AccessibilityNodeInfo field = findFocus(AccessibilityNodeInfo.FOCUS_INPUT);
        if (field == null) {
            return;
        }
        boolean isMultiLine = (field.getInputType() & InputType.TYPE_TEXT_FLAG_MULTI_LINE) != 0;
        if (isMultiLine || Build.VERSION.SDK_INT < 30) {
            replaceSelection("\n", 0);
        } else {
            field.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.getId());
        }
    }
}
