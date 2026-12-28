package app.parapar;

import android.content.Context;
import android.graphics.Typeface;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Builds the few kinds of views that the app has. */
final class Ui {
    static final String PC = "\uE560";
    static final String PHONE = "\uE1E0";
    static final String TAP = "\uEC90";
    static final String KEYBOARD = "\uE2D8";
    static final String CLOSE = "\uE4F6";
    static final String ARROW = "\uE06C";
    static final String COFFEE = "\uE1C2";
    static final String GLOBE = "\uE288";
    static final String LINKEDIN = "\uE2EE";
    static final String FACEBOOK = "\uE226";

    private static Typeface regular;
    private static Typeface medium;
    private static Typeface icons;

    private final Context context;
    private final float density;

    Ui(Context context) {
        this.context = context;
        density = context.getResources().getDisplayMetrics().density;
        if (regular == null) {
            regular = Typeface.createFromAsset(context.getAssets(), "Urbanist-Medium.ttf");
            medium = Typeface.createFromAsset(context.getAssets(), "Urbanist-SemiBold.ttf");
            icons = Typeface.createFromAsset(context.getAssets(), "Phosphor-subset.ttf");
        }
    }

    int dp(float value) {
        return Math.round(value * density);
    }

    Typeface font() {
        return regular;
    }

    TextView text(CharSequence text, float size, int color) {
        TextView view = new TextView(context);
        view.setText(text);
        view.setTextSize(size);
        view.setTextColor(context.getColor(color));
        view.setTypeface(regular);
        return view;
    }

    TextView title(CharSequence text, float size) {
        TextView view = text(text, size, R.color.text);
        view.setTypeface(medium);
        return view;
    }

    TextView icon(String symbol, float size, int color) {
        TextView view = text(symbol, size, color);
        view.setTypeface(icons);
        view.setGravity(Gravity.CENTER);
        view.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        return view;
    }

    TextView button(int label, boolean isPrimary, final Runnable action) {
        TextView view = text(context.getString(label), 15, isPrimary ? R.color.on_ink : R.color.text);
        view.setTypeface(medium);
        view.setGravity(Gravity.CENTER);
        view.setMaxLines(2);
        view.setEllipsize(TextUtils.TruncateAt.END);
        view.setBackgroundResource(isPrimary ? R.drawable.pill_ink : R.drawable.pill_field);
        view.setPadding(dp(18), dp(8), dp(18), dp(8));
        view.setMinHeight(dp(48));
        onClick(view, action);
        return view;
    }

    static void onClick(View view, final Runnable action) {
        view.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View clicked) {
                action.run();
            }
        });
    }

    LinearLayout row() {
        LinearLayout row = new LinearLayout(context);
        row.setGravity(Gravity.CENTER_VERTICAL);
        return row;
    }

    LinearLayout column() {
        LinearLayout column = new LinearLayout(context);
        column.setOrientation(LinearLayout.VERTICAL);
        return column;
    }

    LinearLayout card() {
        LinearLayout card = column();
        card.setBackgroundResource(R.drawable.card);
        card.setPadding(dp(18), dp(18), dp(18), dp(18));
        return card;
    }

    /** `width` is in dp, or one of the constants of LayoutParams. */
    LinearLayout.LayoutParams place(float width, float height, float weight, float top) {
        LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(
                width > 0 ? dp(width) : (int) width, height > 0 ? dp(height) : (int) height, weight);
        place.topMargin = dp(top);
        return place;
    }
}
