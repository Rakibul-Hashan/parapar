package app.parapar;

import android.content.Context;
import android.content.SharedPreferences;
import android.os.Build;
import android.provider.Settings;
import android.util.Base64;
import java.net.InetSocketAddress;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** What the app remembers. Only this app can read it, and it is not part of backups. */
final class Store {
    static final class Pc {
        final String name;
        final String host;
        final int port;

        Pc(String name, String host, int port) {
            this.name = name;
            this.host = host;
            this.port = port;
        }

        InetSocketAddress address() {
            return new InetSocketAddress(host, port);
        }
    }

    private final Context context;
    private final SharedPreferences values;

    Store(Context context) {
        this.context = context.getApplicationContext();
        values = context.getSharedPreferences("parapar", Context.MODE_PRIVATE);
    }

    /** A random number that stands for this phone. */
    long id() {
        long id = values.getLong("id", 0);
        while (id == 0) {
            id = new SecureRandom().nextLong();
            values.edit().putLong("id", id).apply();
        }
        return id;
    }

    /** The name that its owner gave the phone, or its model. */
    String phoneName() {
        String name = Settings.Global.getString(context.getContentResolver(), Settings.Global.DEVICE_NAME);
        return name == null || name.trim().isEmpty() ? Build.MODEL : name.trim();
    }

    /** The key of the group of PCs, or null before the first connection. */
    byte[] key() {
        String key = values.getString("key", null);
        return key == null ? null : Base64.decode(key, Base64.NO_WRAP);
    }

    List<Pc> pcs() {
        List<Pc> pcs = new ArrayList<>();
        try {
            JSONArray list = new JSONArray(values.getString("pcs", "[]"));
            for (int i = 0; i < list.length(); i++) {
                JSONObject pc = list.getJSONObject(i);
                pcs.add(new Pc(pc.getString("name"), pc.getString("host"), pc.getInt("port")));
            }
        } catch (JSONException error) {
            // A damaged list is only a list of shortcuts; the PCs announce themselves.
            pcs.clear();
        }
        return pcs;
    }

    /** Remembers a PC. With another key, the PCs of the previous group are forgotten. */
    void join(Pc pc, byte[] key) {
        String encoded = Base64.encodeToString(key, Base64.NO_WRAP);
        List<Pc> pcs = encoded.equals(values.getString("key", null)) ? pcs() : new ArrayList<Pc>();
        for (int i = pcs.size() - 1; i >= 0; i--) {
            if (pcs.get(i).host.equals(pc.host) || pcs.get(i).name.equals(pc.name)) {
                pcs.remove(i);
            }
        }
        pcs.add(pc);
        JSONArray list = new JSONArray();
        try {
            for (Pc each : pcs) {
                list.put(new JSONObject().put("name", each.name).put("host", each.host).put("port", each.port));
            }
        } catch (JSONException error) {
            throw new IllegalStateException(error);
        }
        values.edit().putString("key", encoded).putString("pcs", list.toString()).apply();
    }

    /** Whether the PCs may open this phone without anybody touching it. */
    boolean opensFromPcs() {
        return values.getBoolean("opens", false);
    }

    void setOpensFromPcs(boolean opens) {
        values.edit().putBoolean("opens", opens).apply();
    }

    /** Whether new versions are installed without a click, where Android allows it. */
    boolean installsUpdates() {
        return values.getBoolean("installs updates", true);
    }

    void setInstallsUpdates(boolean installs) {
        values.edit().putBoolean("installs updates", installs).apply();
    }

    /** When GitHub was asked for a new version. */
    long lastLook() {
        return values.getLong("last look", 0);
    }

    void setLastLook(long time) {
        values.edit().putLong("last look", time).apply();
    }

    /** The last version that a notification was shown for. */
    String announced() {
        return values.getString("announced", null);
    }

    void setAnnounced(String version) {
        values.edit().putString("announced", version).apply();
    }

    /** Whether the user started the update, and wants to know when it is done. */
    boolean tellsAboutUpdate() {
        return values.getBoolean("tells about update", false);
    }

    /** Written at once, because the update ends this app. */
    void setTellsAboutUpdate(boolean tells) {
        values.edit().putBoolean("tells about update", tells).commit();
    }

    void forgetAll() {
        values.edit().remove("key").remove("pcs").remove("opens").apply();
    }
}
