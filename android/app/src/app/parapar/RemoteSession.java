package app.parapar;

import android.accessibilityservice.AccessibilityService;
import android.annotation.TargetApi;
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
    /** How long the screen stays on when nobody at the PC unlocks it. */
    private static final long LONGEST_WAIT = 120_000;

    private static final int PIN_ATTEMPTS = 3;
    private static final long PIN_DELAY = 1000;

    private static RemoteSession current;

    private final Handler main = new Handler(Looper.getMainLooper());
    private final ControlService service;
    private final Store.Pc pc;
    private final PowerManager.WakeLock light;
    private volatile Picture picture;
    private volatile Connection connection;
    /** Null until the owner has agreed. */
    private ScreenService shower;
    private int pinAttempts;
    private boolean isAsked;
    private boolean wasLocked;
    private boolean isEnded;

    private final Runnable askWhenUnlocked = new Runnable() {
        @Override
        public void run() {
            if (isEnded || isAsked) {
                return;
            }
            boolean isLocked = service.isOnLockScreen();
            if (!isLocked) {
                openActivity();
            }
            main.postDelayed(this, isLocked ? CHECK_INTERVAL : PIN_DELAY);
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
        wasLocked = service.isOnLockScreen();
        if (wasLocked) {
            askForPin();
        }
        main.post(askWhenUnlocked);
        waitForUser();
    }

    /** Starts to count again, because somebody at the PC does something. */
    void waitForUser() {
        main.removeCallbacks(giveUp);
        main.postDelayed(giveUp, LONGEST_WAIT);
    }

    /**
     * Skips the swipe before the PIN. Android refuses that while the screen is still
     * switching on, so there are a few attempts. Swiping works at any time, too.
     */
    void askForPin() {
        if (pinAttempts++ < PIN_ATTEMPTS) {
            main.postDelayed(new Runnable() {
                @Override
                public void run() {
                    if (!isEnded && service.isOnLockScreen()) {
                        openActivity();
                    }
                }
            }, PIN_DELAY);
        }
    }

    private void openActivity() {
        service.startActivity(new Intent(service, ConsentActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_NO_ANIMATION));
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

    /** True once, for the activity that asks Android's question. */
    boolean takeQuestion() {
        boolean isFirst = !isAsked;
        isAsked = true;
        return isFirst;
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
        if (wasLocked && service.getSystemService(PowerManager.class).isInteractive()) {
            // The phone lies somewhere, and must not stay open for whoever finds it.
            service.performGlobalAction(AccessibilityService.GLOBAL_ACTION_LOCK_SCREEN);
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
