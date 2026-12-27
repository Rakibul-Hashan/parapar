package app.parapar;

import android.content.Context;
import android.net.wifi.WifiManager;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import app.parapar.link.Announcement;
import java.io.IOException;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetSocketAddress;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Listens for PCs that have Parapar open. All methods belong to the main thread. */
final class Discovery {
    /** PCs announce themselves every two seconds. */
    private static final long LIFETIME = 7000;

    private static final class Seen {
        final Announcement announcement;
        final long time;

        Seen(Announcement announcement, long time) {
            this.announcement = announcement;
            this.time = time;
        }
    }

    private final Handler main = new Handler(Looper.getMainLooper());
    private final Map<Long, Seen> seen = new LinkedHashMap<>();
    private final WifiManager.MulticastLock lock;
    private final Runnable changed;
    private DatagramSocket socket;

    Discovery(Context context, Runnable changed) {
        WifiManager wifi = context.getApplicationContext().getSystemService(WifiManager.class);
        lock = wifi.createMulticastLock("parapar");
        this.changed = changed;
    }

    void start() {
        if (socket != null) {
            return;
        }
        try {
            socket = new DatagramSocket(null);
            socket.setReuseAddress(true);
            socket.setBroadcast(true);
            socket.bind(new InetSocketAddress(Announcement.PORT));
        } catch (IOException error) {
            Log.w("Parapar", "cannot listen for PCs", error);
            stop();
            return;
        }
        lock.acquire();
        final DatagramSocket opened = socket;
        new Thread("parapar-discovery") {
            @Override
            public void run() {
                listen(opened);
            }
        }.start();
    }

    void stop() {
        if (socket != null) {
            socket.close();
            socket = null;
        }
        if (lock.isHeld()) {
            lock.release();
        }
    }

    List<Announcement> pcs() {
        long now = SystemClock.elapsedRealtime();
        List<Announcement> pcs = new ArrayList<>();
        for (Seen each : seen.values()) {
            if (now - each.time < LIFETIME) {
                pcs.add(each.announcement);
            }
        }
        return pcs;
    }

    private void listen(DatagramSocket socket) {
        DatagramPacket packet = new DatagramPacket(new byte[1500], 1500);
        while (!socket.isClosed()) {
            try {
                packet.setLength(1500);
                socket.receive(packet);
            } catch (IOException error) {
                // Closed by `stop`, or the network is changing.
                SystemClock.sleep(200);
                continue;
            }
            final Announcement announcement = Announcement.read(packet);
            if (announcement != null) {
                main.post(new Runnable() {
                    @Override
                    public void run() {
                        Seen now = new Seen(announcement, SystemClock.elapsedRealtime());
                        seen.put(announcement.id, now);
                        changed.run();
                    }
                });
            }
        }
    }
}
