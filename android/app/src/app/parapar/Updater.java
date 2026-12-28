package app.parapar;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.job.JobInfo;
import android.app.job.JobScheduler;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import app.parapar.link.SignedList;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Arrays;
import java.util.concurrent.TimeUnit;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Looks for a newer version of this app and installs it.
 *
 * The list of a release is signed with a secret key, whose public half is in this app.
 * Android itself accepts the new app only if it is signed like the installed one.
 */
final class Updater {
    static final String RELEASES = "https://github.com/Rakibul-Hashan/parapar/releases";
    static final int NOTIFICATION = 3;

    private static final String LIST = RELEASES + "/latest/download/Parapar-Update.txt";
    private static final String CHANNEL = "updates";
    private static final int JOB = 1;
    private static final long INTERVAL = TimeUnit.HOURS.toMillis(12);
    private static final int TIMEOUT = 20_000;
    private static final int MAX_LIST = 64 * 1024;
    private static final int MAX_APP = 100 * 1024 * 1024;

    enum Step { UNKNOWN, LOOKING, NEWEST, AVAILABLE, INSTALLING, FAILED }

    /** Changes on the main thread only. */
    static final class State {
        Step step = Step.UNKNOWN;
        /** The newer version, if there is one. */
        String version;
        String problem;
        Runnable changed;

        private void set(Step step, String version, String problem) {
            this.step = step;
            this.version = version;
            this.problem = problem;
            if (changed != null) {
                changed.run();
            }
        }
    }

    private static final class Release {
        String version;
        String address;
        int size;
        byte[] digest;
    }

    static final State STATE = new State();
    /** How many windows of this app are on the screen. */
    static int visible;

    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    private Updater() {}

    /** Android keeps the plan, also over a restart and an update. */
    static void schedule(Context context) {
        JobScheduler scheduler = context.getSystemService(JobScheduler.class);
        if (scheduler.getPendingJob(JOB) == null) {
            scheduler.schedule(new JobInfo.Builder(JOB, new ComponentName(context, UpdateJob.class))
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                    .setPeriodic(INTERVAL)
                    .setPersisted(true)
                    .build());
        }
    }

    /** Whether new versions can be installed without a question. Before Android 12, Android always asks. */
    static boolean canBeSilent(Context context) {
        return Build.VERSION.SDK_INT >= 31 && context.getPackageManager().canRequestPackageInstalls();
    }

    /** Looks for a new version for the window. Unasked, it does so only now and then and hides failures. */
    static void look(Context context, final boolean isAsked) {
        final Context app = context.getApplicationContext();
        final Store store = new Store(app);
        boolean isRecent = Math.abs(System.currentTimeMillis() - store.lastLook()) < INTERVAL;
        if (isWorking() || !isAsked && isRecent && STATE.step != Step.UNKNOWN) {
            return;
        }
        STATE.set(Step.LOOKING, null, null);
        new Thread("parapar-update") {
            @Override
            public void run() {
                try {
                    Release release = find(app);
                    show(release == null ? Step.NEWEST : Step.AVAILABLE, release, null);
                } catch (IOException error) {
                    Log.w("Parapar", "no answer about updates", error);
                    show(isAsked ? Step.FAILED : Step.UNKNOWN, null, explain(app, error));
                }
            }
        }.start();
    }

    /** Installs the newest version because the user wants it now. */
    static void install(Context context) {
        final Context app = context.getApplicationContext();
        if (STATE.step == Step.INSTALLING) {
            return;
        }
        STATE.set(Step.INSTALLING, STATE.version, null);
        new Thread("parapar-update") {
            @Override
            public void run() {
                try {
                    Release release = find(app);
                    if (release == null) {
                        show(Step.NEWEST, null, null);
                        return;
                    }
                    byte[] content = download(release);
                    new Store(app).setTellsAboutUpdate(true);
                    commit(app, content);
                } catch (IOException error) {
                    Log.w("Parapar", "the update failed", error);
                    show(Step.FAILED, null, explain(app, error));
                }
            }
        }.start();
    }

    /** Looks in the background, and installs what it finds if that disturbs nobody. Not on the main thread. */
    static void work(final Context app) {
        try {
            final Release release = find(app);
            if (release == null) {
                return;
            }
            Store store = new Store(app);
            if (!store.installsUpdates() || !canBeSilent(app)) {
                if (!release.version.equals(store.announced())) {
                    store.setAnnounced(release.version);
                    Intent open = new Intent(app, MainActivity.class);
                    notify(app, app.getString(R.string.update_ready, release.version), open);
                }
                return;
            }
            byte[] content = download(release);
            // Installing ends this app, so the next round tries again if it is in use.
            if (visible == 0 && ScreenService.STATE.pc == null) {
                commit(app, content);
            }
        } catch (IOException error) {
            Log.w("Parapar", "no update in the background", error);
        }
    }

    /** What Android says about the installation. */
    static void onResult(Context context, Intent result) {
        int status = result.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent question = result.getParcelableExtra(Intent.EXTRA_INTENT);
            if (question == null) {
                return;
            }
            if (visible > 0) {
                context.startActivity(question.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            } else {
                notify(context, context.getString(R.string.update_question), question);
            }
        } else if (status == PackageInstaller.STATUS_FAILURE_ABORTED) {
            STATE.set(STATE.version == null ? Step.UNKNOWN : Step.AVAILABLE, STATE.version, null);
        } else if (status != PackageInstaller.STATUS_SUCCESS) {
            String reason = result.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE);
            Log.w("Parapar", "Android refused the update: " + status + " " + reason);
            STATE.set(Step.FAILED, null, context.getString(R.string.update_refused, String.valueOf(reason)));
        }
    }

    /** Runs in the new version right after the update. */
    static void onReplaced(Context context) {
        schedule(context);
        context.getSystemService(NotificationManager.class).cancel(NOTIFICATION);
        Store store = new Store(context);
        if (store.tellsAboutUpdate()) {
            store.setTellsAboutUpdate(false);
            // Android closed the window, and does not let the app open it again by itself.
            notify(context, context.getString(R.string.update_done, versionName(context)),
                    new Intent(context, MainActivity.class));
        }
    }

    static String versionName(Context context) {
        try {
            return context.getPackageManager().getPackageInfo(context.getPackageName(), 0).versionName;
        } catch (PackageManager.NameNotFoundException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /** The normal app leaves the service out, see build.sh. */
    static boolean hasControl(Context context) {
        try {
            context.getPackageManager().getServiceInfo(new ComponentName(context, ControlService.class), 0);
            return true;
        } catch (PackageManager.NameNotFoundException missing) {
            return false;
        }
    }

    private static boolean isWorking() {
        return STATE.step == Step.LOOKING || STATE.step == Step.INSTALLING;
    }

    private static void show(final Step step, final Release release, final String problem) {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                STATE.set(step, release == null ? null : release.version, problem);
            }
        });
    }

    private static String explain(Context context, IOException error) {
        return error instanceof Untrusted
                ? context.getString(R.string.update_untrusted) : context.getString(R.string.update_unreachable);
    }

    /** The newest version, or null if it is not newer than this one. */
    private static Release find(Context context) throws IOException {
        byte[] list = read(LIST, MAX_LIST);
        String text;
        try (InputStream key = context.getAssets().open("update-key.txt")) {
            text = SignedList.open(list, SignedList.bytes(
                    new String(readAll(key, MAX_LIST), StandardCharsets.US_ASCII).trim()));
        } catch (IOException error) {
            throw new Untrusted(error);
        }
        new Store(context).setLastLook(System.currentTimeMillis());
        String wanted = hasControl(context) ? "Parapar-Android-Control.apk" : "Parapar-Android.apk";
        try {
            JSONObject release = new JSONObject(text);
            JSONArray files = release.getJSONArray("files");
            for (int i = 0; i < files.length(); i++) {
                JSONObject file = files.getJSONObject(i);
                // A release can repeat the Android apps of an earlier one.
                if (wanted.equals(file.getString("name")) && isNewer(file.getString("version"), versionName(context))) {
                    Release found = new Release();
                    found.version = file.getString("version");
                    found.address = RELEASES + "/download/v" + release.getString("version") + "/" + wanted;
                    found.size = file.getInt("size");
                    found.digest = SignedList.bytes(file.getString("sha256"));
                    return found;
                }
            }
            return null;
        } catch (JSONException | NumberFormatException error) {
            throw new IOException(error);
        }
    }

    private static boolean isNewer(String version, String current) {
        String[] left = version.split("\\.");
        String[] right = current.split("\\.");
        for (int i = 0; i < Math.min(left.length, right.length); i++) {
            int difference = Integer.compare(Integer.parseInt(left[i]), Integer.parseInt(right[i]));
            if (difference != 0) {
                return difference > 0;
            }
        }
        return false;
    }

    private static byte[] download(Release release) throws IOException {
        if (release.size > MAX_APP) {
            throw new IOException("too large");
        }
        byte[] content = read(release.address, release.size);
        try {
            if (!Arrays.equals(MessageDigest.getInstance("SHA-256").digest(content), release.digest)) {
                throw new Untrusted(null);
            }
        } catch (NoSuchAlgorithmException impossible) {
            throw new IllegalStateException(impossible);
        }
        return content;
    }

    private static byte[] read(String address, int limit) throws IOException {
        HttpURLConnection connection = (HttpURLConnection) new URL(address).openConnection();
        connection.setConnectTimeout(TIMEOUT);
        connection.setReadTimeout(TIMEOUT);
        connection.setUseCaches(false);
        try {
            if (connection.getResponseCode() != HttpURLConnection.HTTP_OK) {
                throw new IOException("answer " + connection.getResponseCode() + " from " + address);
            }
            try (InputStream in = connection.getInputStream()) {
                return readAll(in, limit);
            }
        } finally {
            connection.disconnect();
        }
    }

    private static byte[] readAll(InputStream in, int limit) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] part = new byte[16 * 1024];
        for (int count = in.read(part); count >= 0; count = in.read(part)) {
            out.write(part, 0, count);
            if (out.size() > limit) {
                throw new IOException("larger than expected");
            }
        }
        return out.toByteArray();
    }

    /** Hands the app to Android. The answer goes to UpdateReceiver, or this app ends. */
    private static void commit(Context context, byte[] content) throws IOException {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params =
                new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(context.getPackageName());
        params.setSize(content.length);
        if (Build.VERSION.SDK_INT >= 31) {
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
        }
        int id = installer.createSession(params);
        try (PackageInstaller.Session session = installer.openSession(id)) {
            try (OutputStream out = session.openWrite("parapar.apk", 0, content.length)) {
                out.write(content);
                session.fsync(out);
            }
            // Android adds the answer to this intent, so it must be changeable.
            int flags = PendingIntent.FLAG_UPDATE_CURRENT
                    | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
            Intent answer = new Intent(context, UpdateReceiver.class);
            session.commit(PendingIntent.getBroadcast(context, id, answer, flags).getIntentSender());
        } catch (IOException | RuntimeException error) {
            installer.abandonSession(id);
            throw error;
        }
    }

    private static void notify(Context context, String text, Intent action) {
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(
                CHANNEL, context.getString(R.string.updates), NotificationManager.IMPORTANCE_LOW));
        PendingIntent open = PendingIntent.getActivity(context, NOTIFICATION, action,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        manager.notify(NOTIFICATION, new Notification.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.notification)
                .setContentTitle(context.getString(R.string.app_name))
                .setContentText(text)
                .setContentIntent(open)
                .setAutoCancel(true)
                .build());
    }

    /** Somebody else made the list or the app, or it is damaged. */
    private static final class Untrusted extends IOException {
        Untrusted(Throwable cause) {
            super("not signed by the maker of Parapar", cause);
        }
    }
}
