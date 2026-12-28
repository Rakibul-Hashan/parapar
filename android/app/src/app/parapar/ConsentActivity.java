package app.parapar;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.Intent;
import android.media.projection.MediaProjectionConfig;
import android.media.projection.MediaProjectionManager;
import android.os.Build;
import android.os.Bundle;

/** Asks for the PIN, and then Android's question about the screen, when a PC opens this phone. It has no picture of its own. */
public final class ConsentActivity extends Activity {
    private static final int ASK = 1;

    private boolean isLocked;

    /** A single app could not be controlled: touches are positions on the whole screen. */
    static Intent question(Activity activity) {
        MediaProjectionManager manager = activity.getSystemService(MediaProjectionManager.class);
        return Build.VERSION.SDK_INT >= 34
                ? manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
                : manager.createScreenCaptureIntent();
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (RemoteSession.current() == null) {
            finish();
        } else if (getSystemService(KeyguardManager.class).isKeyguardLocked()) {
            setShowWhenLocked(true);
            isLocked = true;
        } else if (state == null) {
            ask();
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        ask();
    }

    private void ask() {
        if (RemoteSession.current() != null && RemoteSession.current().takeQuestion()) {
            startActivityForResult(question(this), ASK);
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        // Earlier, the lock screen would hide the PIN again when this activity appears.
        if (hasFocus && isLocked) {
            isLocked = false;
            unlock();
        }
    }

    /** Brings up the PIN. */
    private void unlock() {
        getSystemService(KeyguardManager.class).requestDismissKeyguard(this,
                new KeyguardManager.KeyguardDismissCallback() {
                    @Override
                    public void onDismissSucceeded() {
                        ask();
                    }

                    @Override
                    public void onDismissCancelled() {
                        if (RemoteSession.current() != null) {
                            RemoteSession.current().askForPin();
                        }
                        finish();
                    }

                    @Override
                    public void onDismissError() {
                        finish();
                    }
                });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        RemoteSession session = RemoteSession.current();
        if (session != null) {
            if (result == RESULT_OK && data != null) {
                ScreenService.startOpened(this, session.pc(), data);
            } else {
                session.end(getString(R.string.consent_refused));
            }
        }
        finish();
    }
}
