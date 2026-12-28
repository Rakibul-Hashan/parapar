package app.parapar;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Hears how the installation of an update goes, and that it is done. */
public final class UpdateReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        if (Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction())) {
            Updater.onReplaced(context);
        } else {
            Updater.onResult(context, intent);
        }
    }
}
