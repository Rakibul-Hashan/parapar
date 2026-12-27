package app.parapar;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.PixelFormat;
import android.graphics.Point;
import android.hardware.display.DisplayManager;
import android.hardware.display.VirtualDisplay;
import android.media.Image;
import android.media.ImageReader;
import android.media.projection.MediaProjection;
import android.media.projection.MediaProjectionManager;
import android.net.wifi.WifiManager;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;
import android.os.Looper;
import android.util.Log;
import app.parapar.link.Connection;
import app.parapar.link.Message;
import app.parapar.link.Refusal;
import app.parapar.link.ScreenSender;
import app.parapar.link.TileEncoder;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.ByteOrder;
import java.nio.IntBuffer;
import java.util.concurrent.Semaphore;
import java.util.concurrent.TimeUnit;

/** Shows the screen of this phone on a PC, also while other apps are open. */
public final class ScreenService extends Service {
    private static final String STOP = "stop";
    private static final String CHANNEL = "screen";
    private static final int NOTIFICATION = 1;
    /** Enough to read small text, and light enough for any Wi-Fi. */
    private static final int LONGEST_SIDE = 1600;

    /** What the main screen of the app shows. Main thread only. */
    static final class State {
        /** Null while nothing is shown. */
        String pc;
        boolean isShown;
        /** Why it ended, if that was not the user's choice. */
        String problem;
        Runnable changed;

        private void set(String pc, boolean isShown, String problem) {
            this.pc = pc;
            this.isShown = isShown;
            this.problem = problem;
            if (changed != null) {
                changed.run();
            }
        }
    }

    static final State STATE = new State();

    private final Handler main = new Handler(Looper.getMainLooper());
    private String pcName;
    private MediaProjection projection;
    private Screen screen;
    private WifiManager.WifiLock wifi;
    private volatile Connection connection;
    private boolean isEnded;

    /** `consent` is the answer of Android's question whether the screen may be shown. */
    static void start(Context context, Store.Pc pc, Intent consent) {
        context.startForegroundService(new Intent(context, ScreenService.class)
                .putExtra("name", pc.name)
                .putExtra("host", pc.host)
                .putExtra("port", pc.port)
                .putExtra("consent", consent));
    }

    static void stop(Context context) {
        context.startService(new Intent(context, ScreenService.class).setAction(STOP));
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent == null || STOP.equals(intent.getAction())) {
            end(null);
            return START_NOT_STICKY;
        }
        Store.Pc pc = new Store.Pc(
                intent.getStringExtra("name"), intent.getStringExtra("host"), intent.getIntExtra("port", 0));
        startForeground(NOTIFICATION, notification(pc.name), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION);
        if (projection != null) {
            return START_NOT_STICKY;
        }
        pcName = pc.name;
        STATE.set(pcName, false, null);
        MediaProjectionManager manager = getSystemService(MediaProjectionManager.class);
        Intent consent = intent.getParcelableExtra("consent");
        projection = manager.getMediaProjection(Activity.RESULT_OK, consent);
        projection.registerCallback(new MediaProjection.Callback() {
            @Override
            public void onStop() {
                end(getString(R.string.screen_stopped));
            }
        }, main);
        wifi = getSystemService(WifiManager.class)
                .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "parapar");
        wifi.acquire();
        screen = new Screen();
        connect(pc);
        return START_NOT_STICKY;
    }

    private void connect(final Store.Pc pc) {
        final Store store = new Store(this);
        final long id = store.id();
        final byte[] key = store.key();
        new Thread("parapar-screen") {
            @Override
            public void run() {
                String problem;
                try {
                    connection = Connection.open(pc.address(), "PHONE");
                    connection.secure(key);
                    new ScreenSender(connection, screen, new Jpeg(), new Input()).run(id, store.phoneName());
                    problem = null;
                } catch (Refusal refusal) {
                    problem = refusal.getMessage();
                } catch (IOException error) {
                    Log.w("Parapar", "connection ended", error);
                    problem = getString(screen.isStarted() ? R.string.ended : R.string.unreachable, pc.name);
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

    /** Can be called more than once; the first reason counts. */
    private void end(String problem) {
        if (isEnded) {
            return;
        }
        isEnded = true;
        STATE.set(null, false, problem);
        final Connection open = connection;
        if (open != null) {
            // Closing a socket counts as network use, which Android forbids here.
            new Thread("parapar-close") {
                @Override
                public void run() {
                    open.close();
                }
            }.start();
        }
        if (screen != null) {
            screen.close();
        }
        if (projection != null) {
            projection.stop();
        }
        if (wifi != null) {
            wifi.release();
        }
        if (ControlService.current() != null) {
            ControlService.current().release();
        }
        stopForeground(true);
        stopSelf();
    }

    @Override
    public void onDestroy() {
        end(null);
        super.onDestroy();
    }

    private Notification notification(String name) {
        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(
                CHANNEL, getString(R.string.channel), NotificationManager.IMPORTANCE_LOW));
        PendingIntent open = PendingIntent.getActivity(
                this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE);
        PendingIntent stop = PendingIntent.getService(
                this, 0, new Intent(this, ScreenService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.notification)
                .setContentTitle(getString(R.string.notification, name))
                .setContentIntent(open)
                .setOngoing(true)
                .addAction(new Notification.Action.Builder(null, getString(R.string.stop), stop).build())
                .build();
    }

    /** Copies the screen into arrays whenever it changes. */
    private final class Screen implements ScreenSender.Source, DisplayManager.DisplayListener,
            ImageReader.OnImageAvailableListener {
        private final HandlerThread thread = new HandlerThread("parapar-frames");
        private final Semaphore available = new Semaphore(0);
        private final Object lock = new Object();
        private Handler handler;
        private VirtualDisplay display;
        private ImageReader reader;
        private int[] pixels;
        private boolean isClosed;

        boolean isStarted() {
            synchronized (lock) {
                return display != null;
            }
        }

        /** Not before the PC has accepted, so that nothing is captured in vain. */
        private void start() {
            thread.start();
            handler = new Handler(thread.getLooper());
            Point size = pictureSize();
            reader = createReader(size);
            display = projection.createVirtualDisplay("Parapar", size.x, size.y,
                    getResources().getConfiguration().densityDpi,
                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, reader.getSurface(), null, handler);
            getSystemService(DisplayManager.class).registerDisplayListener(this, handler);
            main.post(new Runnable() {
                @Override
                public void run() {
                    if (!isEnded) {
                        STATE.set(pcName, true, null);
                    }
                }
            });
        }

        private Point pictureSize() {
            Point size = Display.size(ScreenService.this);
            float scale = Math.min(1, (float) LONGEST_SIDE / Math.max(size.x, size.y));
            return new Point(Math.round(size.x * scale) & ~1, Math.round(size.y * scale) & ~1);
        }

        private ImageReader createReader(Point size) {
            ImageReader reader = ImageReader.newInstance(size.x, size.y, PixelFormat.RGBA_8888, 3);
            reader.setOnImageAvailableListener(this, handler);
            return reader;
        }

        @Override
        public void onImageAvailable(ImageReader reader) {
            available.release();
        }

        @Override
        public void onDisplayChanged(int id) {
            Point size = pictureSize();
            synchronized (lock) {
                if (isClosed || size.x == reader.getWidth() && size.y == reader.getHeight()) {
                    return;
                }
                // The phone was turned.
                ImageReader previous = reader;
                reader = createReader(size);
                display.resize(size.x, size.y, getResources().getConfiguration().densityDpi);
                display.setSurface(reader.getSurface());
                previous.close();
            }
        }

        @Override
        public void onDisplayAdded(int id) {}

        @Override
        public void onDisplayRemoved(int id) {}

        @Override
        public ScreenSender.Frame next(long wait) throws InterruptedException {
            synchronized (lock) {
                if (display == null && !isClosed) {
                    start();
                }
            }
            if (!available.tryAcquire(wait, TimeUnit.MILLISECONDS)) {
                return null;
            }
            available.drainPermits();
            synchronized (lock) {
                Image image = isClosed ? null : reader.acquireLatestImage();
                if (image == null) {
                    return null;
                }
                try {
                    return copy(image);
                } finally {
                    image.close();
                }
            }
        }

        private ScreenSender.Frame copy(Image image) {
            int width = image.getWidth();
            int height = image.getHeight();
            if (pixels == null || pixels.length != width * height) {
                pixels = new int[width * height];
            }
            Image.Plane plane = image.getPlanes()[0];
            IntBuffer source = plane.getBuffer().order(ByteOrder.LITTLE_ENDIAN).asIntBuffer();
            // Rows can be longer than the picture is wide.
            int stride = plane.getRowStride() / 4;
            for (int y = 0; y < height; y++) {
                source.position(y * stride);
                source.get(pixels, y * width, width);
            }
            return new ScreenSender.Frame(width, height, pixels);
        }

        void close() {
            synchronized (lock) {
                isClosed = true;
                if (display != null) {
                    getSystemService(DisplayManager.class).unregisterDisplayListener(this);
                    display.release();
                    reader.close();
                    thread.quitSafely();
                }
            }
        }

        Point size() {
            synchronized (lock) {
                return new Point(reader.getWidth(), reader.getHeight());
            }
        }
    }

    private static final class Jpeg implements TileEncoder.Compressor {
        private final ByteArrayOutputStream out = new ByteArrayOutputStream();

        @Override
        public byte[] compress(int[] pixels, int width, int height, int quality) {
            Bitmap bitmap = Bitmap.createBitmap(pixels, width, height, Bitmap.Config.ARGB_8888);
            out.reset();
            bitmap.compress(Bitmap.CompressFormat.JPEG, quality, out);
            bitmap.recycle();
            return out.toByteArray();
        }
    }

    /** Hands over what happens in the window on the PC. */
    private final class Input implements ScreenSender.Input {
        @Override
        public void handle(final Message message) {
            main.post(new Runnable() {
                @Override
                public void run() {
                    ControlService control = ControlService.current();
                    if (control == null || isEnded) {
                        return;
                    }
                    if (message.type == Message.MOVE) {
                        // From the picture to the whole screen.
                        Point full = Display.size(ScreenService.this);
                        Point picture = screen.size();
                        message.x = Math.max(0, Math.min(full.x - 1, message.x * full.x / picture.x));
                        message.y = Math.max(0, Math.min(full.y - 1, message.y * full.y / picture.y));
                    }
                    control.handle(message);
                }
            });
        }
    }
}
