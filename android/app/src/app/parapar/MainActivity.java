package app.parapar;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.DialogInterface;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.PowerManager;
import android.provider.Settings;
import android.text.InputFilter;
import android.text.InputType;
import android.text.method.DigitsKeyListener;
import android.util.Log;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import app.parapar.link.Announcement;
import app.parapar.link.Knock;
import app.parapar.link.Pairing;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/** Lists the PCs, connects with them and starts both ways of using them. */
public final class MainActivity extends Activity {
    private static final int FILL = LinearLayout.LayoutParams.MATCH_PARENT;
    private static final int WRAP = LinearLayout.LayoutParams.WRAP_CONTENT;
    private static final int ASK_SCREEN = 1;
    private static final int ASK_NOTIFICATIONS = 2;
    private static final int ASK_NOTIFICATIONS_TO_OPEN = 3;
    private static final int PIN_LENGTH = 6;
    private static final long REFRESH = 2000;
    private static final int ASK_INSTALL = 4;
    private static final int ASK_AUTOMATIC = 5;
    private static final String DOWNLOADS = Updater.RELEASES + "/latest";
    private static final String SOURCE = "https://github.com/Rakibul-Hashan/parapar/blob/main/";
    private static final Pattern IP_ADDRESS =
            Pattern.compile("((25[0-5]|2[0-4]\\d|1?\\d?\\d)(\\.(?!$)|$)){4}");

    private final Handler main = new Handler(Looper.getMainLooper());
    private final Runnable refresh = new Runnable() {
        @Override
        public void run() {
            update();
            main.removeCallbacks(this);
            main.postDelayed(this, REFRESH);
        }
    };

    private Ui ui;
    private Store store;
    private Discovery discovery;
    private TextView heroText;
    private TextView stop;
    private GradientView heroPicture;
    private TextView problem;
    private LinearLayout pcs;
    private TextView controlText;
    /** These stay null in the app without the control service. */
    private TextView restrictedText;
    private LinearLayout controlButtons;
    /** Null in that app too, and before Android 11. */
    private TextView openText;
    private TextView openButton;
    /** At the top, but only while there is a new version. */
    private LinearLayout updateBanner;
    private TextView updateTitle;
    private TextView updateNow;
    private TextView updateText;
    private TextView updateLook;
    private TextView updateAutomatic;
    /** What the list shows, to leave it alone while nothing changes. */
    private String shownPcs;
    private AlertDialog dialog;
    /** The PC that the user chose to show this screen on. */
    private Store.Pc target;
    /** Keeps the result of an earlier attempt from changing a later one. */
    private int attempt;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        ui = new Ui(this);
        store = new Store(this);
        discovery = new Discovery(this, new Runnable() {
            @Override
            public void run() {
                update();
            }
        });
        if (state != null && state.containsKey("host")) {
            target = new Store.Pc(state.getString("name"), state.getString("host"), state.getInt("port"));
        }
        setContentView(createContent());
        Updater.schedule(this);
    }

    @Override
    protected void onStart() {
        super.onStart();
        Updater.visible++;
        Updater.look(this, false);
    }

    @Override
    protected void onStop() {
        Updater.visible--;
        super.onStop();
    }

    @Override
    protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        // Android may close this activity while it asks about the screen.
        if (target != null) {
            state.putString("name", target.name);
            state.putString("host", target.host);
            state.putInt("port", target.port);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        ScreenService.STATE.changed = refresh;
        Updater.STATE.changed = refresh;
        discovery.start();
        refresh.run();
    }

    @Override
    protected void onPause() {
        ScreenService.STATE.changed = null;
        Updater.STATE.changed = null;
        main.removeCallbacks(refresh);
        discovery.stop();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        attempt++;
        if (dialog != null) {
            dialog.dismiss();
        }
        super.onDestroy();
    }

    // ----- What is on the screen -----

    private View createContent() {
        LinearLayout content = ui.column();
        content.setPadding(ui.dp(20), ui.dp(18), ui.dp(20), ui.dp(28));
        final ScrollView scroll = new ScrollView(this);
        final View updates = createUpdateCard();
        LinearLayout head = ui.row();
        head.addView(ui.title(getString(R.string.app_name), 24), ui.place(0, WRAP, 1, 0));
        head.addView(ui.button(R.string.updates, false, new Runnable() {
            @Override
            public void run() {
                Updater.look(MainActivity.this, true);
                scroll.smoothScrollTo(0, updates.getTop() - ui.dp(16));
            }
        }), ui.place(WRAP, WRAP, 0, 0));
        content.addView(head);
        updateBanner = createUpdateBanner();
        content.addView(updateBanner, ui.place(FILL, WRAP, 0, 16));
        content.addView(createHero(), ui.place(FILL, 210, 0, 16));
        problem = ui.text("", 15, R.color.danger);
        problem.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        content.addView(problem, ui.place(FILL, WRAP, 0, 14));

        content.addView(ui.title(getString(R.string.pcs), 18), ui.place(FILL, WRAP, 0, 22));
        pcs = ui.column();
        content.addView(pcs);
        content.addView(createAddressField(), ui.place(FILL, WRAP, 0, 12));
        content.addView(createControlCard(), ui.place(FILL, WRAP, 0, 22));
        content.addView(updates, ui.place(FILL, WRAP, 0, 12));
        content.addView(ui.title(getString(R.string.about), 18), ui.place(FILL, WRAP, 0, 22));
        content.addView(createAboutCard(), ui.place(FILL, WRAP, 0, 12));

        scroll.setFillViewport(true);
        scroll.setClipToPadding(false);
        scroll.addView(content);
        return scroll;
    }

    private View createHero() {
        FrameLayout hero = new FrameLayout(this);
        heroPicture = new GradientView(this, GradientView.VIOLET, ui.dp(30), true);
        hero.addView(heroPicture);
        LinearLayout texts = ui.column();
        texts.setPadding(ui.dp(22), ui.dp(20), ui.dp(22), ui.dp(20));
        texts.setGravity(Gravity.BOTTOM);
        heroText = ui.text("", 25, android.R.color.white);
        heroText.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        texts.addView(heroText);
        stop = ui.button(R.string.stop, true, new Runnable() {
            @Override
            public void run() {
                ScreenService.stop(MainActivity.this);
            }
        });
        texts.addView(stop, ui.place(WRAP, WRAP, 0, 12));
        hero.addView(texts);
        return hero;
    }

    private LinearLayout createUpdateBanner() {
        LinearLayout card = ui.card();
        updateTitle = ui.title("", 16);
        updateTitle.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        card.addView(updateTitle);
        card.addView(ui.text(getString(R.string.update_text), 14.5f, R.color.muted), ui.place(FILL, WRAP, 0, 6));
        updateNow = ui.button(R.string.update_now, true, new Runnable() {
            @Override
            public void run() {
                if (getPackageManager().canRequestPackageInstalls()) {
                    Updater.install(MainActivity.this);
                } else {
                    askToInstall(ASK_INSTALL);
                }
            }
        });
        card.addView(updateNow, ui.place(FILL, WRAP, 0, 14));
        return card;
    }

    private View createUpdateCard() {
        LinearLayout card = ui.card();
        card.addView(ui.title(getString(R.string.updates), 16));
        updateText = ui.text("", 14.5f, R.color.muted);
        card.addView(updateText, ui.place(FILL, WRAP, 0, 8));
        updateAutomatic = ui.button(R.string.update_allow, true, new Runnable() {
            @Override
            public void run() {
                if (Build.VERSION.SDK_INT >= 31 && !Updater.canBeSilent(MainActivity.this)) {
                    askToInstall(ASK_AUTOMATIC);
                } else {
                    store.setInstallsUpdates(!store.installsUpdates());
                    update();
                }
            }
        });
        card.addView(updateAutomatic, ui.place(FILL, WRAP, 0, 14));
        updateLook = ui.button(R.string.update_look, false, new Runnable() {
            @Override
            public void run() {
                Updater.look(MainActivity.this, true);
            }
        });
        card.addView(updateLook, ui.place(FILL, WRAP, 0, 10));
        return card;
    }

    /** Opens the page where the owner allows this app to install its updates. Once is enough. */
    private void askToInstall(int request) {
        startActivityForResult(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.fromParts("package", getPackageName(), null)), request);
    }

    private void updateUpdates() {
        Updater.State state = Updater.STATE;
        boolean isInstalling = state.step == Updater.Step.INSTALLING;
        updateBanner.setVisibility(state.version == null ? View.GONE : View.VISIBLE);
        updateTitle.setText(getString(isInstalling ? R.string.update_installing : R.string.update_ready, state.version));
        updateNow.setEnabled(!isInstalling);
        updateNow.setAlpha(isInstalling ? .4f : 1);

        boolean isSilent = Updater.canBeSilent(this);
        boolean isAutomatic = isSilent && store.installsUpdates();
        String text = getString(R.string.update_version, Updater.versionName(this));
        if (state.step == Updater.Step.LOOKING) {
            text += " " + getString(R.string.update_looking);
        } else if (state.step == Updater.Step.NEWEST) {
            text += " " + getString(R.string.update_newest);
        } else if (state.step == Updater.Step.FAILED) {
            text += "\n" + state.problem;
        }
        text += "\n\n" + getString(Build.VERSION.SDK_INT < 31 ? R.string.update_old_android
                : isAutomatic ? R.string.update_on : isSilent ? R.string.update_off : R.string.update_not_allowed);
        updateText.setText(text);
        updateAutomatic.setVisibility(Build.VERSION.SDK_INT < 31 ? View.GONE : View.VISIBLE);
        updateAutomatic.setText(isAutomatic ? R.string.update_forbid : R.string.update_allow);
    }

    private View createAddressField() {
        final EditText field = new EditText(this);
        field.setHint(R.string.address);
        field.setHintTextColor(getColor(R.color.muted));
        field.setTextColor(getColor(R.color.text));
        field.setTypeface(ui.font());
        field.setTextSize(15);
        field.setSingleLine();
        field.setInputType(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_FLAG_DECIMAL);
        field.setKeyListener(DigitsKeyListener.getInstance("0123456789."));
        field.setImeOptions(EditorInfo.IME_ACTION_GO);
        field.setBackgroundResource(R.drawable.card);
        field.setPadding(ui.dp(18), ui.dp(14), ui.dp(18), ui.dp(14));
        field.setOnEditorActionListener(new TextView.OnEditorActionListener() {
            @Override
            public boolean onEditorAction(TextView view, int action, KeyEvent event) {
                String address = field.getText().toString().trim();
                if (IP_ADDRESS.matcher(address).matches()) {
                    pair(new Store.Pc(address, address, Announcement.PORT));
                } else {
                    showProblem(getString(R.string.bad_address));
                }
                return false;
            }
        });
        return field;
    }

    private View createControlCard() {
        LinearLayout card = ui.card();
        LinearLayout head = ui.row();
        head.addView(createTile(Ui.TAP, GradientView.TEAL), ui.place(44, 44, 0, 0));
        TextView title = ui.title(getString(R.string.control), 16);
        title.setPadding(ui.dp(14), 0, 0, 0);
        head.addView(title, ui.place(0, WRAP, 1, 0));
        card.addView(head);
        controlText = ui.text("", 14.5f, R.color.muted);
        card.addView(controlText, ui.place(FILL, WRAP, 0, 12));
        if (!Updater.hasControl(this)) {
            controlText.setText(R.string.control_missing);
            card.addView(ui.button(R.string.download_page, false, new Runnable() {
                @Override
                public void run() {
                    openPage(DOWNLOADS);
                }
            }), ui.place(FILL, WRAP, 0, 14));
            return card;
        }
        restrictedText = ui.text(getString(R.string.control_restricted), 14.5f, R.color.muted);
        card.addView(restrictedText, ui.place(FILL, WRAP, 0, 8));
        controlButtons = ui.row();
        controlButtons.addView(ui.button(R.string.turn_on, true, new Runnable() {
            @Override
            public void run() {
                startActivity(new Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS));
            }
        }), ui.place(0, WRAP, 1, 0));
        controlButtons.addView(space());
        controlButtons.addView(ui.button(R.string.app_info, false, new Runnable() {
            @Override
            public void run() {
                startActivity(new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                        Uri.fromParts("package", getPackageName(), null)));
            }
        }), ui.place(0, WRAP, 1, 0));
        card.addView(controlButtons, ui.place(FILL, WRAP, 0, 14));
        if (Build.VERSION.SDK_INT >= 30) {
            openText = ui.text("", 14.5f, R.color.muted);
            card.addView(openText, ui.place(FILL, WRAP, 0, 14));
            openButton = ui.button(R.string.open_allow, true, new Runnable() {
                @Override
                public void run() {
                    changeOpening();
                }
            });
            card.addView(openButton, ui.place(FILL, WRAP, 0, 12));
        }
        return card;
    }

    private void changeOpening() {
        ControlService service = ControlService.current();
        if (service == null) {
            return;
        }
        boolean opens = !store.opensFromPcs();
        service.setOpensFromPcs(opens);
        update();
        if (opens && needsNotifications()) {
            requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, ASK_NOTIFICATIONS_TO_OPEN);
        } else if (opens) {
            askToListenWhileAsleep();
        }
    }

    /** A sleeping phone does not hear the PC otherwise. */
    private void askToListenWhileAsleep() {
        if (!getSystemService(PowerManager.class).isIgnoringBatteryOptimizations(getPackageName())) {
            startActivity(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                    Uri.fromParts("package", getPackageName(), null)));
        }
    }

    private View createAboutCard() {
        LinearLayout card = ui.card();
        card.addView(ui.title(getString(R.string.version, Updater.versionName(this)), 16));
        card.addView(ui.text(getString(R.string.maker), 14.5f, R.color.muted), ui.place(FILL, WRAP, 0, 4));
        card.addView(createLink(Ui.COFFEE, GradientView.AMBER, R.string.coffee,
                "https://www.buymeacoffee.com/rakibulhashanrabbi"), ui.place(FILL, WRAP, 0, 10));
        card.addView(createLink(Ui.GLOBE, GradientView.TEAL, R.string.website,
                "https://rakibulhashanrabbi.com/"));
        card.addView(createLink(Ui.LINKEDIN, GradientView.VIOLET, R.string.linkedin,
                "https://www.linkedin.com/in/rakibulhashanrabbi/"));
        card.addView(createLink(Ui.FACEBOOK, GradientView.PINK, R.string.facebook,
                "https://www.facebook.com/rakibulhashanrabbi/"));
        LinearLayout buttons = ui.row();
        buttons.addView(createPageButton(R.string.news, SOURCE + "CHANGELOG.md"), ui.place(0, WRAP, 1, 0));
        buttons.addView(space());
        buttons.addView(createPageButton(R.string.roadmap, SOURCE + "ROADMAP.md"), ui.place(0, WRAP, 1, 0));
        card.addView(buttons, ui.place(FILL, WRAP, 0, 12));
        return card;
    }

    private View createLink(String symbol, float[][] colors, int label, final String address) {
        LinearLayout row = ui.row();
        row.setPadding(0, ui.dp(6), 0, ui.dp(6));
        row.addView(createTile(symbol, colors), ui.place(44, 44, 0, 0));
        TextView text = ui.text(getString(label), 16, R.color.text);
        text.setPadding(ui.dp(14), 0, 0, 0);
        row.addView(text, ui.place(0, WRAP, 1, 0));
        row.addView(ui.icon(Ui.ARROW, 20, R.color.muted));
        Ui.onClick(row, new Runnable() {
            @Override
            public void run() {
                openPage(address);
            }
        });
        return row;
    }

    private TextView createPageButton(int label, final String address) {
        return ui.button(label, false, new Runnable() {
            @Override
            public void run() {
                openPage(address);
            }
        });
    }

    private void openPage(String address) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(address)));
        } catch (ActivityNotFoundException error) {
            showProblem(getString(R.string.no_browser, address));
        }
    }

    private View createTile(String symbol, float[][] colors) {
        FrameLayout tile = new FrameLayout(this);
        tile.addView(new GradientView(this, colors, ui.dp(13), false));
        tile.addView(ui.icon(symbol, 23, android.R.color.white));
        return tile;
    }

    private View space() {
        View space = new View(this);
        space.setLayoutParams(ui.place(10, 1, 0, 0));
        return space;
    }

    /** Brings everything that can change up to date. */
    private void update() {
        ScreenService.State state = ScreenService.STATE;
        boolean isIdle = state.pc == null;
        heroText.setText(isIdle ? getString(R.string.hero_idle)
                : getString(state.isShown ? R.string.hero_showing : R.string.hero_connecting, state.pc));
        stop.setVisibility(isIdle ? View.GONE : View.VISIBLE);
        heroPicture.setColors(isIdle ? GradientView.VIOLET : GradientView.TEAL);
        if (state.problem != null) {
            showProblem(state.problem);
            state.problem = null;
        }
        if (problem.length() == 0) {
            problem.setVisibility(View.GONE);
        }

        if (controlButtons != null) {
            updateControl();
        }
        updateUpdates();
        updatePcs(isIdle);
    }

    private void updateControl() {
        boolean canControl = ControlService.current() != null;
        controlText.setText(canControl ? R.string.control_on : R.string.control_off);
        boolean canBeRestricted = Build.VERSION.SDK_INT >= 33;
        restrictedText.setVisibility(canControl || !canBeRestricted ? View.GONE : View.VISIBLE);
        controlButtons.setVisibility(canControl ? View.GONE : View.VISIBLE);
        if (openButton != null) {
            boolean canOpen = canControl && store.key() != null;
            boolean opens = store.opensFromPcs();
            openText.setVisibility(canOpen ? View.VISIBLE : View.GONE);
            openButton.setVisibility(canOpen ? View.VISIBLE : View.GONE);
            openText.setText(opens ? R.string.open_on : R.string.open_off);
            openButton.setText(opens ? R.string.open_stop : R.string.open_allow);
        }
    }

    private void showProblem(String text) {
        problem.setText(text);
        problem.setVisibility(text.isEmpty() ? View.GONE : View.VISIBLE);
    }

    private void updatePcs(boolean isIdle) {
        byte[] key = store.key();
        List<Store.Pc> ready = new ArrayList<>();
        List<Store.Pc> others = new ArrayList<>();
        for (Announcement found : discovery.pcs()) {
            Store.Pc pc = new Store.Pc(found.name, found.address.getAddress().getHostAddress(), found.address.getPort());
            (found.isInGroup(key) ? ready : others).add(pc);
        }
        // Some networks swallow the announcements, so known PCs stay in the list.
        for (Store.Pc known : store.pcs()) {
            if (!contains(ready, known) && !contains(others, known)) {
                ready.add(known);
            }
        }
        StringBuilder shown = new StringBuilder(String.valueOf(isIdle));
        for (Store.Pc pc : ready) {
            shown.append("\n+").append(pc.name).append(pc.address());
        }
        for (Store.Pc pc : others) {
            shown.append("\n-").append(pc.name).append(pc.address());
        }
        if (shown.toString().equals(shownPcs)) {
            return;
        }
        shownPcs = shown.toString();
        pcs.removeAllViews();
        for (Store.Pc pc : ready) {
            pcs.addView(createPcCard(pc, true, isIdle), ui.place(FILL, WRAP, 0, 12));
        }
        for (Store.Pc pc : others) {
            pcs.addView(createPcCard(pc, false, isIdle), ui.place(FILL, WRAP, 0, 12));
        }
        if (ready.isEmpty() && others.isEmpty()) {
            LinearLayout card = ui.card();
            card.addView(ui.text(getString(R.string.searching), 15, R.color.muted));
            pcs.addView(card, ui.place(FILL, WRAP, 0, 12));
        }
    }

    private static boolean contains(List<Store.Pc> pcs, Store.Pc wanted) {
        for (Store.Pc pc : pcs) {
            if (pc.name.equals(wanted.name) || pc.host.equals(wanted.host)) {
                return true;
            }
        }
        return false;
    }

    private View createPcCard(final Store.Pc pc, boolean isReady, boolean isIdle) {
        LinearLayout card = ui.card();
        LinearLayout head = ui.row();
        head.addView(createTile(Ui.PC, GradientView.VIOLET), ui.place(44, 44, 0, 0));
        LinearLayout texts = ui.column();
        texts.setPadding(ui.dp(14), 0, 0, 0);
        texts.addView(ui.title(pc.name, 17));
        texts.addView(ui.text(getString(isReady ? R.string.ready : R.string.not_paired), 14, R.color.muted));
        head.addView(texts, ui.place(0, WRAP, 1, 0));
        card.addView(head);
        if (!isReady) {
            head.addView(ui.icon(Ui.ARROW, 20, R.color.muted));
            Ui.onClick(card, new Runnable() {
                @Override
                public void run() {
                    pair(pc);
                }
            });
            return card;
        }
        TextView forget = ui.text(getString(R.string.forget), 14, R.color.muted);
        forget.setGravity(Gravity.CENTER);
        forget.setPadding(ui.dp(8), 0, ui.dp(4), 0);
        Ui.onClick(forget, new Runnable() {
            @Override
            public void run() {
                Waiting.tellPcs(MainActivity.this, 0);
                store.forgetAll();
                if (ControlService.current() != null) {
                    ControlService.current().updateWaiting();
                }
                update();
            }
        });
        head.addView(forget, ui.place(WRAP, 48, 0, 0));

        LinearLayout buttons = ui.row();
        TextView show = ui.button(R.string.show_phone, true, new Runnable() {
            @Override
            public void run() {
                askForScreen(pc);
            }
        });
        TextView control = ui.button(R.string.control_pc, false, new Runnable() {
            @Override
            public void run() {
                showProblem("");
                startActivityForResult(RemoteActivity.intent(MainActivity.this, pc), RemoteActivity.REQUEST);
            }
        });
        for (TextView button : new TextView[] {show, control}) {
            button.setEnabled(isIdle);
            button.setAlpha(isIdle ? 1 : .4f);
        }
        buttons.addView(show, ui.place(0, WRAP, 1, 0));
        buttons.addView(space());
        buttons.addView(control, ui.place(0, WRAP, 1, 0));
        card.addView(buttons, ui.place(FILL, WRAP, 0, 16));
        return card;
    }

    // ----- Showing this screen -----

    private void askForScreen(Store.Pc pc) {
        showProblem("");
        target = pc;
        if (needsNotifications()) {
            // The notification has a button that stops it. It works without, too.
            requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, ASK_NOTIFICATIONS);
        } else {
            askForConsent();
        }
    }

    /** Once is enough. */
    private boolean needsNotifications() {
        if (Build.VERSION.SDK_INT < 33 || checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                == PackageManager.PERMISSION_GRANTED) {
            return false;
        }
        boolean isFirst = !getPreferences(MODE_PRIVATE).getBoolean("asked", false);
        getPreferences(MODE_PRIVATE).edit().putBoolean("asked", true).apply();
        return isFirst;
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        if (request == ASK_NOTIFICATIONS && target != null) {
            askForConsent();
        } else if (request == ASK_NOTIFICATIONS_TO_OPEN) {
            if (ControlService.current() != null) {
                ControlService.current().showWaiting();
            }
            askToListenWhileAsleep();
        }
    }

    private void askForConsent() {
        startActivityForResult(ConsentActivity.question(this), ASK_SCREEN);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request == ASK_SCREEN && target != null) {
            if (result == RESULT_OK && data != null) {
                ScreenService.start(this, target, data);
            } else {
                showProblem(getString(R.string.consent_needed));
            }
            target = null;
        } else if (request == ASK_INSTALL && getPackageManager().canRequestPackageInstalls()) {
            Updater.install(this);
        } else if (request == ASK_AUTOMATIC && getPackageManager().canRequestPackageInstalls()) {
            store.setInstallsUpdates(true);
        } else if (request == RemoteActivity.REQUEST && data != null) {
            showProblem(data.getStringExtra(RemoteActivity.PROBLEM));
        }
    }

    // ----- Connecting with a PIN -----

    private void pair(final Store.Pc pc) {
        showProblem("");
        final int own = ++attempt;
        final long id = store.id();
        final String name = store.phoneName();
        new Thread("parapar-pairing") {
            @Override
            public void run() {
                try {
                    final Pairing pairing = Pairing.start(pc.address(), id, name);
                    inAttempt(own, new Runnable() {
                        @Override
                        public void run() {
                            askForPin(pairing, new Store.Pc(pairing.name, pc.host, pc.port));
                        }
                    });
                } catch (IOException error) {
                    fail(own, getString(R.string.unreachable, pc.name));
                }
            }
        }.start();
    }

    private void askForPin(final Pairing pairing, final Store.Pc pc) {
        final EditText field = new EditText(this);
        field.setInputType(InputType.TYPE_CLASS_NUMBER);
        field.setFilters(new InputFilter[] {new InputFilter.LengthFilter(PIN_LENGTH)});
        field.setTextSize(28);
        field.setLetterSpacing(.3f);
        field.setGravity(Gravity.CENTER);
        FrameLayout frame = new FrameLayout(this);
        frame.setPadding(ui.dp(24), ui.dp(8), ui.dp(24), 0);
        frame.addView(field);
        dialog = new AlertDialog.Builder(this)
                .setTitle(R.string.pin_title)
                .setMessage(getString(R.string.pin_text, pc.name))
                .setView(frame)
                .setPositiveButton(R.string.connect, new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        finishPairing(pairing, pc, field.getText().toString().trim());
                    }
                })
                .setNegativeButton(R.string.cancel, new DialogInterface.OnClickListener() {
                    @Override
                    public void onClick(DialogInterface dialog, int which) {
                        dialog.cancel();
                    }
                })
                .setOnCancelListener(new DialogInterface.OnCancelListener() {
                    @Override
                    public void onCancel(DialogInterface dialog) {
                        close(pairing);
                    }
                })
                .create();
        dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE);
        dialog.show();
        field.requestFocus();
    }

    private static void close(final Pairing pairing) {
        new Thread("parapar-close") {
            @Override
            public void run() {
                pairing.close();
            }
        }.start();
    }

    private void finishPairing(final Pairing pairing, final Store.Pc pc, final String pin) {
        final int own = attempt;
        new Thread("parapar-pairing") {
            @Override
            public void run() {
                try {
                    final byte[] key = pairing.finish(pin);
                    inAttempt(own, new Runnable() {
                        @Override
                        public void run() {
                            store.join(pc, key);
                            if (store.opensFromPcs()) {
                                Waiting.tellPcs(MainActivity.this, Knock.PORT);
                            }
                            update();
                        }
                    });
                } catch (IOException error) {
                    Log.w("Parapar", "pairing failed", error);
                    fail(own, getString(R.string.pin_wrong));
                }
            }
        }.start();
    }

    private void fail(int own, final String text) {
        inAttempt(own, new Runnable() {
            @Override
            public void run() {
                showProblem(text);
            }
        });
    }

    /** Runs on the main thread, unless the user has started something else. */
    private void inAttempt(final int own, final Runnable action) {
        main.post(new Runnable() {
            @Override
            public void run() {
                if (own == attempt) {
                    action.run();
                }
            }
        });
    }
}
