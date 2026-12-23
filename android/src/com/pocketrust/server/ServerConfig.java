package com.pocketrust.server;

import android.content.Context;
import android.content.pm.PackageInfo;

/**
 * Single source for the Android shell's shared constants, so the activity,
 * the foreground service and the notification never drift apart (app name,
 * port, channel). Deliberately free of native calls: touching this class
 * must never trigger System.loadLibrary (that lives in MainActivity), so
 * ServerService can use it even when the native lib failed to load.
 *
 * Version is NOT duplicated here: AndroidManifest.xml versionName is the
 * source of truth and {@link #versionName(Context)} reads it back, the
 * same string the installer shows. Bump versionCode in the manifest on
 * every candidate sent to a phone (see the comment there).
 */
final class ServerConfig {
    private ServerConfig() {}

    static final String APP_NAME = "Bedrock Horizon";
    /** Display only; keep in sync with src/config.rs MINECRAFT_VERSION. */
    static final String MINECRAFT_VERSION = "1.21.50";
    /** Bedrock default; nativeStart receives this exact port. */
    static final int PORT = 19132;

    static final String CHANNEL_ID = "srv";
    static final int NOTIFICATION_ID = 1;
    static final String WAKELOCK_TAG = "bedrock-horizon:srv";

    /**
     * Cap for the in-app log (chars). The native buffer is drained every
     * ~700 ms and a busy server logs for hours; without a cap the
     * TextView/StringBuilder grow until the phone janks or OOMs. Oldest
     * lines are dropped at a newline boundary once past the cap.
     */
    static final int LOG_MAX_CHARS = 240_000;
    static final int LOG_TRIM_TO_CHARS = 180_000;

    /**
     * Last known native-server state within this process. Static so an
     * activity recreation (rotation is handled, but theme/font changes
     * and system reclaim still recreate) does not claim "stopped" while
     * the server is up. Process death resets it — correct, because the
     * native server dies with the process too. There is no
     * nativeIsRunning JNI to ask the Rust side directly.
     */
    static volatile boolean serverRunning = false;

    /** Manifest versionName, or "" if PackageManager cannot answer. */
    static String versionName(Context ctx) {
        try {
            PackageInfo info = ctx.getPackageManager()
                    .getPackageInfo(ctx.getPackageName(), 0);
            return info.versionName != null ? info.versionName : "";
        } catch (Throwable ignored) {
            return "";
        }
    }

    /** "Bedrock Horizon 0.0.0-beta" (version omitted if unknown). */
    static String appTitle(Context ctx) {
        String v = versionName(ctx);
        return v.isEmpty() ? APP_NAME : APP_NAME + " " + v;
    }
}
