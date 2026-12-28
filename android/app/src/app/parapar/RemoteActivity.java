package app.parapar;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import app.parapar.link.Connection;
import app.parapar.link.Refusal;
import app.parapar.link.ScreenReceiver;
import java.io.IOException;

/** Shows the main monitor of a PC and controls it. */
public final class RemoteActivity extends Activity {
    static final int REQUEST = 3;
    static final String PROBLEM = "problem";
    private static final long HINT_TIME = 6000;

    private RemoteView remote;
    private TextView hint;
    private volatile Connection connection;
    private volatile boolean isClosed;

    static Intent intent(Context context, Store.Pc pc) {
        return new Intent(context, RemoteActivity.class)
                .putExtra("name", pc.name)
                .putExtra("host", pc.host)
                .putExtra("port", pc.port);
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        Ui ui = new Ui(this);
        FrameLayout content = new FrameLayout(this);
        remote = new RemoteView(this);
        content.addView(remote);

        // At the side, where a PC's picture leaves room on the longer screen of a phone.
        LinearLayout bar = ui.column();
        bar.setBackgroundResource(R.drawable.bar);
        addButton(ui, bar, ui.icon(Ui.KEYBOARD, 22, android.R.color.white), R.string.keyboard, new Runnable() {
            @Override
            public void run() {
                toggleKeyboard();
            }
        });
        addKey(ui, bar, R.string.start_menu, RemoteView.WINDOWS);
        addKey(ui, bar, R.string.escape, RemoteView.ESCAPE);
        addButton(ui, bar, ui.icon(Ui.CLOSE, 20, android.R.color.white), R.string.close, new Runnable() {
            @Override
            public void run() {
                finish();
            }
        });
        FrameLayout.LayoutParams side = new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.CENTER_VERTICAL | Gravity.END);
        side.setMarginEnd(ui.dp(6));
        content.addView(bar, side);
        // The buttons of Android appear together with the keyboard.
        bar.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override
            @SuppressWarnings("deprecation")
            public WindowInsets onApplyWindowInsets(View view, WindowInsets insets) {
                view.setTranslationX(-insets.getSystemWindowInsetRight());
                return insets;
            }
        });

        hint = ui.text(getString(R.string.hero_connecting, getIntent().getStringExtra("name")),
                15, android.R.color.white);
        hint.setBackgroundResource(R.drawable.bar);
        hint.setPadding(ui.dp(18), ui.dp(10), ui.dp(18), ui.dp(10));
        FrameLayout.LayoutParams bottom = new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL);
        bottom.bottomMargin = ui.dp(20);
        content.addView(hint, bottom);
        setContentView(content);
        hideSystemBars();
        connect();
    }

    @SuppressWarnings("deprecation")
    private void toggleKeyboard() {
        remote.requestFocus();
        InputMethodManager keyboard = getSystemService(InputMethodManager.class);
        if (Build.VERSION.SDK_INT < 30) {
            keyboard.toggleSoftInput(InputMethodManager.SHOW_FORCED, 0);
        } else if (remote.getRootWindowInsets().isVisible(WindowInsets.Type.ime())) {
            keyboard.hideSoftInputFromWindow(remote.getWindowToken(), 0);
        } else {
            keyboard.showSoftInput(remote, 0);
        }
    }

    private void addKey(Ui ui, LinearLayout bar, int label, final int[] key) {
        TextView view = ui.text(getString(label), 13, android.R.color.white);
        view.setGravity(Gravity.CENTER);
        addButton(ui, bar, view, label, new Runnable() {
            @Override
            public void run() {
                remote.press(key);
            }
        });
    }

    private void addButton(Ui ui, LinearLayout bar, TextView view, int label, Runnable action) {
        view.setContentDescription(getString(label));
        view.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
        Ui.onClick(view, action);
        bar.addView(view, ui.place(48, 48, 0, 0));
    }

    @SuppressWarnings("deprecation")
    private void hideSystemBars() {
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
            WindowInsetsController controller = getWindow().getInsetsController();
            controller.hide(WindowInsets.Type.systemBars());
            controller.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        } else {
            getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    | View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION);
        }
    }

    private void connect() {
        final Store store = new Store(this);
        final byte[] key = store.key();
        final long id = store.id();
        final Store.Pc pc = new Store.Pc(getIntent().getStringExtra("name"),
                getIntent().getStringExtra("host"), getIntent().getIntExtra("port", 0));
        new Thread("parapar-remote") {
            @Override
            public void run() {
                String problem;
                Connection opened = null;
                try {
                    opened = Connection.open(pc.address(), "PHONE");
                    connection = opened;
                    if (isClosed) {
                        opened.close();
                        return;
                    }
                    opened.secure(key);
                    remote.attach(opened, new Runnable() {
                        @Override
                        public void run() {
                            showGestures();
                        }
                    });
                    ScreenReceiver.run(opened, id, store.phoneName(), remote);
                    return;
                } catch (Refusal refusal) {
                    problem = refusal.getMessage();
                } catch (IOException error) {
                    Log.w("Parapar", "connection ended", error);
                    problem = getString(remote.hasPicture() ? R.string.ended : R.string.unreachable, pc.name);
                } finally {
                    if (opened != null) {
                        opened.close();
                    }
                }
                leave(problem);
            }
        }.start();
    }

    private void showGestures() {
        hint.setText(R.string.gestures);
        hint.animate().alpha(0).setStartDelay(HINT_TIME);
    }

    private void leave(final String problem) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (!isClosed) {
                    setResult(RESULT_OK, new Intent().putExtra(PROBLEM, problem));
                    finish();
                }
            }
        });
    }

    /** The PC should not stay under control while nobody looks at it. */
    @Override
    protected void onStart() {
        super.onStart();
        Updater.visible++;
    }

    @Override
    protected void onStop() {
        super.onStop();
        Updater.visible--;
        finish();
    }

    @Override
    protected void onDestroy() {
        isClosed = true;
        remote.detach();
        final Connection open = connection;
        if (open != null) {
            new Thread("parapar-close") {
                @Override
                public void run() {
                    open.close();
                }
            }.start();
        }
        super.onDestroy();
    }
}
