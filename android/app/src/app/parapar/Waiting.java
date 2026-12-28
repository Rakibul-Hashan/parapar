package app.parapar;

import android.annotation.TargetApi;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.os.SystemClock;
import android.util.Log;
import app.parapar.link.Connection;
import app.parapar.link.Knock;
import app.parapar.link.Message;
import app.parapar.link.Refusal;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;

/**
 * Waits for the PCs of the group, if the owner of the phone has allowed that.
 * It lives in the accessibility service, which Android starts together with the phone.
 */
@TargetApi(30)
final class Waiting {
    private static final int NOTIFICATION = 2;
    private static final String CHANNEL = "waiting";
    private static final long AWAKE = 15_000;

    private final ControlService service;
    private final Store store;
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile ServerSocket socket;

    /** The phone may have another address now, which the PCs need to know. */
    private final ConnectivityManager.NetworkCallback network = new ConnectivityManager.NetworkCallback() {
        private String last;

        @Override
        public void onLinkPropertiesChanged(Network network, LinkProperties properties) {
            String addresses = network + " " + properties.getLinkAddresses();
            if (!addresses.equals(last)) {
                last = addresses;
                tellPcs(service, Knock.PORT);
            }
        }
    };

    Waiting(ControlService service) {
        this.service = service;
        store = new Store(service);
    }

    /** Starts or stops, whatever the owner has chosen. Main thread only. */
    void update() {
        boolean isWanted = store.opensFromPcs() && store.key() != null;
        if (isWanted == (socket != null)) {
            return;
        }
        if (isWanted) {
            start();
        } else {
            stop();
        }
    }

    private void start() {
        try {
            ServerSocket opened = new ServerSocket();
            opened.setReuseAddress(true);
            opened.bind(new InetSocketAddress(Knock.PORT), 8);
            socket = opened;
        } catch (IOException error) {
            Log.w("Parapar", "cannot wait for PCs", error);
            return;
        }
        final ServerSocket opened = socket;
        new Thread("parapar-waiting") {
            @Override
            public void run() {
                listen(opened);
            }
        }.start();
        service.getSystemService(ConnectivityManager.class).registerNetworkCallback(
                new NetworkRequest.Builder()
                        .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                        .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
                        .build(),
                network);
        showNotification();
    }

    void stop() {
        ServerSocket open = socket;
        if (open == null) {
            return;
        }
        socket = null;
        try {
            open.close();
        } catch (IOException ignored) {
            // It is gone either way.
        }
        service.getSystemService(ConnectivityManager.class).unregisterNetworkCallback(network);
        service.getSystemService(NotificationManager.class).cancel(NOTIFICATION);
    }

    private void listen(ServerSocket open) {
        PowerManager.WakeLock awake = service.getSystemService(PowerManager.class)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "parapar:knock");
        awake.setReferenceCounted(false);
        while (!open.isClosed()) {
            try (Socket caller = open.accept()) {
                byte[] key = store.key();
                // The mobile network has no business here.
                if (key == null || !isLocal(caller.getInetAddress())) {
                    continue;
                }
                awake.acquire(AWAKE);
                Knock.answer(caller, key, store.id(), new Knock.Door() {
                    @Override
                    public int open(String name, String host, int port) {
                        return openFor(new Store.Pc(name, host, port));
                    }
                });
            } catch (IOException error) {
                if (!open.isClosed()) {
                    Log.w("Parapar", "a request was not valid", error);
                    SystemClock.sleep(100);
                }
            }
        }
    }

    private static boolean isLocal(InetAddress address) {
        return address.isSiteLocalAddress() || address.isLinkLocalAddress();
    }

    private int openFor(final Store.Pc pc) {
        FutureTask<Integer> task = new FutureTask<>(new java.util.concurrent.Callable<Integer>() {
            @Override
            public Integer call() {
                if (!store.opensFromPcs() || ScreenService.STATE.pc != null) {
                    return Knock.BUSY;
                }
                RemoteSession.start(service, pc);
                return Knock.OPENING;
            }
        });
        main.post(task);
        try {
            return task.get(4, TimeUnit.SECONDS);
        } catch (Exception error) {
            Log.w("Parapar", "cannot open for a PC", error);
            return Knock.BUSY;
        }
    }

    /** Tells all known PCs on which port this phone waits; zero if it does not. */
    static void tellPcs(Context context, final int port) {
        final Store store = new Store(context);
        final byte[] key = store.key();
        if (key == null) {
            return;
        }
        final long id = store.id();
        final String name = store.phoneName();
        for (final Store.Pc pc : store.pcs()) {
            new Thread("parapar-tell") {
                @Override
                public void run() {
                    // PCs that are switched off find the phone by themselves, once they know it.
                    try (Connection connection = Connection.open(pc.address(), "PHONE")) {
                        connection.secure(key);
                        connection.send(Message.waits(id, name, port));
                        Refusal.expectAcceptance(connection);
                    } catch (IOException error) {
                        Log.i("Parapar", pc.name + " does not know yet that this phone waits: " + error);
                    }
                }
            }.start();
        }
    }

    /** Nobody should have to remember that this is on. */
    void showNotification() {
        if (socket == null) {
            return;
        }
        NotificationManager manager = service.getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(
                CHANNEL, service.getString(R.string.waiting_channel), NotificationManager.IMPORTANCE_LOW));
        PendingIntent open = PendingIntent.getActivity(
                service, 0, new Intent(service, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        PendingIntent off = PendingIntent.getService(service, 1,
                new Intent(service, ScreenService.class).setAction(ScreenService.STOP_WAITING),
                PendingIntent.FLAG_IMMUTABLE);
        manager.notify(NOTIFICATION, new Notification.Builder(service, CHANNEL)
                .setSmallIcon(R.drawable.notification)
                .setContentTitle(service.getString(R.string.waiting_notification))
                .setContentIntent(open)
                .setOngoing(true)
                .addAction(new Notification.Action.Builder(null, service.getString(R.string.turn_off), off).build())
                .build());
    }
}
