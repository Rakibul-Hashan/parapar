package app.parapar;

import android.app.Activity;
import android.content.Intent;
import android.media.projection.MediaProjectionConfig;
import android.media.projection.MediaProjectionManager;
import android.os.Build;
import android.os.Bundle;

/** Asks Android's question about the screen when a PC opens this phone. It has no picture of its own. */
public final class ConsentActivity extends Activity {
    private static final int ASK = 1;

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
        } else if (state == null) {
            startActivityForResult(question(this), ASK);
        }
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
