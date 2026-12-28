package app.parapar;

import android.annotation.TargetApi;
import android.app.KeyguardManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.graphics.Point;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.util.Log;
import app.parapar.link.Connection;
import app.parapar.link.Refusal;
import app.parapar.link.ScreenSender;
import java.io.IOException;

/**
 * A PC has asked to open this phone. The PC sees the lock screen and Android's
 * question about the screen first, and its user answers both from there. After
 * that, `ScreenService` shows the screen like it always does.
 */
@TargetApi(30)
final class RemoteSession {
    private static final long CHECK_INTERVAL = 400;
    /** Long enough to type a password, and not for ever on a screen that nobody unlocks. */
    private static final long LONGEST_WAIT = 120_000;

    private static RemoteSession current;

    private final Handler main = new Handler(Looper.getMainLooper());
    private final ControlService service;
    private final Store.Pc pc;
    private final PowerManager.WakeLock light;
    private volatile Picture picture;
    private volatile Connection connection;
    /** Null until the owner has agreed. */
    private ScreenService shower;
    private boolean isAsked;
    private boolean isEnded;

    private final Runnable askWhenUnlocked = new Runnable() {
        @Override
        public void run() {
            if (isEnded || isAsked) {
                return;
            }
            if (service.getSystemService(KeyguardManager.class).isKeyguardLocked()) {
                main.postDelayed(this, CHECK_INTERVAL);
                return;
            }
            isAsked = true;
            service.startActivity(new Intent(service, ConsentActivity.class)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_NO_ANIMATION));
        }
    };
    private final Runnable giveUp = new Runnable() {
        @Override
        public void run() {
            if (shower == null) {
                end(service.getString(R.string.not_unlocked, pc.name));
            }
        }
    };

    /** The power button of the phone ends it, like taking the phone back. */
    private final BroadcastReceiver screenOff = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            // The message can still be about the time before.
            if (!context.getSystemService(PowerManager.class).isInteractive()) {
                end(null);
            }
        }
    };

    /** Null while no PC has opened this phone. Main thread only. */
    static RemoteSession current() {
        return current;
    }

    /** Main thread only. */
    static void start(ControlService service, Store.Pc pc) {
        current = new RemoteSession(service, pc);
        current.begin();
    }

    @SuppressWarnings("deprecation")
    private RemoteSession(ControlService service, Store.Pc pc) {
        this.service = service;
        this.pc = pc;
        picture = new Screenshots(service);
        // The newer ways to switch the screen on need a window, which comes only after unlocking.
        light = service.getSystemService(PowerManager.class).newWakeLock(
                PowerManager.SCREEN_BRIGHT_WAKE_LOCK | PowerManager.ACQUIRE_CAUSES_WAKEUP, "parapar:open");
    }

    Store.Pc pc() {
        return pc;
    }

    private void begin() {
        light.acquire();
        service.registerReceiver(screenOff, new IntentFilter(Intent.ACTION_SCREEN_OFF));
        ScreenService.STATE.set(pc.name, false, null);
        ScreenService.notify(service, pc.name);
        connect();
        main.post(askWhenUnlocked);
        main.postDelayed(giveUp, LONGEST_WAIT);
    }

    private void connect() {
        final Store store = new Store(service);
        final long id = store.id();
        final byte[] key = store.key();
        new Thread("parapar-open") {
            @Override
            public void run() {
                String problem;
                try {
                    connection = Connection.open(pc.address(), "PHONE");
                    connection.secure(key);
                    new ScreenSender(connection, new CurrentPicture(), new ScreenService.Jpeg(),
                            new ScreenService.Input(service, new CurrentPicture())).run(id, store.phoneName());
                    problem = null;
                } catch (Refusal refusal) {
                    problem = refusal.getMessage();
                } catch (IOException error) {
                    Log.w("Parapar", "connection ended", error);
                    problem = service.getString(R.string.ended, pc.name);
                }
                final String reason = problem;
                main.post(new Runnable() {
                    @Override
                    public void run() {
                        end(reason);
                    }
                });
            }
        }.start();
    }

    /** From now on the PC sees this instead of single screenshots. */
    void show(Picture picture, ScreenService shower) {
        this.picture = picture;
        this.shower = shower;
    }

    /** Can be called more than once; the first reason counts. */
    void end(String problem) {
        if (isEnded) {
            return;
        }
        isEnded = true;
        current = null;
        main.removeCallbacks(giveUp);
        final Connection open = connection;
        if (open != null) {
            new Thread("parapar-close") {
                @Override
                public void run() {
                    open.close();
                }
            }.start();
        }
        light.release();
        service.release();
        service.unregisterReceiver(screenOff);
        ScreenService.STATE.set(null, false, problem);
        ScreenService.removeNotification(service);
        if (shower != null) {
            shower.end(problem);
        }
    }

    /** Whatever the PC sees at the moment. */
    private final class CurrentPicture implements Picture {
        @Override
        public Point size() {
            return picture.size();
        }

        @Override
        public ScreenSender.Frame next(long wait) throws InterruptedException {
            return picture.next(wait);
        }
    }
}
