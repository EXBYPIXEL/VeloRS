package com.pocketrust.server;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.util.TypedValue;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * Design language of the mobile panel, reimplemented natively.
 *
 * Adapted from EXBYPIXEL/Android-PacketMinePm-Panel ("pmpanel", the
 * owner's own PocketMine panel): near-black background, translucent
 * glass cards with hairline borders and large radii, blue primary,
 * green/red state colors, pill buttons, a top bar with a state pill
 * and a floating bottom dock. That project is a WebView app and has
 * no LICENSE file, so no code, CSS or assets were copied — the look
 * and layout were recreated here in plain Android views so the
 * existing no-Gradle build (javac over android/src) keeps working
 * unchanged. See android/PANEL.md for the attribution note.
 */
final class PanelTheme {
    private PanelTheme() {}

    // Palette (same values the pmpanel stylesheet uses).
    static final int BG        = Color.rgb(5, 6, 10);       // #05060a
    static final int BG2       = Color.rgb(11, 13, 20);     // #0b0d14
    static final int PANEL     = Color.argb(18, 255, 255, 255);
    static final int PANEL2    = Color.argb(31, 255, 255, 255);
    static final int BORDER    = Color.argb(36, 255, 255, 255);
    static final int TEXT      = Color.rgb(250, 250, 250);
    static final int MUTED     = Color.rgb(163, 168, 184);
    static final int MUTED2    = Color.rgb(107, 113, 131);
    static final int PRIMARY   = Color.rgb(0, 111, 238);    // #006fee
    static final int PRIMARY_HI= Color.rgb(87, 165, 255);
    static final int SUCCESS   = Color.rgb(23, 201, 100);   // #17c964
    static final int SUCCESS_FG= Color.rgb(5, 46, 22);
    static final int WARNING   = Color.rgb(245, 165, 36);
    static final int DANGER    = Color.rgb(243, 18, 96);    // #f31260
    static final int CONSOLE_BG= Color.rgb(8, 9, 13);

    static int dp(Context c, float v) {
        return Math.round(TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP, v,
                c.getResources().getDisplayMetrics()));
    }

    /** Glass card background: translucent fill, hairline border, big radius. */
    static GradientDrawable card(Context c) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(PANEL);
        d.setCornerRadius(dp(c, 20));
        d.setStroke(Math.max(1, dp(c, 0.7f)), BORDER);
        return d;
    }

    static GradientDrawable pillBg(Context c, int fill, int stroke) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        d.setCornerRadius(dp(c, 999));
        if (stroke != 0) d.setStroke(Math.max(1, dp(c, 0.7f)), stroke);
        return d;
    }

    static GradientDrawable dockBg(Context c) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(Color.argb(235, 16, 18, 24));
        d.setCornerRadius(dp(c, 26));
        d.setStroke(Math.max(1, dp(c, 0.7f)), BORDER);
        return d;
    }

    static TextView text(Context c, String s, float sp, int color, boolean bold) {
        TextView t = new TextView(c);
        t.setText(s);
        t.setTextSize(sp);
        t.setTextColor(color);
        if (bold) t.setTypeface(Typeface.DEFAULT_BOLD);
        t.setLineSpacing(0, 1.25f);
        return t;
    }

    /** Card container with a title row, pmpanel-style. */
    static LinearLayout cardBox(Context c, String title) {
        LinearLayout box = new LinearLayout(c);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(card(c));
        int p = dp(c, 16);
        box.setPadding(p, p, p, p);
        if (title != null && !title.isEmpty()) {
            TextView t = text(c, title, 15, TEXT, true);
            t.setPadding(0, 0, 0, dp(c, 10));
            box.addView(t);
        }
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.bottomMargin = dp(c, 12);
        box.setLayoutParams(lp);
        return box;
    }

    /** Pill button. kind: primary | success | danger | ghost */
    static Button pillButton(Context c, String label, String kind) {
        Button b = new Button(c);
        b.setText(label);
        b.setTextSize(14);
        b.setAllCaps(false);
        b.setTypeface(Typeface.DEFAULT_BOLD);
        b.setGravity(Gravity.CENTER);
        b.setMinHeight(dp(c, 46));
        int fill, fg, stroke = 0;
        switch (kind) {
            case "primary": fill = PRIMARY; fg = Color.WHITE; break;
            case "success": fill = SUCCESS; fg = SUCCESS_FG; break;
            case "danger":  fill = Color.argb(38, 243, 18, 96); fg = DANGER;
                            stroke = Color.argb(90, 243, 18, 96); break;
            default:        fill = PANEL2; fg = TEXT; stroke = BORDER; break;
        }
        b.setTextColor(fg);
        b.setBackground(pillBg(c, fill, stroke));
        b.setPadding(dp(c, 14), dp(c, 8), dp(c, 14), dp(c, 8));
        return b;
    }

    static void setEnabledLook(Button b, boolean enabled) {
        b.setEnabled(enabled);
        b.setAlpha(enabled ? 1f : 0.38f);
    }
}
